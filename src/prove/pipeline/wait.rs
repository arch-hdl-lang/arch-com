//! Compile source wait guards and register updates into an independent
//! reference machine. The Lean step proof checks the synthesized FSM.
use super::{control, ident, input_width, output_contract, sequential, HEADER};
use crate::prove::literal;
use arch::ast::{
    BinOp, Direction, Expr, ExprKind, ModuleBodyItem, PipelineDecl, RegReset, StageDecl, Stmt,
    TypeExpr,
};
use miette::{bail, miette, Result};
use std::collections::BTreeMap;

const MACHINE: &str = include_str!("../../../proofs/lean_yosys/Prove/WaitMachine.lean.in");
const PIPE: &str = include_str!("../../../proofs/lean_yosys/Prove/WaitPipeline.lean.in");
const WORKER: &str = include_str!("../../../proofs/lean_yosys/Prove/WaitWorker.lean.in");

struct Register {
    signal: String,
    ty: TypeExpr,
    next: String,
}

fn value(
    p: &PipelineDecl,
    regs: &BTreeMap<String, Register>,
    ty: &TypeExpr,
    expr: &Expr,
) -> Result<String> {
    let arithmetic = |op: &BinOp, a: &Expr, b: &Expr| -> Result<String> {
        let symbol = match op {
            BinOp::Add | BinOp::AddWrap => "+",
            BinOp::Sub | BinOp::SubWrap => "-",
            _ => bail!("expected wait-stage addition or subtraction"),
        };
        let left = value(p, regs, ty, a)?;
        let right = value(p, regs, ty, b)?;
        Ok(format!("({left} {symbol} {right})"))
    };
    match &expr.kind {
        ExprKind::Ident(id) => {
            if let Some(reg) = regs.get(id) {
                return Ok(format!("{} s", reg.signal));
            }
            if !p.ports.iter().any(|a| a.name.name == *id && a.direction == Direction::In) {
                bail!("expected wait-stage register or input")
            }
            Ok(format!("n_{id} s"))
        }
        ExprKind::FieldAccess(base, field) => {
            let stage = ident(base)?.to_ascii_lowercase();
            Ok(format!("n_{stage}_{} s", field.name))
        }
        ExprKind::Bool(b) => Ok(b.to_string()),
        ExprKind::Literal(_) => literal(expr)
            .map(|n| n.to_string())
            .ok_or_else(|| miette!("expected decimal wait-stage literal")),
        ExprKind::MethodCall(base, method, args) if method.name == "trunc" => {
            let (TypeExpr::UInt(width), [bits], ExprKind::Binary(op, a, b)) =
                (ty, args.as_slice(), &base.kind)
            else {
                bail!("expected truncated wait-stage addition or subtraction")
            };
            if literal(width).is_none() || literal(width) != literal(bits) {
                bail!("expected truncation to the literal register width")
            }
            arithmetic(op, a, b)
        }
        ExprKind::Binary(op @ (BinOp::AddWrap | BinOp::SubWrap), a, b) => arithmetic(op, a, b),
        _ => bail!("unsupported wait-stage assignment, expected a copy, literal or wrapping sum/difference"),
    }
}

fn effects(
    p: &PipelineDecl,
    mid: &StageDecl,
    stmts: &[&Stmt],
    prefix: &str,
    worker: bool,
) -> Result<(String, String)> {
    let mut regs = BTreeMap::new();
    let mut init_values = BTreeMap::new();
    let clears = p
        .flush_directives
        .iter()
        .filter(|f| f.clear && f.target_stage.name == mid.name.name)
        .map(|f| control(p, &f.condition))
        .collect::<Result<Vec<_>>>()?;
    let mut resets = vec![];
    let mut checks = vec![];
    for item in &mid.body {
        if let ModuleBodyItem::RegDecl(r) = item {
            let signal = format!("n_{prefix}_{}", r.name.name);
            if let RegReset::Inherit(_, reset) | RegReset::Explicit(_, _, _, reset) = &r.reset {
                let init = match &reset.kind {
                    ExprKind::Bool(b) => b.to_string(),
                    _ => literal(reset)
                        .ok_or_else(|| miette!("expected literal wait register reset"))?
                        .to_string(),
                };
                resets.push(format!("{signal} t = {init}"));
                init_values.insert(signal.clone(), init);
            }
            regs.insert(
                r.name.name.clone(),
                Register {
                    next: format!("{signal} s"),
                    signal,
                    ty: r.ty.clone(),
                },
            );
        }
    }
    // All assignments sample pre-edge state. A later enabled assignment
    // wins, including a trailing assignment on the last do..until edge.
    let mut writes = Vec::new();
    let mut enabled = "dispatch s".to_owned();
    let mut index = 0;
    for stmt in stmts {
        match stmt {
            Stmt::WaitUntil(..) | Stmt::DoUntil { .. } => {
                index += 1;
                if let Stmt::DoUntil { body, .. } = stmt {
                    // On the idle fast path a satisfied first guard skips
                    // the body. In a resident phase the exit edge runs it.
                    let held = if index == 1 {
                        "(phase s == 1 || (dispatch s && !advance s))".to_owned()
                    } else {
                        format!("(phase s == {index})")
                    };
                    for action in body {
                        writes.push((held.clone(), action));
                    }
                }
                enabled = format!("((busy s || dispatch s) && current s == {index} && advance s)");
            }
            _ => writes.push((enabled.clone(), *stmt)),
        }
    }
    for (cond, stmt) in writes {
        if matches!(stmt, Stmt::Log(_)) {
            continue;
        }
        let Stmt::Assign(a) = stmt else {
            bail!("expected direct wait-stage assignments")
        };
        let dest = ident(&a.target)?;
        let r = regs
            .get(dest)
            .ok_or_else(|| miette!("expected a wait-stage register target"))?;
        let rhs = value(p, &regs, &r.ty, &a.value)?;
        let next = format!("(bif {cond} then {rhs} else {})", r.next);
        regs.get_mut(dest).unwrap().next = next;
    }
    for r in regs.values() {
        if let Some(init) = init_values.get(&r.signal).filter(|_| !clears.is_empty()) {
            checks.push(format!(
                "{} t = (bif {} then {init} else {})",
                r.signal,
                clears.join(" || "),
                r.next
            ));
        } else {
            checks.push(format!("{} t = {}", r.signal, r.next));
        }
    }
    if worker {
        for item in &mid.body {
            if let ModuleBodyItem::CombBlock(b) = item {
                for stmt in &b.stmts {
                    let Stmt::Assign(a) = stmt else {
                        bail!("expected direct worker outputs")
                    };
                    let port = ident(&a.target)?;
                    let field = ident(&a.value)?;
                    if !regs.contains_key(field) && field != "valid_r" {
                        bail!("expected worker register output")
                    }
                    checks.push(format!("n_{port} s = n_{prefix}_{field} s"));
                }
            }
        }
    }
    resets.push("True".into());
    checks.push("True".into());
    Ok((resets.join(" ∧ "), checks.join(" ∧\n    ")))
}

pub(super) fn machine(
    p: &PipelineDecl,
    mid: &StageDecl,
    worker: bool,
    launch: &str,
    downstream: &str,
    kill: &str,
) -> Result<(String, usize)> {
    let stmts = sequential(mid);
    let guards = stmts
        .iter()
        .filter_map(|s| match s {
            Stmt::WaitUntil(g, _) | Stmt::DoUntil { cond: g, .. } => Some(control(p, g)),
            _ => None,
        })
        .collect::<Result<Vec<_>>>()?;
    let count = guards.len();
    if count == 0 {
        bail!("expected waits in the middle stage")
    }
    let width = usize::BITS - count.leading_zeros();
    let prefix = mid.name.name.to_ascii_lowercase();
    let state = format!("n_{prefix}_fsm_state s");
    let phase = if width == 1 {
        format!("BitVec.ofBool ({state})")
    } else {
        state
    };
    let mut guard = String::from("false");
    for (i, g) in guards.iter().enumerate().rev() {
        guard = format!("bif p == {} then ({g}) else ({guard})", i + 1);
    }
    let (resets, updates) = effects(p, mid, &stmts, &prefix, worker)?;
    let lean = MACHINE
        .replace("@WIDTH@", &width.to_string())
        .replace("@COUNT@", &count.to_string())
        .replace("@GUARD@", &guard)
        .replace("@MID@", &prefix)
        .replace("@PHASE@", &phase)
        .replace("@LAUNCH@", launch)
        .replace("@DOWN@", downstream)
        .replace("@KILL@", kill)
        .replace("@RESETS@", &resets)
        .replace("@EFFECTS@", &updates);
    Ok((lean, count))
}

pub(super) fn prepare(
    p: &PipelineDecl,
    reset: &str,
    memory: Option<&crate::prove::ram::Memory>,
) -> Result<(String, String)> {
    if !p.flush_directives.is_empty()
        || !p.stall_conds.is_empty()
        || p.stages.iter().any(|s| s.stall_cond.is_some())
    {
        bail!("wait pipeline proofs do not support additional stalls or flushes")
    }
    let (mid, worker) = match p.stages.as_slice() {
        [mid] => (mid, true),
        [_, mid, _] => (mid, false),
        _ => bail!("expected a standalone wait worker or request/wait/writeback pipeline"),
    };
    let stmts = sequential(mid);
    let prefix = mid.name.name.to_ascii_lowercase();
    let mut ram_proof = String::new();
    if worker && memory.is_some() {
        bail!("--ram requires a request/wait/writeback pipeline")
    }
    let (tail, launch, summary, provenance) = if let [first, _, last] = p.stages.as_slice() {
        let (a, c) = (sequential(first), sequential(last));
        let ([Stmt::Assign(req)], [Stmt::Assign(out)]) = (a.as_slice(), c.as_slice()) else {
            bail!("expected registered request and writeback")
        };
        let Some(Stmt::Assign(sample)) = stmts.last() else {
            bail!("expected final response capture after the last wait")
        };
        let addr = ident(&req.target)?;
        let data = ident(&sample.target)?;
        let reg = ident(&out.target)?;
        if [addr, data, reg].contains(&"valid_r") {
            bail!("expected pipeline data registers")
        }
        let ExprKind::FieldAccess(base, field) = &out.value.kind else {
            bail!("expected wait-stage reference in writeback")
        };
        if ident(base)? != mid.name.name || field.name != data {
            bail!("expected writeback of the wait-stage response")
        }
        let (output, pins) = output_contract(p, last, reg)?;
        let request = ident(&req.value)?;
        let input = ident(&sample.value)?;
        let first = first.name.name.to_ascii_lowercase();
        let aw = input_width(p, request)?;
        let dw = input_width(p, input)?;
        if let Some(m) = memory {
            if aw < m.addr_width || dw < m.data_width {
                bail!(
                    "--ram requires at least {} address and {} response bits",
                    m.addr_width,
                    m.data_width
                );
            }
            ram_proof = m
                .proof
                .replace("@AW@", &aw.to_string())
                .replace("@DW@", &dw.to_string());
        }
        let (aw, dw) = (aw.to_string(), dw.to_string());
        let tail = PIPE
            .replace("@FIRST@", &first)
            .replace("@FINAL@", &last.name.name.to_ascii_lowercase())
            .replace("@ADDR@", &format!("{first}_{addr}"))
            .replace("@DATA@", &format!("{prefix}_{data}"))
            .replace("@REQ@", request)
            .replace("@INPUT@", input)
            .replace("@OUTPUT@", &output)
            .replace("@PINS@", &pins)
            .replace("@AW@", &aw)
            .replace("@DW@", &dw);
        (
            tail,
            format!("n_{first}_valid_r s"),
            "request order, conservation, end-to-end request and response payload provenance",
            include_str!("../../../proofs/lean_yosys/Prove/Provenance.lean.in")
                .replace("@AW@", &aw)
                .replace("@DW@", &dw),
        )
    } else {
        (
            WORKER.to_owned(),
            "true".into(),
            "iteration conservation, register updates",
            String::new(),
        )
    };
    let (machine, count) = machine(p, mid, worker, &launch, "false", "false")?;
    let path = if worker {
        include_str!("../../../proofs/lean_yosys/Prove/WorkerPath.lean.in")
    } else {
        include_str!("../../../proofs/lean_yosys/Prove/ResponsePath.lean.in")
    };
    let ids = include_str!("../../../proofs/lean_yosys/Prove/WaitIDs.lean.in")
        .replace("@WAIT_PATH@", path)
        .replace("@PROVENANCE@", &provenance);
    let lean = [HEADER, &machine, &tail, &ram_proof]
        .concat()
        .replace("@IDS@", &ids)
        .replace("@RESET@", reset)
        .replace("@MID@", &prefix);
    let extra = memory
        .map(|m| format!(", verified {} RAM reads at dispatch", m.name))
        .unwrap_or_default();
    Ok((
        lean,
        format!("{summary} and eventual delivery under per-phase fairness (wait phases: {count}){extra}"),
    ))
}
