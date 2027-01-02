//! Check a flattened RAM/pipeline system against both stand-alone transitions.
use super::{ident, input_width, output_contract, sequential};
use crate::prove::{execute, ram::Memory};
use arch::ast::{
    Direction, ExprKind, Item, ModuleBodyItem, PipelineDecl, ResetLevel, Stmt, TypeExpr,
};
use miette::{bail, miette, IntoDiagnostic, Result};
use std::{fmt::Write, fs, path::Path};

/// A source-level connection. Preserve the actual instance names in the
/// flattened model so the projections cannot bind to unrelated components.
pub(in crate::prove) struct Design<'a> {
    pub item: &'a Item,
    pub name: &'a str,
    pub pipeline: &'a str,
    pipe: &'a str,
    ram: &'a str,
}

pub(in crate::prove) fn select<'a>(
    items: &'a [Item],
    top: Option<&str>,
    ram: &str,
) -> Result<Option<Design<'a>>> {
    let mut found = None;
    let mut has_pipeline_parent = false;
    for item in items {
        let Item::Module(module) = item else { continue };
        let name = module.name.name.as_str();
        if top.is_some_and(|n| n != name) {
            continue;
        }
        let mut pipes = Vec::new();
        let mut memories = Vec::new();
        for part in &module.body {
            let ModuleBodyItem::Inst(inst) = part else {
                continue;
            };
            let child = &inst.module_name.name;
            if child == ram {
                memories.push(inst);
            } else if items
                .iter()
                .any(|i| matches!(i, Item::Pipeline(p) if p.name.name == *child))
            {
                pipes.push(inst);
            }
        }
        has_pipeline_parent |= !pipes.is_empty();
        if top.is_none() && (pipes.is_empty() || memories.is_empty()) {
            continue;
        }
        let ([pipe], [memory]) = (pipes.as_slice(), memories.as_slice()) else {
            bail!("ARCH top {name} requires one direct pipeline and one direct {ram} instance")
        };
        if found.is_some() {
            bail!("multiple ARCH RAM tops, select one with --top")
        }
        if !pipe.param_assigns.is_empty() || !memory.param_assigns.is_empty() {
            bail!("ARCH RAM top {name} requires default component parameters")
        }
        let pipe_name = pipe.name.name.as_str();
        let ram_name = memory.name.name.as_str();
        for id in [name, pipe_name, ram_name] {
            if !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                bail!("unsupported ARCH RAM top identifier {id}")
            }
        }
        found = Some(Design {
            item,
            name,
            pipeline: &pipe.module_name.name,
            pipe: pipe_name,
            ram: ram_name,
        });
    }
    if has_pipeline_parent && found.is_none() {
        bail!("no ARCH pipeline parent directly instantiates {ram}, select a pipeline with --top for generated wiring")
    }
    Ok(found)
}

// write_smt2 numbers state fields independently per module. Match the
// original RTL register/input names to kept hierarchical nets. Lean proves
// that this projection commutes with both transitions, including reset.
pub(in crate::prove) fn projection(dir: &Path, stem: &str, instance: &str) -> Result<String> {
    let smt = fs::read_to_string(dir.join(format!("{stem}.smt2"))).into_diagnostic()?;
    let mut fields = "  s_is := s.s_is\n".to_owned();
    for line in smt.lines().filter(|l| l.starts_with("(declare-fun ")) {
        let Some((_, tail)) = line.split_once('#') else {
            continue;
        };
        let Some((index, rest)) = tail.split_once('|') else {
            bail!("invalid Yosys field")
        };
        let Some((sort, net)) = rest.split_once("; \\") else {
            bail!("missing Yosys net name for {line}")
        };
        let net = net.trim();
        if !index.bytes().all(|c| c.is_ascii_digit())
            || !net
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_[]".contains(&c))
        {
            bail!("unsupported {instance} state field {net}")
        }
        let wire = format!("«n_{instance}.{net}» s");
        let value = if sort.contains("BitVec 1)") {
            format!("BitVec.ofBool ({wire})")
        } else {
            wire
        };
        writeln!(fields, "  v{index} := {value}").unwrap();
    }
    Ok(fields)
}

pub(in crate::prove) fn verify(
    p: &PipelineDecl,
    m: &Memory,
    dir: &Path,
    custom: Option<&Path>,
    design: Option<(&Design, String)>,
    kept: bool,
) -> Result<String> {
    let (module, pipe, ram) = design
        .as_ref()
        .map_or(("RamTop", "pipe", "ram"), |(d, _)| (d.name, d.pipe, d.ram));
    // The pipeline proof has already checked the registered transport shape.
    let [first, mid, last] = p.stages.as_slice() else {
        bail!("expected three pipeline stages")
    };
    let ([Stmt::Assign(req)], [Stmt::Assign(out)]) =
        (sequential(first).as_slice(), sequential(last).as_slice())
    else {
        bail!("expected registered fetch and writeback")
    };
    let address = ident(&req.value)?;
    let stmts = sequential(mid);
    let Some(Stmt::Assign(sample)) = stmts.last() else {
        bail!("missing response capture")
    };
    let data = ident(&sample.value)?;
    let (output, _) = output_contract(p, last, ident(&out.target)?)?;
    let aw = input_width(p, address)?;
    let dw = input_width(p, data)?;
    let ra = m.addr_width;
    let rw = m.data_width;
    let mut ctrl = String::new();
    let mut guards = String::new();
    let mut ports = Vec::new();
    let mut clock = None;
    let waits: Vec<_> = stmts
        .iter()
        .filter_map(|s| match s {
            Stmt::WaitUntil(g, _) | Stmt::DoUntil { cond: g, .. } => Some(g),
            _ => None,
        })
        .collect();
    let final_guard = waits.last().and_then(|g| {
        if let ExprKind::Ident(id) = &g.kind {
            Some(id.as_str())
        } else {
            None
        }
    });
    let mut port_checks = String::new();
    for port in &p.ports {
        let n = port.name.name.as_str();
        let expr = match &port.ty {
            TypeExpr::Clock(_) => {
                clock = Some(n);
                "clk".to_owned()
            }
            TypeExpr::Reset(_, level) => {
                if matches!(level, ResetLevel::Low) {
                    "!rst".into()
                } else {
                    "rst".into()
                }
            }
            _ if n == address => format!("{aw}'(addr_in)"),
            _ if n == data => format!("{dw}'(reply)"),
            _ if n == output => "data_out".into(),
            _ if port.direction == Direction::Out => String::new(),
            TypeExpr::Bool => {
                // Do not allow a response to complete on the dispatch edge.
                let gate = final_guard == Some(n) || (waits.len() == 1 && final_guard.is_none());
                write!(ctrl, ", input ctrl_{n}").unwrap();
                writeln!(port_checks, "select -assert-count 1 {module}/i:ctrl_{n}").unwrap();
                let mask = if gate { " && Pipe.busy (pipe s)" } else { "" };
                write!(guards, "Pipe.n_{n} (pipe s) = (n_ctrl_{n} s{mask}) ∧\n    ").unwrap();
                format!("ctrl_{n}{}", if gate { " && busy" } else { "" })
            }
            _ => bail!("unsupported auxiliary input {n} in RAM wrapper"),
        };
        ports.push(format!(".{n}({expr})"));
    }
    let clock = clock.ok_or_else(|| miette!("missing pipeline clock"))?;
    let fetch = first.name.name.to_ascii_lowercase();
    let taps = [
        (format!("{fetch}_{}", ident(&req.target)?), "addr"),
        (format!("{fetch}_valid_r"), "occupied"),
        (
            format!("{}_fsm_busy", mid.name.name.to_ascii_lowercase()),
            "busy",
        ),
        (
            format!("{}_valid_r", last.name.name.to_ascii_lowercase()),
            "valid",
        ),
    ];
    let name = &p.name.name;
    let mut expose = "expose".to_string();
    for (tap, net) in taps {
        write!(expose, " {name}/w:{tap}").unwrap();
        ports.push(format!(".{tap}({net})"));
    }
    let ports = ports.join(",\n    ");
    let (rd, wr) = (&m.rd, &m.wr);
    let hi = ra - 1;
    let (ready, check, control) = if m.single {
        (
            "!dispatch".to_owned(),
            "(!(Pipe.issue (pipe s)).valid)".to_owned(),
            format!(".{rd}_en(dispatch || writing), .{rd}_wen(writing), .{rd}_addr(dispatch ? addr[{hi}:0] : wr_addr)"),
        )
    } else {
        (
            format!("!dispatch || addr[{hi}:0] != wr_addr"),
            format!("(!(Pipe.issue (pipe s)).valid || (Pipe.issue (pipe s)).data.setWidth {ra} != n_wr_addr s)"),
            format!(".{rd}_en(dispatch), .{rd}_addr(addr[{hi}:0]), .{wr}_en(writing), .{wr}_addr(wr_addr)"),
        )
    };
    let wrapper = format!(
        "`default_nettype none
module RamTop(input clk, input rst, input [{hi}:0] addr_in{ctrl},
  input wr_en, input [{hi}:0] wr_addr, input [{}:0] wr_data,
  output wr_ready, output accept, output valid, output [{}:0] data_out);
  wire busy, occupied;
  wire [{}:0] addr;
  wire [{}:0] reply;
  wire dispatch = occupied && !busy;
  assign accept = !busy;
  assign wr_ready = {ready};
  wire writing = wr_en && wr_ready;
  {name} pipe(
    {ports}
  );
  {} ram(.{}(clk), {control},
    .{}(reply), .{}(wr_data));
endmodule
`default_nettype wire
",
        rw - 1,
        dw - 1,
        aw - 1,
        rw - 1,
        m.name,
        m.clock,
        m.dout,
        m.din
    );
    let top = if let Some((_, rtl)) = design {
        // The ARCH module connects ordinary ports. Never add taps or
        // substitute the reference wiring when proving an existing design.
        expose.clear();
        rtl
    } else if let Some(file) = custom {
        fs::read_to_string(file).into_diagnostic()?
    } else {
        wrapper
    };
    super::super::source(&dir.join("top.sv"), &top, kept)?;
    for pin in [
        "i:clk",
        "i:rst",
        "i:addr_in",
        "i:wr_en",
        "i:wr_addr",
        "i:wr_data",
        "o:wr_ready",
        "o:accept",
        "o:valid",
        "o:data_out",
    ] {
        writeln!(port_checks, "select -assert-count 1 {module}/{pin}").unwrap();
    }
    let script = format!(
        "read_verilog -sv pipeline.sv ram.sv
{expose}
read_verilog -sv top.sv
hierarchy -check -top {module}
select -assert-count 1 {module}/c:{pipe} {module}/t:{name} %i
select -assert-count 1 {module}/c:{ram} {module}/t:{} %i
{port_checks}proc {module}
select -assert-count 2 {module}/c:* {module}/t:$* %d
select -assert-none {module}/t:$*ff* {module}/t:$*latch* {module}/m:* {module}/t:$mem*
setattr -set keep 1 w:*
prep -flatten -top {module}
check -assert
write_verilog -noattr linked.v
memory_map
async2sync
opt -keepdc
dffunmap
write_smt2 -wires top.smt2
",
        m.name
    );
    fs::write(dir.join("top.ys"), script).into_diagnostic()?;
    execute(dir, "yosys", &["-qs", "top.ys"])?;
    Ok(
        include_str!("../../../proofs/lean_yosys/Prove/RamTop.lean.in")
            .replace("@PIPE@", &projection(dir, "pipeline", pipe)?)
            .replace("@RAM@", &projection(dir, "ram", ram)?)
            .replace("@AW@", &aw.to_string())
            .replace("@RA@", &ra.to_string())
            .replace("@DW@", &dw.to_string())
            .replace("@READY@", &check)
            .replace("@GUARDS@", &guards)
            .replace("@PIPE_INST@", pipe)
            .replace("@RAM_INST@", ram)
            .replace("@PCLOCK@", clock)
            .replace("@RCLOCK@", &m.clock),
    )
}
