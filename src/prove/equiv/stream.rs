//! Compare the delivered word streams of a `fifo` and a linklist queue.
//! Each side keeps the proof `arch prove` gives it. The comparison uses only
//! their ordered-payload theorems, so the two need not agree in any cycle.
use super::super::{check_lean, export_model, linklist, output, FifoShape, SINGLE_CLOCK};
use super::Args;
use crate::{run_check_multi, Codegen, MultiSource};
use arch::ast::Item;
use miette::{bail, IntoDiagnostic, Result, WrapErr};
use std::{fs, path::Path};

pub(super) fn candidate(items: &[Item]) -> bool {
    matches!(items, [Item::Fifo(_)] | [Item::Linklist(_)])
}

struct Side {
    stem: &'static str,
    namespace: &'static str,
    name: String,
    depth: u32,
    width: u32,
    sv: String,
    proof: String,
}

fn prepare(file: &Path) -> Result<Side> {
    let ms = MultiSource::from_files(std::slice::from_ref(&file.to_owned()))?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    let [item] = ast.items.as_slice() else {
        bail!("expected one fifo or one linklist declaration")
    };
    let sv = Codegen::new(&symbols, &ast, overloads)
        .with_suppress_auto_sva(true)
        .generate_items(std::slice::from_ref(item));
    let side = match item {
        Item::Fifo(f) => {
            let shape = FifoShape::check(f, None)?;
            if shape.dual {
                bail!("expected a single-clock fifo")
            }
            Side {
                stem: "fifo",
                namespace: "Fifo",
                name: f.name.name.clone(),
                depth: shape.depth,
                width: shape.width,
                sv,
                proof: shape.proof(),
            }
        }
        Item::Linklist(l) => {
            let shape = linklist::Shape::check(l)?;
            if shape.heads > 1 {
                bail!("expected a single-head linklist queue: a fifo is one queue")
            }
            if shape.stack {
                bail!("expected a linklist queue: a stack does not deliver a fifo's word order")
            }
            if shape.pool {
                // That proof holds under assumptions about the requests,
                // which a FIFO has no counterpart for.
                bail!("arch prove-equiv compares a linklist queue without `op alloc` and `op free`")
            }
            Side {
                stem: "linklist",
                namespace: "Linklist",
                name: l.name.name.clone(),
                depth: shape.depth,
                width: shape.width,
                sv: shape.specialize(&sv)?,
                proof: shape.proof(),
            }
        }
        _ => bail!("expected one fifo or one linklist declaration"),
    };
    if !side
        .name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        bail!("unsupported construct identifier");
    }
    Ok(side)
}

pub(super) fn run(args: Args) -> Result<()> {
    if args.top.is_some() || args.gate_staged_ops || args.transactions || args.power_up {
        bail!("--top, --gate-staged-ops, --transactions and --power-up do not apply to queues")
    }
    let gold = prepare(args.gold()).wrap_err("invalid gold design")?;
    let gate = prepare(&args.gate).wrap_err("invalid gate design")?;
    if gold.stem == gate.stem {
        bail!("expected one fifo and one linklist queue")
    }
    if gold.width != gate.width {
        bail!(
            "word widths differ: {} carries {} bits and {} carries {}",
            gold.name,
            gold.width,
            gate.name,
            gate.width
        )
    }
    let plan = args.trace.plan(&args.out_dir);
    let (_temp, dir) = output(&args.lean_project, args.out_dir)?;
    // One Lean file: the FIFO proof, the linklist proof, then the comparison.
    let (fifo, list) = if gold.stem == "fifo" {
        (&gold, &gate)
    } else {
        (&gate, &gold)
    };
    let mut lean = String::new();
    for side in [fifo, list] {
        export_model(
            &dir,
            side.stem,
            &side.sv,
            &format!(
                "prep -flatten -top {}\ncheck -assert\nmemory_map\n{SINGLE_CLOCK}",
                side.name
            ),
        )?;
        let open = format!("namespace {}", side.namespace);
        let (header, body) = side
            .proof
            .split_once(&open)
            .ok_or_else(|| miette::miette!("missing {} template", side.stem))?;
        if lean.is_empty() {
            lean.push_str(header);
        }
        lean.push_str(&open);
        // Each import gets its own unfolding tactic.
        lean.push_str(&body.replace("unfold_rtl", &format!("unfold_{}", side.stem)));
        lean.push('\n');
    }
    lean.push_str(include_str!(
        "../../../proofs/lean_yosys/Prove/QueueStream.lean.in"
    ));
    let path = dir.join("Equiv.lean");
    fs::write(&path, lean).into_diagnostic()?;
    check_lean(&args.lean_project, &path, true, false, &plan)?;
    println!(
        "PROVED {} (fifo, depth {}) and {} (linklist, depth {}) deliver the same stream of \
         {}-bit words via Lean: if the accepted words agree position by position, so do the \
         delivered words, for any timing of either side (no fairness assumption)",
        fifo.name, fifo.depth, list.name, list.depth, fifo.width
    );
    Ok(())
}
