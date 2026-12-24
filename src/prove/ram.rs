//! Pair an independently synthesized ARCH RAM with a request/wait/writeback pipeline.
use super::literal;
use arch::ast::{Direction, ParamKind, PipelineDecl, RamDecl, RamKind, RamWriteMode, TypeExpr};
use miette::{bail, miette, Result};

pub(super) struct Memory {
    pub name: String,
    pub clock: String,
    pub rd: String,
    pub wr: String,
    pub din: String,
    pub dout: String,
    pub single: bool,
    pub proof: String,
    pub addr_width: u32,
    pub data_width: u32,
}

// A balanced mux keeps Lean's elaboration depth logarithmic. The leaves are
// the mapped RTL registers, not a second copy of the RAM implementation.
fn lookup(base: u32, depth: u32) -> String {
    if depth == 1 {
        return format!("«n_mem[{base}]» s");
    }
    let half = depth / 2;
    format!(
        "(bif a.getLsbD {} then {} else {})",
        half.ilog2(),
        lookup(base + half, half),
        lookup(base, half)
    )
}

pub(super) fn prepare(r: &RamDecl, p: &PipelineDecl) -> Result<Memory> {
    let name = r.name.name.clone();
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        bail!("unsupported RAM identifier")
    }
    if matches!(r.init, Some(arch::ast::RamInit::File(..))) {
        bail!("file-initialized RAMs are unsupported by --ram")
    }
    let domain = p.ports.iter().find_map(|v| {
        if let TypeExpr::Clock(d) = &v.ty {
            Some(&d.name)
        } else {
            None
        }
    });
    if r.latency != 1
        || r.ports.len() != 1
        || r.ports[0].direction != Direction::In
        || !matches!(&r.ports[0].ty,TypeExpr::Clock(d) if Some(&d.name)==domain)
    {
        bail!("expected a latency-1 RAM on the pipeline clock domain")
    }
    let depth = r
        .params
        .iter()
        .find(|a| a.name.name == "DEPTH")
        .and_then(|a| a.default.as_ref())
        .and_then(literal)
        .filter(|n| n.is_power_of_two() && (4..=256).contains(n))
        .ok_or_else(|| miette!("expected literal power-of-two RAM DEPTH in 4..=256"))?;
    let aw = depth.ilog2();
    let (rd, wr, single) = match (r.kind, r.port_groups.as_slice()) {
        (RamKind::Single, [g]) if matches!(r.write_mode, None | Some(RamWriteMode::NoChange)) => {
            (g, g, true)
        }
        (RamKind::SimpleDual, [a, b])
            if a.signals.iter().any(|s| s.direction == Direction::Out) =>
        {
            (a, b, false)
        }
        (RamKind::SimpleDual, [a, b]) => (b, a, false),
        _ => bail!("expected a single-port no_change or simple_dual RAM"),
    };
    let data = |g: &arch::ast::RamPortGroup, dir: Direction| {
        let sig = g
            .signals
            .iter()
            .find(|s| {
                s.direction == dir && matches!(s.name.name.as_str(), "data" | "rdata" | "wdata")
            })
            .ok_or_else(|| miette!("expected RAM data port in {}", g.name.name))?;
        let width = match &sig.ty {
            TypeExpr::UInt(w) => literal(w),
            TypeExpr::Named(id) => r
                .params
                .iter()
                .find(|a| a.name.name == id.name)
                .and_then(|a| match &a.kind {
                    ParamKind::Type(TypeExpr::UInt(w)) => literal(w),
                    _ => None,
                }),
            _ => None,
        }
        .ok_or_else(|| miette!("expected UInt RAM data"))?;
        Ok::<_, miette::Report>((format!("{}_{}", g.name.name, sig.name.name), width))
    };
    let (out, dw) = data(rd, Direction::Out)?;
    let (input, width) = data(wr, Direction::In)?;
    if dw != width || dw < 2 {
        bail!("expected matching RAM data widths of at least two bits")
    }
    for g in [rd, wr] {
        let has_bool = |n: &str| {
            g.signals.iter().any(|s| {
                s.direction == Direction::In && s.name.name == n && matches!(s.ty, TypeExpr::Bool)
            })
        };
        if !g.signals.iter().any(|s| {
            s.direction == Direction::In
                && s.name.name == "addr"
                && matches!(&s.ty,TypeExpr::UInt(w) if literal(w)==Some(aw))
        }) {
            bail!("expected a literal {aw}-bit RAM address in {}", g.name.name)
        }
        if !has_bool("en") || (single && !has_bool("wen")) {
            bail!(
                "RAM group {} requires en, addr and single-port wen",
                g.name.name
            )
        }
    }
    let rd = &rd.name.name;
    let wr = &wr.name.name;
    let read = if single {
        format!("n_{rd}_en s && !n_{rd}_wen s")
    } else {
        format!("n_{rd}_en s")
    };
    let write = if single {
        format!("n_{wr}_en s && n_{wr}_wen s")
    } else {
        format!("n_{wr}_en s")
    };
    let proof = include_str!("../../proofs/lean_yosys/Prove/Memory.lean.in")
        .replace("@RA@", &aw.to_string())
        .replace("@RW@", &dw.to_string())
        .replace("@READ@", &read)
        .replace("@WRITE@", &write)
        .replace("@RD@", rd)
        .replace("@WR@", wr)
        .replace("@DIN@", &format!("n_{input}"))
        .replace("@DOUT@", &format!("n_{out}"))
        .replace("@LOOKUP@", &lookup(0, depth));
    Ok(Memory {
        name,
        proof,
        addr_width: aw,
        data_width: dw,
        clock: r.ports[0].name.name.clone(),
        rd: rd.clone(),
        wr: wr.clone(),
        din: input,
        dout: out,
        single,
    })
}
