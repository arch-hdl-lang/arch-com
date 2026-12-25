//! Specialize the gold ingress logic to one accepted word. This is only a
//! candidate. Both original, unspecialized tops must pass the Lean proofs.
use super::{policy, run_check_multi, Codegen, Item, MultiSource};
use crate::prove::export_model;
use arch::ast::{BinOp, Direction, Expr, ExprKind, ModuleBodyItem as Body, Stmt};
use miette::{bail, miette, IntoDiagnostic, Result};
use std::{fs, path::Path};

fn ident(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Ident(n) => Some(n),
        _ => None,
    }
}

pub(super) fn gold(file: &Path, parent: Option<&Path>, dir: &Path) -> Result<policy::Spec> {
    let mut files = vec![file.to_owned()];
    if let Some(parent) = parent {
        files.push(parent.to_owned());
    }
    let ms = MultiSource::from_files(&files)?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    let [Item::Pipeline(p), Item::Module(m)] = ast.items.as_slice() else {
        bail!("expected a pipeline and its gold controller")
    };
    let first = p
        .stages
        .first()
        .ok_or_else(|| miette!("expected an ingress stage"))?;
    let mut flush = p
        .flush_directives
        .iter()
        .filter(|f| f.target_stage.name == first.name.name);
    let port = flush
        .next()
        .and_then(|f| ident(&f.condition))
        .ok_or_else(|| miette!("expected a direct ingress flush input"))?;
    if flush.next().is_some() {
        bail!("expected a single ingress flush")
    }
    let mut top = m.clone();
    let instance = top
        .body
        .iter()
        .find_map(|b| match b {
            Body::Inst(i) if i.module_name.name == p.name.name => Some(i),
            _ => None,
        })
        .ok_or_else(|| miette!("missing gold pipeline instance"))?;
    let discard = instance
        .connections
        .iter()
        .find(|c| c.port_name.name == port)
        .and_then(|c| ident(&c.signal))
        .ok_or_else(|| miette!("expected a named ingress flush driver"))?
        .to_owned();

    // Follow the actual in_ready assignment. No convention for the names
    // of the handshake, discard signal or policy registers is needed.
    let ready = m
        .body
        .iter()
        .find_map(|b| match b {
            Body::CombBlock(block) => block.stmts.iter().find_map(|s| match s {
                Stmt::Assign(a) if ident(&a.target) == Some("in_ready") => ident(&a.value),
                _ => None,
            }),
            _ => None,
        })
        .ok_or_else(|| miette!("expected in_ready driven by a named signal"))?;
    top.body.retain(|b| !matches!(b, Body::Inst(_)));
    let mut found = false;
    for b in &mut top.body {
        if let Body::LetBinding(l) = b {
            if let ExprKind::Binary(BinOp::And, a, b) = &l.value.kind {
                let args = (ident(a), ident(b));
                if args == (Some("in_valid"), Some(ready))
                    || args == (Some(ready), Some("in_valid"))
                {
                    l.value.kind = ExprKind::Bool(true);
                    found = true;
                }
            }
        }
    }
    if !found {
        bail!("expected a let binding for in_valid and {ready}")
    }
    let sv = Codegen::new(&symbols, &ast, overloads)
        .with_suppress_auto_sva(true)
        .generate_items(&[Item::Module(top)]);
    // Remove all physical interface roots. A remaining dependency on
    // timing/control inputs is undriven and must fail check -assert.
    let mut commands = format!("cd {}\nproc\ndelete -output w:*\n", m.name.name);
    for pin in &m.ports {
        let n = pin.name.name.as_str();
        if pin.direction == Direction::In && !matches!(n, "clk" | "rst" | "data_in") {
            commands.push_str(&format!("delete -input w:{n}\n"));
        }
    }
    commands.push_str(&format!(
        "expose w:{discard}\ncd ..\nopt_clean -purge\nopt -keepdc\ncheck -assert\ndffunmap"
    ));
    export_model(dir, "policy", &sv, &commands)?;
    let smt = fs::read_to_string(dir.join("policy.smt2")).into_diagnostic()?;
    let mut regs = Vec::new();
    for line in smt
        .lines()
        .filter_map(|l| l.strip_prefix("; yosys-smt2-register "))
    {
        let (name, width) = line
            .split_once(' ')
            .ok_or_else(|| miette!("invalid register metadata"))?;
        regs.push((name.to_owned(), width.parse::<u32>().into_diagnostic()?));
    }
    policy::from_model(&smt, regs, &discard)
}
