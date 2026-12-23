//! Instantiate the pipeline history theorem with a payload projection per stage.
//! Derive the reference controls from source, independently of RTL stall wires.
use arch::ast::{
    BinOp, ClockEdge, Direction, Expr, ExprKind, ModuleBodyItem, PipelineDecl, ResetLevel,
    StageDecl, Stmt, TypeExpr, UnaryOp,
};
use miette::{bail, miette, Result};
use std::fmt::Write;

const HEADER: &str = include_str!("../../proofs/lean_yosys/Prove/PipelineHeader.lean.in");
const TEMPLATE: &str = include_str!("../../proofs/lean_yosys/Prove/Pipeline.lean.in");

fn control(p: &PipelineDecl, e: &Expr) -> Result<String> {
    Ok(match &e.kind {
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Ident(id)
            if p.ports.iter().any(|a| {
                a.name.name == *id && a.direction == Direction::In && matches!(a.ty, TypeExpr::Bool)
            }) =>
        {
            format!("n_{id} s")
        }
        ExprKind::Unary(UnaryOp::Not, a) => format!("(!({}))", control(p, a)?),
        ExprKind::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
            let op = if matches!(op, BinOp::And) { "&&" } else { "||" };
            format!("({} {op} {})", control(p, a)?, control(p, b)?)
        }
        _ => bail!("pipeline control requires Bool inputs with not/and/or"),
    })
}

fn ident(e: &Expr) -> Result<&str> {
    match &e.kind {
        ExprKind::Ident(s) => Ok(s),
        _ => bail!("expected direct pipeline signal"),
    }
}

fn input_width(p: &PipelineDecl, input: &str) -> Result<u32> {
    let Some(TypeExpr::UInt(w)) = p
        .ports
        .iter()
        .find(|port| port.name.name == input && port.direction == Direction::In)
        .map(|port| &port.ty)
    else {
        bail!("expected UInt pipeline input")
    };
    match &w.kind {
        ExprKind::Ident(id) => p
            .params
            .iter()
            .find(|par| par.name.name == *id)
            .and_then(|par| par.default.as_ref())
            .and_then(super::literal),
        _ => super::literal(w),
    }
    .filter(|w| (2..=1024).contains(w))
    .ok_or_else(|| miette!("expected pipeline width in 2..=1024"))
}

fn sequential(stage: &StageDecl) -> Vec<&Stmt> {
    stage
        .body
        .iter()
        .filter_map(|b| match b {
            ModuleBodyItem::RegBlock(b) => Some(&b.stmts),
            _ => None,
        })
        .flatten()
        .filter(|s| !matches!(s, Stmt::Log(_)))
        .collect()
}

fn output_contract(p: &PipelineDecl, stage: &StageDecl, reg: &str) -> Result<(String, String)> {
    let prefix = stage.name.name.to_ascii_lowercase();
    let mut output = None;
    let mut checks = vec![];
    for b in &stage.body {
        let ModuleBodyItem::CombBlock(b) = b else {
            continue;
        };
        for stmt in &b.stmts {
            let Stmt::Assign(a) = stmt else {
                bail!("expected direct pipeline outputs")
            };
            let port = ident(&a.target)?;
            let field = ident(&a.value)?;
            if !p
                .ports
                .iter()
                .any(|x| x.name.name == port && x.direction == Direction::Out)
                || (field != reg && field != "valid_r")
            {
                bail!("expected direct pipeline data or valid output")
            }
            if field == reg {
                output = Some(port.to_owned());
            }
            checks.push(format!("n_{port} s = n_{prefix}_{field} s"));
        }
    }
    let port = output.ok_or_else(|| miette!("expected direct pipeline data output"))?;
    Ok((port, checks.join(" ∧ ")))
}

// A request register, a single outstanding wait with same-cycle bypass,
// and a response register feeding writeback. Infer the interface from the
// assignments, not the names of the pipeline or its stages.
fn wait_pipeline(p: &PipelineDecl, reset: &str) -> Result<(String, String)> {
    let [first, mid, last] = p.stages.as_slice() else {
        bail!("expected three stages for a request/wait/writeback pipeline")
    };
    if !p.flush_directives.is_empty()
        || !p.stall_conds.is_empty()
        || p.stages.iter().any(|s| s.stall_cond.is_some())
    {
        bail!("wait pipeline proofs do not support additional stalls or flushes")
    }
    let (a, b, c) = (sequential(first), sequential(mid), sequential(last));
    let (
        [Stmt::Assign(req)],
        [Stmt::WaitUntil(guard, _), Stmt::Assign(sample)],
        [Stmt::Assign(out)],
    ) = (a.as_slice(), b.as_slice(), c.as_slice())
    else {
        bail!("expected a registered request, one wait until followed by a response capture, and registered writeback")
    };
    let addr = ident(&req.target)?;
    let data = ident(&sample.target)?;
    let reg = ident(&out.target)?;
    if [addr, data, reg].contains(&"valid_r") {
        bail!("expected pipeline data registers")
    }
    if !matches!(&out.value.kind, ExprKind::FieldAccess(base, f) if ident(base)? == mid.name.name && f.name == data)
    {
        bail!("expected writeback of the wait-stage response")
    }
    let (output, pins) = output_contract(p, last, reg)?;
    let request = ident(&req.value)?;
    let input = ident(&sample.value)?;
    let first = first.name.name.to_ascii_lowercase();
    let mid = mid.name.name.to_ascii_lowercase();
    let last = last.name.name.to_ascii_lowercase();
    let lean = [
        HEADER,
        include_str!("../../proofs/lean_yosys/Prove/WaitPipeline.lean.in"),
    ]
    .concat()
    .replace("@RESET@", reset)
    .replace("@READY@", &control(p, guard)?)
    .replace("@FIRST@", &first)
    .replace("@MID@", &mid)
    .replace("@FINAL@", &last)
    .replace("@ADDR@", &format!("{first}_{addr}"))
    .replace("@DATA@", &format!("{mid}_{data}"))
    .replace("@REQ@", request)
    .replace("@INPUT@", input)
    .replace("@OUTPUT@", &output)
    .replace("@PINS@", &pins)
    .replace("@AW@", &input_width(p, request)?.to_string())
    .replace("@DW@", &input_width(p, input)?.to_string());
    let summary = "request order, conservation, response payloads and eventual delivery \
                   under fair wait readiness";
    Ok((lean, summary.into()))
}

// Infer an identity transport contract from a chain of registered copies.
fn transport(p: &PipelineDecl) -> Result<String> {
    let mut data = String::new();
    let mut previous = None;
    let mut checks = String::new();
    for (i, stage) in p.stages.iter().enumerate() {
        let mut stmts = sequential(stage);
        let mut valid = "true".to_owned();
        if i == 0 && stmts.len() == 2 {
            if let Some(index) = stmts.iter().position(
                |stmt| matches!(stmt, Stmt::Assign(a) if ident(&a.target).ok() == Some("valid_r")),
            ) {
                if let Stmt::Assign(a) = stmts.remove(index) {
                    valid = control(p, &a.value)?;
                }
            }
        }
        let [Stmt::Assign(a)] = stmts.as_slice() else {
            bail!("expected one registered pipeline copy per stage")
        };
        let reg = ident(&a.target)?;
        if reg == "valid_r" {
            bail!("expected pipeline data register")
        }
        if let Some((name, field)) = previous {
            let ExprKind::FieldAccess(base, f) = &a.value.kind else {
                bail!("expected pipeline stage reference")
            };
            if ident(base)? != name || f.name != field {
                bail!("expected pipeline copy from preceding stage")
            }
        } else {
            let input = ident(&a.value)?;
            let width = input_width(p, input)?;
            writeln!(data, "abbrev Word := BitVec {width}").unwrap();
            writeln!(
                data,
                "def source (s : State) : Packet Word := ⟨{valid}, n_{input} s⟩"
            )
            .unwrap();
        }
        previous = Some((stage.name.name.as_str(), reg));
        let prefix = stage.name.name.to_ascii_lowercase();
        let mut signal = format!("{prefix}_{reg}");
        if i + 1 == p.stages.len() {
            (signal, checks) = output_contract(p, stage, reg)?;
        }
        writeln!(data, "def data{i} (s : State) := n_{signal} s").unwrap();
    }
    writeln!(data, "def datapath (s _t : State) : Prop := {}", checks).unwrap();
    Ok(data)
}

pub(super) fn prepare(p: &PipelineDecl) -> Result<(String, String)> {
    let n = p.stages.len();
    let clocks: Vec<_> = p
        .ports
        .iter()
        .filter(|a| matches!(a.ty, TypeExpr::Clock(_)))
        .collect();
    let resets: Vec<_> = p
        .ports
        .iter()
        .filter(|a| matches!(a.ty, TypeExpr::Reset(..)))
        .collect();
    let ([clk], [rst]) = (clocks.as_slice(), resets.as_slice()) else {
        bail!("expected one pipeline clock and reset")
    };
    if clk.direction != Direction::In
        || rst.direction != Direction::In
        || n == 0
        || !p.forward_directives.is_empty()
    {
        bail!("expected nonempty single-clock pipeline without forward directives")
    }
    for stage in &p.stages {
        for b in &stage.body {
            if let ModuleBodyItem::RegBlock(b) = b {
                if b.clock.name != clk.name.name || b.clock_edge != ClockEdge::Rising {
                    bail!("expected rising-edge pipeline")
                }
            }
        }
    }
    let neg = if matches!(rst.ty, TypeExpr::Reset(_, ResetLevel::Low)) {
        "!"
    } else {
        ""
    };
    let reset = format!("{neg}n_{} s", rst.name.name);
    if p.stages
        .iter()
        .flat_map(sequential)
        .any(|s| matches!(s, Stmt::WaitUntil(..) | Stmt::DoUntil { .. }))
    {
        return wait_pipeline(p, &reset);
    }
    let names: Vec<_> = p.stages.iter().map(|a| a.name.name.as_str()).collect();
    let cpu = p.name.name == "CpuPipe" && names == ["Fetch", "Decode", "Execute", "Writeback"];
    let (payload, desc) = if cpu {
        (
            include_str!("../../proofs/lean_yosys/Prove/CpuPayload.lean.in").to_owned(),
            "PC, rd, write enable and local ALU equations",
        )
    } else if p.name.name == "pipelined_adder_32bit" && names == ["Add0", "Add1", "Add2", "Add3"] {
        (
            include_str!("../../proofs/lean_yosys/Prove/AdderPayload.lean.in").to_owned(),
            "33-bit sum",
        )
    } else {
        (transport(p)?, "registered UInt copies")
    };
    let mut stages = String::new();
    let mut clear = vec![];
    let mut links = vec![];
    let mut facts = vec![];
    let mut fair = vec![];
    let mut flows = String::new();
    let mut compose = "flow0".to_owned();
    let mut chain = String::new();
    let mut pending = String::new();
    let mut canceled = String::new();
    // A downstream stall blocks every preceding stage.
    for (i, stage) in p.stages.iter().enumerate().rev() {
        let mut stop = vec![];
        if i + 1 < n {
            stop.push(format!("stop{} s", i + 1))
        }
        for c in &p.stall_conds {
            stop.push(control(p, &c.condition)?)
        }
        if cpu && i == 1 {
            stop.push("hazard s".into())
        } else if let Some(c) = &stage.stall_cond {
            stop.push(control(p, c)?)
        }
        let kill = p
            .flush_directives
            .iter()
            .filter(|f| f.target_stage.name == stage.name.name)
            .map(|f| control(p, &f.condition))
            .collect::<Result<Vec<_>>>()?;
        for (key, terms) in [("stop", stop), ("kill", kill)] {
            let expr = if terms.is_empty() {
                "false".into()
            } else {
                terms.join(" || ")
            };
            let binder = if terms.is_empty() { "_s" } else { "s" };
            writeln!(stages, "def {key}{i} ({binder} : State) : Bool := {expr}").unwrap();
        }
    }
    for (i, stage) in p.stages.iter().enumerate() {
        let prefix = stage.name.name.to_ascii_lowercase();
        let input = if i == 0 {
            "send (source s) (stop0 s)".into()
        } else {
            let j = i - 1;
            format!("send (cell{j} s) (stop{j} s)")
        };
        writeln!(
            stages,
            "def cell{i} (s : State) : Packet Word := ⟨n_{prefix}_valid_r s, data{i} s⟩"
        )
        .unwrap();
        writeln!(stages, "def enter{i} (s : State) := {input}").unwrap();
        clear.push(format!("(cell{i} t).valid = false"));
        links.push(format!(
            "Link (cell{i} s) (enter{i} s) (cell{i} t) (stop{i} s) (kill{i} s)"
        ));
        facts.push(format!("h{i}"));
        // Links and fairness are right-associated. The cancellation list
        // accumulates left-to-right as Account.chain appends each stage.
        let right = ".2".repeat(i);
        let left = ".1".repeat(n - i - 1);
        let part = if i == 0 { "" } else { ".2" };
        fair.push(format!(
            "Fair (fun k => cell{i} (x (k+1))) (fun k => stop{i} (x (k+1)))"
        ));
        write!(
            flows,
            "have flow{i} := flow (enter := fun k => enter{i} (x (k+1)))
    (kill := fun k => kill{i} (x (k+1))) h{i} (fun k => (links k){right}.1)
    (fun k => (safe k){left}{part}) fair{right}.1
  "
        )
        .unwrap();
        if i > 0 {
            compose = format!("Flows.trans ({compose}) flow{i}");
        }
        let lost = format!("cancel (cell{i} s) (enter{i} s) (stop{i} s) (kill{i} s)");
        if i == 0 {
            chain = "account h0".into();
            pending = "words (cell0 s)".into();
            canceled = lost;
        } else {
            chain = format!("Account.chain ({chain}) (account h{i})");
            pending = format!("words (cell{i} s) ++ ({pending})");
            canceled = format!("({canceled}) ++ {lost}");
        }
    }
    let last = n - 1;
    writeln!(
        stages,
        "def accepted (s : State) := words (enter0 s)
def retired (s : State) := words (send (cell{last} s) (stop{last} s))
def pending (s : State) := {pending}
def canceled (s : State) := {canceled}"
    )
    .unwrap();
    fair.push("True".into());
    clear.push("True".into());
    links.push("datapath s t".into());
    Ok((
        [HEADER, TEMPLATE].concat()
            .replace("@RESET@", &reset)
            .replace("@PAYLOAD@", &payload)
            .replace("@STAGES@", &stages)
            .replace("@CLEAR@", &clear.join(" ∧ "))
            .replace("@LINKS@", &links.join(" ∧\n    "))
            .replace("@FACTS@", &facts.join(","))
            .replace("@CHAIN@", &chain)
            .replace("@SPLIT@", if n == 1 { "canceled" } else { "canceled, List.append_eq_nil_iff" })
            .replace("@FAIR@", &fair.join(" ∧\n  "))
            .replace("@FLOWS@", flows.trim_end())
            .replace("@COMPOSE@", &compose),
        format!("conservation, order and payload integrity ({desc}), eventual delivery with fair stage advances and no cancellations"),
    ))
}
