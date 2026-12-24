//! Compare transport histories after removing cycles with no transfer.
use super::{
    check_lean, literal, output, run_check_multi, Args, Codegen, Direction, Item, MultiSource,
    TypeExpr,
};
use crate::prove::{export_model, pipeline};
use miette::{bail, IntoDiagnostic, Result, WrapErr};
use std::{fs, path::PathBuf};

struct Design {
    name: String,
    width: u32,
    sv: String,
    proof: String,
    waits: bool,
}

fn compile(file: &PathBuf, top: Option<&str>) -> Result<Design> {
    let ms = MultiSource::from_files(std::slice::from_ref(file))?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    let [Item::Pipeline(p)] = ast.items.as_slice() else {
        bail!("expected one transport pipeline per file")
    };
    if !p.params.is_empty() || top.is_some_and(|t| t != p.name.name) {
        bail!("expected a concrete transport pipeline matching --top")
    }
    let width = pipeline::input_width(p, "data_in")?;
    let mut outputs = 0;
    for port in &p.ports {
        match (&port.direction, port.name.name.as_str(), &port.ty) {
            (Direction::In, "data_in", TypeExpr::UInt(_))
            | (Direction::In, _, TypeExpr::Bool | TypeExpr::Clock(_) | TypeExpr::Reset(..)) => (),
            (Direction::Out, "data_out", TypeExpr::UInt(w)) if literal(w) == Some(width) => {
                outputs += 1
            }
            (Direction::Out, "out_valid", TypeExpr::Bool) => outputs += 1,
            _ => bail!("expected data_in, Bool controls, data_out and out_valid"),
        }
    }
    if outputs != 2 {
        bail!("expected data_out and out_valid")
    }
    let (proof, waits) = pipeline::prepare_transport(p)?;
    let sv = Codegen::new(&symbols, &ast, overloads)
        .with_suppress_auto_sva(true)
        .generate_items(&ast.items);
    Ok(Design {
        name: p.name.name.clone(),
        width,
        sv,
        proof,
        waits,
    })
}

pub(super) fn run(args: Args) -> Result<()> {
    let gold = compile(&args.gold, args.top.as_deref()).wrap_err("invalid gold transport")?;
    let gate = compile(&args.gate, args.top.as_deref()).wrap_err("invalid gate transport")?;
    if gold.width != gate.width {
        bail!("transport word widths must match")
    }
    let (_tmp, dir) = output(&args.lean_project, args.out_dir)?;
    let mut lean = String::new();
    let mut relation =
        include_str!("../../../proofs/lean_yosys/Prove/Transaction.lean.in").to_owned();
    for (ns, stem, design) in [("Gold", "gold", gold), ("Gate", "gate", gate)] {
        // Preserve the stage signals used to check the transfer equations.
        let commands = format!(
            "setattr -set keep 1 w:*\nprep -flatten -top {}\ncheck -assert\nmemory_map\nasync2sync\nopt\ndffunmap",
            design.name
        );
        export_model(&dir, stem, &design.sv, &commands)?;
        // Each tactic searches its own namespace for imported definitions.
        let (header, body) = design
            .proof
            .split_once("namespace Pipe")
            .ok_or_else(|| miette::miette!("missing pipeline template"))?;
        if lean.is_empty() {
            lean.push_str(header);
        }
        lean.push_str(&format!("namespace {ns}"));
        lean.push_str(
            &body
                .replace("`Pipe", &format!("`{ns}"))
                .replace("end Pipe", &format!("end {ns}"))
                .replace("pipeline.smt2", &format!("{stem}.smt2"))
                .replace("unfold_pipe", &format!("unfold_{stem}")),
        );
        lean.push('\n');
        relation = relation.replace(
            &format!("@{ns}Fair@"),
            if design.waits {
                "FairGuards"
            } else {
                "FairRun"
            },
        );
    }
    lean.push_str(&relation);
    let file = dir.join("Equiv.lean");
    fs::write(&file, lean).into_diagnostic()?;
    check_lean(&args.lean_project, &file, false, true)?;
    println!("PROVED transaction equivalence via Lean after reset: matching accepted words and canceled IDs imply equal retired prefixes and equal outputs after drain (finite batches, fair progress)");
    Ok(())
}
