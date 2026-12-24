//! RAM proofs for request/wait/writeback pipelines and shared queue pools.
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
fn lookup(instance: &str, base: u32, depth: u32) -> String {
    if depth == 1 {
        return format!("«n_{instance}mem[{base}]» s");
    }
    let half = depth / 2;
    format!(
        "(bif a.getLsbD {} then {} else {})",
        half.ilog2(),
        lookup(instance, base + half, half),
        lookup(instance, base, half)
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
        .replace("@LOOKUP@", &lookup("", 0, depth));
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

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Profile {
    Standard,
    Gold,
    Gate,
}

// This profile checks the flattened, shared pool, including its allocator
// and link memory. The proof refers to their mapped words by instance name.
pub(super) fn buffer_manager(
    m: &arch::ast::ModuleDecl,
    items: &[arch::ast::Item],
    profile: Profile,
) -> Result<String> {
    use arch::ast::{ClockEdge, ExprKind, Item, ModuleBodyItem, ResetKind, ResetLevel};
    // write_smt2 models a common logical tick. Check the physical clock
    // convention separately, including during the free-list setup writes.
    let pin = |name: &str, dir| {
        m.ports
            .iter()
            .find(|p| p.name.name == name && p.direction == dir)
    };
    let manager = &m.name.name;
    let banked = manager == "BufMgr";
    let (depth, queues, width, ptr, qn) = if banked {
        (16384, 256, 128, 14, 8)
    } else {
        (16, 4, 32, 4, 2)
    };
    let Some(clk) = pin("clk", Direction::In) else {
        bail!("{manager} requires clk")
    };
    if !matches!(clk.ty, TypeExpr::Clock(_))
        || !pin("rst", Direction::In)
            .is_some_and(|p| matches!(p.ty, TypeExpr::Reset(ResetKind::Sync, ResetLevel::High)))
        || m.body.iter().any(|item| match item {
            ModuleBodyItem::RegBlock(b) => {
                b.clock.name != "clk" || b.clock_edge != ClockEdge::Rising
            }
            ModuleBodyItem::LatchBlock(_) => true,
            _ => false,
        })
    {
        bail!("{manager} requires rising clk and active-high synchronous rst")
    }
    for name in [
        "enqueue_valid",
        "enqueue_data",
        "enqueue_queue_number",
        "dequeue_valid",
        "dequeue_queue_number",
    ] {
        if pin(name, Direction::In).is_none() {
            bail!("missing {manager} input {name}")
        }
    }
    for name in [
        "enqueue_ready",
        "dequeue_ready",
        "dequeue_resp_valid",
        "dequeue_data",
        "free_count_out",
        "init_done",
    ] {
        if pin(name, Direction::Out).is_none() {
            bail!("missing {manager} output {name}")
        }
    }
    for (name, value) in [
        ("DEPTH", depth),
        ("QUEUE_COUNT", queues),
        ("DATA_WIDTH", width),
        ("PTR_WIDTH", ptr),
        ("QN_WIDTH", qn),
    ] {
        if !m
            .params
            .iter()
            .any(|p| p.name.name == name && p.default.as_ref().and_then(literal) == Some(value))
        {
            bail!("{manager} requires {name} = {value}")
        }
    }
    if profile == Profile::Gold && !items.iter().any(|i| {
        matches!(i, Item::Ram(r) if r.name.name == "DataMem" && r.write_mode == Some(RamWriteMode::ReadFirst))
    }) {
        bail!("gold BufMgr requires write: read_first on DataMem")
    }
    let rtl = if banked {
        include_str!("../../proofs/lean_yosys/Prove/BufMgr.lean.in")
    } else {
        include_str!("../../proofs/lean_yosys/Prove/BufMgrSm.lean.in")
    };
    let mut proof = [
        rtl,
        include_str!("../../proofs/lean_yosys/Prove/PoolHistory.lean.in"),
        if banked && profile == Profile::Standard {
            include_str!("../../proofs/lean_yosys/Prove/BufMgrRate.lean.in")
        } else {
            ""
        },
    ]
    .concat()
    .replace(
        "@payload@",
        if profile == Profile::Gold {
            include_str!("../../proofs/lean_yosys/Prove/BufMgrReadFirst.lean.in")
        } else {
            include_str!("../../proofs/lean_yosys/Prove/BufMgrBypass.lean.in")
        },
    )
    .replace(
        "@collision@",
        if profile == Profile::Gold {
            ""
        } else {
            include_str!("../../proofs/lean_yosys/Prove/BufMgrCollision.lean.in")
        },
    )
    .replace(
        "@control@",
        if profile == Profile::Standard {
            ""
        } else {
            include_str!("../../proofs/lean_yosys/Prove/BufMgrControl.lean.in")
        },
    )
    .replace(
        "@allocation@",
        include_str!("../../proofs/lean_yosys/Prove/PoolAllocation.lean.in"),
    )
    .replace(
        "@sizes@",
        include_str!("../../proofs/lean_yosys/Prove/PoolSizes.lean.in"),
    )
    .replace("@depth@", &depth.to_string())
    .replace("@start@", &(depth + 1).to_string())
    .replace("@last@", &(depth - 1).to_string())
    .replace("@ptr@", &ptr.to_string())
    .replace("@count@", &(ptr + 1).to_string());
    let instances: &[(&str, &str)] = if banked {
        &[
            ("dmem", "DataMem"),
            ("nptr", "NextPtrMem"),
            ("fbank0", "FreeListBank"),
            ("fbank1", "FreeListBank"),
            ("heads", "QueueHeads"),
            ("tails", "QueueTails"),
            ("counts", "QueueCounts"),
            ("setup_ctr", "SetupCounter"),
        ]
    } else {
        &[
            ("dmem", "DataMemSm"),
            ("flist", "FreeListMemSm"),
            ("nptr", "NextPtrMemSm"),
        ]
    };
    for &(inst, name) in instances {
        let latency = if banked && inst != "nptr" { 2 } else { 1 };
        let words = if name == "FreeListBank" {
            depth / 2
        } else {
            depth
        };
        let wired = m.body.iter().any(|part| {
            let ModuleBodyItem::Inst(i) = part else {
                return false;
            };
            i.name.name == inst
                && i.module_name.name == name
                && i.param_assigns.is_empty()
                && i.connections.iter().any(|c| {
                    c.port_name.name == "clk"
                        && matches!(&c.signal.kind, ExprKind::Ident(id) if id == "clk")
                })
        });
        let supported = items.iter().any(|part| {
            if inst == "setup_ctr" {
                return matches!(part, Item::Counter(c) if c.name.name == name);
            }
            if matches!(inst, "heads" | "tails" | "counts") {
                let Item::Regfile(r) = part else { return false };
                return r.name.name == name
                    && r.params.iter().any(|p| {
                        p.name.name == "NREGS"
                            && p.default.as_ref().and_then(literal) == Some(queues)
                    });
            }
            let Item::Ram(r) = part else { return false };
            r.name.name == name
                && r.kind == RamKind::SimpleDual
                && r.latency == latency
                && r.ports.len() == 1
                && r.ports[0].name.name == "clk"
                && matches!(r.ports[0].ty, TypeExpr::Clock(_))
                && r.params.iter().any(|p| {
                    p.name.name == "DEPTH" && p.default.as_ref().and_then(literal) == Some(words)
                })
        });
        if !wired || !supported {
            if matches!(inst, "heads" | "tails" | "counts" | "setup_ctr") {
                bail!("{manager} requires {inst}: {name} on clk with default dimensions")
            }
            bail!(
                "{manager} requires {inst} on clk using latency-{latency} simple_dual {name} with depth {words}"
            )
        }
        if !banked {
            proof = proof.replace(&format!("@{inst}@"), &lookup(&format!("{inst}."), 0, 16));
        }
    }
    Ok(proof)
}
