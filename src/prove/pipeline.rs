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

pub(super) fn input_width(p: &PipelineDecl, input: &str) -> Result<u32> {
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

mod chain;
pub(super) mod top;
mod wait;

// Translate one stage update into a Lean function of the incoming word `v`.
// The stage may combine it with literals but no other signal, so the result
// of a transaction is a function of its input word alone.
fn word_expr(
    e: &Expr,
    base: &dyn Fn(&Expr) -> Result<bool>,
    width: u32,
    used: &mut bool,
) -> Result<String> {
    if base(e)? {
        *used = true;
        return Ok("v".into());
    }
    Ok(match &e.kind {
        ExprKind::Literal(_) => {
            let n = super::literal(e)
                .filter(|n| width >= 32 || u64::from(*n) < 1u64 << width)
                .ok_or_else(|| miette!("expected a decimal literal that fits the pipeline word"))?;
            format!("(BitVec.ofNat {width} {n})")
        }
        ExprKind::Unary(UnaryOp::BitNot, a) => {
            format!("(~~~{})", word_expr(a, base, width, used)?)
        }
        ExprKind::Binary(op, a, b) => {
            let op = match op {
                BinOp::AddWrap => "+",
                BinOp::SubWrap => "-",
                BinOp::BitAnd => "&&&",
                BinOp::BitOr => "|||",
                BinOp::BitXor => "^^^",
                _ => bail!("unsupported pipeline stage operator, expected +%, -%, &, |, ^ or ~"),
            };
            format!(
                "({} {op} {})",
                word_expr(a, base, width, used)?,
                word_expr(b, base, width, used)?
            )
        }
        _ => bail!("expected pipeline copy from preceding stage, or its combination with literals using +%, -%, &, |, ^ or ~"),
    })
}

// Infer the transport contract from one registered update per stage. Each
// stage projection gives the final result of the word it holds, so a chain
// of plain copies is the identity transport and its text is unchanged.
fn transport(p: &PipelineDecl, waiting: &[bool]) -> Result<(String, bool)> {
    let mut data = String::new();
    let mut previous: Option<(&str, &str)> = None;
    let mut checks = String::new();
    let mut source = None;
    let mut steps = vec![];
    let mut signals = vec![];
    for (i, stage) in p.stages.iter().enumerate() {
        let mut stmts = sequential(stage);
        // A waiting slot captures its payload on dispatch and must retain
        // it until transfer. All additional writes are checked by phase_step.
        if waiting[i] {
            if !matches!(stmts.first(), Some(Stmt::Assign(_))) {
                bail!(
                    "stage {} must capture its payload before waiting",
                    stage.name.name
                )
            }
            stmts.truncate(1);
        }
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
        let mut used = false;
        let step = if let Some((name, field)) = previous {
            let (_, _, width) = source.as_ref().unwrap();
            let base = |e: &Expr| match &e.kind {
                ExprKind::FieldAccess(base, f) => {
                    if ident(base)? != name || f.name != field {
                        bail!("expected pipeline copy from preceding stage")
                    }
                    Ok(true)
                }
                ExprKind::Ident(_) => bail!("expected pipeline stage reference"),
                _ => Ok(false),
            };
            word_expr(&a.value, &base, *width, &mut used)?
        } else {
            // The single UInt input read by the first stage is the word.
            let found = std::cell::RefCell::new(None::<String>);
            let base = |e: &Expr| match &e.kind {
                ExprKind::Ident(id) => {
                    let mut found = found.borrow_mut();
                    if found.as_ref().is_some_and(|f| f != id) {
                        bail!("expected one pipeline word input")
                    }
                    *found = Some(id.clone());
                    Ok(true)
                }
                ExprKind::FieldAccess(..) => bail!("expected direct pipeline signal"),
                _ => Ok(false),
            };
            // The width is needed for literals, so find the input first.
            let mut probe = false;
            word_expr(&a.value, &base, 1024, &mut probe)?;
            let input = found
                .borrow()
                .clone()
                .ok_or_else(|| miette!("expected direct pipeline signal"))?;
            let width = input_width(p, &input)?;
            let step = word_expr(&a.value, &base, width, &mut used)?;
            source = Some((valid, input, width));
            step
        };
        if !used {
            bail!("expected pipeline copy from preceding stage")
        }
        steps.push(step);
        previous = Some((stage.name.name.as_str(), reg));
        let prefix = stage.name.name.to_ascii_lowercase();
        let mut signal = format!("{prefix}_{reg}");
        if i + 1 == p.stages.len() {
            (signal, checks) = output_contract(p, stage, reg)?;
        }
        signals.push(signal);
    }
    let (valid, input, width) = source.ok_or_else(|| miette!("expected a nonempty pipeline"))?;
    writeln!(data, "abbrev Word := BitVec {width}").unwrap();
    let n = steps.len();
    let computes = steps.iter().any(|step| step != "v");
    if !computes {
        writeln!(
            data,
            "def source (s : State) : Packet Word := ⟨{valid}, n_{input} s⟩"
        )
        .unwrap();
        for (i, signal) in signals.iter().enumerate() {
            writeln!(data, "def data{i} (s : State) := n_{signal} s").unwrap();
        }
    } else {
        // `after i` applies the stages following stage i, so a word held in
        // stage i already denotes the result it will retire with.
        for (i, step) in steps.iter().enumerate() {
            writeln!(data, "def step{i} (v : Word) : Word := {step}").unwrap();
        }
        writeln!(data, "def after{} (v : Word) : Word := v", n - 1).unwrap();
        for i in (0..n - 1).rev() {
            writeln!(
                data,
                "def after{i} (v : Word) : Word := after{} (step{} v)",
                i + 1,
                i + 1
            )
            .unwrap();
        }
        writeln!(data, "def compute (v : Word) : Word := after0 (step0 v)").unwrap();
        writeln!(
            data,
            "def rawSource (s : State) : Packet Word := ⟨{valid}, n_{input} s⟩"
        )
        .unwrap();
        writeln!(
            data,
            "def source (s : State) : Packet Word := ⟨{valid}, compute (n_{input} s)⟩"
        )
        .unwrap();
        for (i, signal) in signals.iter().enumerate() {
            writeln!(data, "def data{i} (s : State) := after{i} (n_{signal} s)").unwrap();
        }
    }
    writeln!(data, "def datapath (s _t : State) : Prop := {}", checks).unwrap();
    Ok((data, computes))
}

pub(super) fn prepare(
    p: &PipelineDecl,
    memory: Option<&super::ram::Memory>,
) -> Result<(String, String)> {
    let (proof, description, _) = prepare_inner(p, memory, false)?;
    Ok((proof, description))
}

// A single wait can also implement a transport, rather than the
// request/response contract selected by standalone arch prove.
pub(super) fn prepare_transport(
    p: &PipelineDecl,
    input: &str,
    valid_out: &str,
) -> Result<(String, bool, bool)> {
    let first = p
        .stages
        .first()
        .ok_or_else(|| miette!("expected a nonempty pipeline"))?;
    if has_wait(first) {
        bail!("first stage must accept input before any waiting stage")
    }
    // Preserve the established in_valid contract if explicitly present.
    // Otherwise the direct Bool input captured by valid_r defines acceptance.
    let named_valid = p
        .ports
        .iter()
        .any(|port| port.direction == Direction::In && port.name.name == "in_valid");
    let mut data = false;
    let mut valid = false;
    for stmt in sequential(first) {
        if let Stmt::Assign(a) = stmt {
            if ident(&a.target)? == "valid_r" {
                let source = ident(&a.value)?;
                valid = (!named_valid || source == "in_valid")
                    && p.ports.iter().any(|port| {
                        port.direction == Direction::In
                            && port.name.name == source
                            && matches!(port.ty, TypeExpr::Bool)
                    });
            } else {
                data = mentions(&a.value, input);
            }
        }
    }
    if !data || !valid {
        let valid_name = if named_valid {
            "in_valid"
        } else {
            "a Bool valid input"
        };
        bail!("first stage must capture {input} and {valid_name} directly")
    }
    // output_contract checks each direct assignment, but arch prove also
    // accepts pipelines without an externally visible valid signal.
    let last = p.stages.last().unwrap();
    let drives_valid = last.body.iter().any(|item| {
        let ModuleBodyItem::CombBlock(block) = item else {
            return false;
        };
        block.stmts.iter().any(|stmt| {
            matches!(stmt, Stmt::Assign(a) if ident(&a.target).ok() == Some(valid_out)
                && ident(&a.value).ok() == Some("valid_r"))
        })
    });
    if !drives_valid {
        bail!("last stage must drive {valid_out} directly from valid_r")
    }
    let (proof, _, computes) = prepare_inner(p, None, true)?;
    Ok((proof, p.stages.iter().any(has_wait), computes))
}

fn mentions(e: &Expr, name: &str) -> bool {
    match &e.kind {
        ExprKind::Ident(id) => id == name,
        ExprKind::Unary(_, a) => mentions(a, name),
        ExprKind::Binary(_, a, b) => mentions(a, name) || mentions(b, name),
        _ => false,
    }
}

fn has_wait(stage: &StageDecl) -> bool {
    sequential(stage)
        .iter()
        .any(|stmt| matches!(stmt, Stmt::WaitUntil(..) | Stmt::DoUntil { .. }))
}

fn prepare_inner(
    p: &PipelineDecl,
    memory: Option<&super::ram::Memory>,
    transport_only: bool,
) -> Result<(String, String, bool)> {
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
    let waiting: Vec<_> = p.stages.iter().map(has_wait).collect();
    let count = waiting.iter().filter(|w| **w).count();
    if count == 1 && !transport_only {
        let (proof, description) = wait::prepare(p, &reset, memory)?;
        return Ok((proof, description, false));
    }
    if memory.is_some() {
        bail!("--ram requires a request/wait/writeback pipeline")
    }
    let multi = count > 0;
    let names: Vec<_> = p.stages.iter().map(|a| a.name.name.as_str()).collect();
    let cpu = !transport_only
        && !multi
        && p.name.name == "CpuPipe"
        && names == ["Fetch", "Decode", "Execute", "Writeback"];
    let (payload, desc, computes) = if cpu {
        (
            include_str!("../../proofs/lean_yosys/Prove/CpuPayload.lean.in").to_owned(),
            "PC, rd, write enable and local ALU equations",
            false,
        )
    } else if !transport_only
        && !multi
        && p.name.name == "pipelined_adder_32bit"
        && names == ["Add0", "Add1", "Add2", "Add3"]
    {
        (
            include_str!("../../proofs/lean_yosys/Prove/AdderPayload.lean.in").to_owned(),
            "33-bit sum",
            false,
        )
    } else {
        let (contract, computes) = transport(p, &waiting)?;
        let desc = if computes {
            "result of the registered UInt stage updates"
        } else {
            "registered UInt copies"
        };
        (contract, desc, computes)
    };
    let mut proof = if multi {
        chain::Chain::build(p, &waiting)?
    } else {
        chain::Chain::default()
    };
    let proof_conditions = proof.conditions;
    let mut stages = std::mem::take(&mut proof.machines);
    let mut clear = vec![];
    let mut links = vec![];
    let mut facts = vec![];
    let mut fair = vec![];
    let mut paths = String::new();
    let mut tracks = String::new();
    let mut tag = "id".to_string();
    let mut input_ok = "source_ok".to_string();
    let mut flows = String::new();
    let mut compose = "flow0".to_owned();
    let mut chain = String::new();
    let mut pending = String::new();
    let mut canceled = String::new();
    // A downstream stall blocks every preceding stage.
    for (i, stage) in p.stages.iter().enumerate().rev() {
        if multi {
            continue;
        }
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
        let valid = if waiting[i] {
            format!("Gate{i}.busy s || n_{prefix}_valid_r s")
        } else {
            format!("n_{prefix}_valid_r s")
        };
        writeln!(
            stages,
            "def cell{i} (s : State) : Packet Word := ⟨{valid}, data{i} s⟩"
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
        // Use the same RTL Link as the payload proof. The tag is held on
        // stalls and transferred from the previous stage on advances.
        let path = if i == 0 {
            String::new()
        } else {
            format!("Ghost.join (path{} x) ", i - 1)
        };
        writeln!(
            paths,
            "def path{i} (x : Nat → State) := {path}(Ghost.stage
  (fun k => cell{i} (x (k+1))) (fun k => enter{i} (x (k+1)))
  (fun k => stop{i} (x (k+1))) (fun k => kill{i} (x (k+1))) {tag})"
        )
        .unwrap();
        let join = if i == 0 {
            String::new()
        } else {
            format!("step{}.joined ", i - 1)
        };
        write!(
            tracks,
            "have step{i} : Ghost.Tracks (valueAt x) (arrivals x) id (path{i} x) (FairRun x) :=
    {join}(Ghost.track (enter := fun k => enter{i} (x (k+1))) (input := {tag})
      (cell := fun k => cell{i} (x (k+1))) (stop := fun k => stop{i} (x (k+1)))
      (kill := fun k => kill{i} (x (k+1))) {input_ok} h{i}
      (fun k => (links k){right}.1) (fun (f : FairRun x) => f{right}.1))
  "
        )
        .unwrap();
        tag = format!("(path{i} x).tag");
        input_ok = format!("step{i}.data");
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
    if multi {
        for (i, stage) in p.stages.iter().enumerate() {
            links.push(format!(
                "n_{}_stall s = stop{i} s",
                stage.name.name.to_ascii_lowercase()
            ));
        }
    }
    links.push("datapath s t".into());
    write!(tracks, "exact step{last}").unwrap();
    let ghost = include_str!("../../proofs/lean_yosys/Prove/Ghost.lean.in")
        .replace("@PATHS@", &paths)
        .replace("@TRACKS@", &tracks)
        .replace("@LAST_PATH@", &format!("path{last} x"))
        .replace("@ID_FAIR@", if multi { "FairGuards" } else { "FairRun" })
        .replace(
            "@ADVANCES@",
            if multi {
                "(fair_advances r fair)"
            } else {
                "fair"
            },
        );
    // State the standalone result over the words presented to the pipeline.
    let raw = if !transport_only && computes {
        include_str!("../../proofs/lean_yosys/Prove/ComputedSide.lean.in").replace("@NS@", "Pipe")
    } else {
        String::new()
    };
    Ok((
        proof.finish(
            [HEADER, TEMPLATE]
                .concat()
                .replace("@RESET@", &reset)
                .replace("@PAYLOAD@", &payload)
                .replace("@STAGES@", &stages)
                .replace("@CLEAR@", &clear.join(" ∧ "))
                .replace("@LINKS@", &links.join(" ∧\n    "))
                .replace("@GHOST@", &ghost)
                .replace("@FACTS@", &facts.join(","))
                .replace("@CHAIN@", &chain)
                .replace(
                    "@SPLIT@",
                    if n == 1 {
                        "canceled"
                    } else {
                        "canceled, List.append_eq_nil_iff"
                    },
                )
                .replace("@FAIR@", &fair.join(" ∧\n  "))
                .replace("@FLOWS@", flows.trim_end())
                .replace("@COMPOSE@", &compose),
        ) + &raw,
        if multi {
            format!("{count} waiting stages, conservation, ordered payloads and eventual delivery under per-phase guard fairness{}",proof_conditions)
        } else {
            format!("conservation, order and payload integrity ({desc}), eventual delivery with fair stage advances and no cancellations")
        },
        computes,
    ))
}
