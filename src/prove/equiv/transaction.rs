//! Compare transport histories after removing cycles with no transfer.
use super::{
    check_lean, literal, output, run_check_multi, Args, Codegen, Direction, Item, MultiSource,
    TypeExpr,
};
use crate::prove::{export_model, pipeline};
use miette::{bail, IntoDiagnostic, Result, WrapErr};
use std::{fmt::Write, fs, path::PathBuf};

struct Design {
    name: String,
    width: u32,
    sv: String,
    proof: String,
    waits: bool,
    flush: Vec<bool>,
    // Stage updates that transform the word, with their Lean definitions.
    computed: Option<Vec<String>>,
}

fn compile(file: &PathBuf, top: Option<&str>, combined: bool) -> Result<Design> {
    let ms = MultiSource::from_files(std::slice::from_ref(file))?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    let p = match ast.items.as_slice() {
        [Item::Pipeline(p)] if !combined => p,
        [Item::Pipeline(p), Item::Module(_)] if combined => p,
        _ if combined => bail!(
            "expected a pipeline followed by its controller module per file, or supply --gold-top and --gate-top"
        ),
        _ => bail!("expected one transport pipeline per file"),
    };
    if !p.params.is_empty() || top.is_some_and(|t| t != p.name.name) {
        bail!("expected a concrete transport pipeline matching --top")
    }
    // Infer the transport interface by type and use, not cross-design names.
    let mut input = None;
    let mut output = None;
    let mut valid = None;
    for port in &p.ports {
        match (&port.direction, &port.ty) {
            (Direction::In, TypeExpr::UInt(_)) if input.is_none() => {
                input = Some(port.name.name.as_str())
            }
            (Direction::In, TypeExpr::Bool | TypeExpr::Clock(_) | TypeExpr::Reset(..)) => (),
            (Direction::Out, TypeExpr::UInt(w)) if output.is_none() => output = Some(w),
            (Direction::Out, TypeExpr::Bool) if valid.is_none() => {
                valid = Some(port.name.name.as_str())
            }
            _ => {
                bail!("expected one UInt input, Bool controls, one UInt output and one Bool output")
            }
        }
    }
    let (Some(input), Some(output), Some(valid)) = (input, output, valid) else {
        bail!("expected a UInt transport with a valid output")
    };
    let width = pipeline::input_width(p, input)?;
    if literal(output) != Some(width) {
        bail!("transport word widths must match")
    }
    let (proof, waits, computes) = pipeline::prepare_transport(p, input, valid)?;
    let computed = computes.then(|| {
        let mut names = vec!["compute".to_owned()];
        for i in 0..p.stages.len() {
            names.push(format!("step{i}"));
            names.push(format!("after{i}"));
        }
        names
    });
    let sv = Codegen::new(&symbols, &ast, overloads)
        .with_suppress_auto_sva(true)
        .generate_items(&ast.items[..1]);
    Ok(Design {
        name: p.name.name.clone(),
        width,
        sv,
        proof,
        waits,
        computed,
        flush: p
            .stages
            .iter()
            .map(|stage| {
                p.flush_directives
                    .iter()
                    .any(|f| f.target_stage.name == stage.name.name)
            })
            .collect(),
    })
}

pub(super) fn run(args: Args, combined: bool) -> Result<()> {
    if args.gate_staged_ops {
        bail!("controller proofs do not support --gate-staged-ops")
    }
    if args.power_up && !combined && args.gold_top.is_none() {
        bail!("--power-up needs both controller tops")
    }
    let gold =
        compile(args.gold(), args.top.as_deref(), combined).wrap_err("invalid gold transport")?;
    let gate =
        compile(&args.gate, args.top.as_deref(), combined).wrap_err("invalid gate transport")?;
    if gold.width != gate.width {
        bail!("transport word widths must match")
    }
    let plan = args.trace.plan(&args.out_dir);
    let (_tmp, dir) = output(&args.lean_project, args.out_dir)?;
    if args.power_up {
        fs::write(dir.join("gold.sv"), &gold.sv).into_diagnostic()?;
        fs::write(dir.join("gate.sv"), &gate.sv).into_diagnostic()?;
        let top = |file, parent: &Option<PathBuf>| parent.as_ref().unwrap_or(file).clone();
        let (gold_top, gate_top) = (
            top(
                args.gold.as_ref().expect("clap requires --gold"),
                &args.gold_top,
            ),
            top(&args.gate, &args.gate_top),
        );
        return super::powerup::run(
            &dir,
            &args.lean_project,
            [
                (
                    args.gold.as_ref().expect("clap requires --gold"),
                    &gold_top,
                    "Gold",
                ),
                (&args.gate, &gate_top, "Gate"),
            ],
            gold.width,
            args.reset_cycles,
            &plan,
        );
    }
    let spec = if let Some(file) = &args.policy {
        Some(super::policy::compile(file, &dir, gold.width)?)
    } else if combined || args.gold_top.is_some() {
        Some(
            super::extract::gold(
                args.gold.as_ref().expect("clap requires --gold"),
                args.gold_top.as_deref(),
                &dir,
            )
            .wrap_err("cannot extract a transaction policy from gold, try --policy")?,
        )
    } else {
        None
    };
    let mut tops = String::new();
    if let Some(reference) = &spec {
        tops.push_str(&reference.lean);
        tops.push_str(include_str!(
            "../../../proofs/lean_yosys/Prove/Ingress.lean.in"
        ));
        if gold.computed.is_some() || gate.computed.is_some() {
            tops.push_str(include_str!(
                "../../../proofs/lean_yosys/Prove/IngressComputed.lean.in"
            ));
        }
    }
    let mut lean = String::new();
    let mut relation =
        include_str!("../../../proofs/lean_yosys/Prove/Transaction.lean.in").to_owned();
    relation.push_str(include_str!(
        "../../../proofs/lean_yosys/Prove/SharedFlush.lean.in"
    ));
    relation.push_str(&controller("Gold", &gold.flush));
    relation.push_str(&controller("Gate", &gate.flush));
    relation.push_str(include_str!(
        "../../../proofs/lean_yosys/Prove/FlushEquiv.lean.in"
    ));
    // Histories of results only compare meaningfully when both sides apply
    // the same function, so a computing side adds that obligation.
    let computing = gold.computed.is_some() || gate.computed.is_some();
    let unfold: Vec<String> = [("Gold", &gold.computed), ("Gate", &gate.computed)]
        .iter()
        .flat_map(|(ns, names)| {
            let names = (*names).clone().unwrap_or_else(|| vec!["compute".into()]);
            names.into_iter().map(move |name| format!("{ns}.{name}"))
        })
        .collect();
    let fair = |waits| if waits { "FairGuards" } else { "FairRun" };
    let (gf, df) = (fair(gold.waits), fair(gate.waits));
    let can_flush = gold.flush.contains(&true) && gate.flush.contains(&true);
    for (ns, stem, design) in [("Gold", "gold", gold), ("Gate", "gate", gate)] {
        // Preserve the stage signals used to check the transfer equations.
        let commands = format!(
            "setattr -set keep 1 w:*\nprep -flatten -top {}\ncheck -assert\nmemory_map\nasync2sync\nopt -keepdc\ndffunmap",
            design.name
        );
        export_model(&dir, stem, &design.sv, &commands)?;
        if let Some(reference) = &spec {
            let (file, parent) = if ns == "Gold" {
                (
                    args.gold.as_ref().expect("clap requires --gold"),
                    &args.gold_top,
                )
            } else {
                (&args.gate, &args.gate_top)
            };
            let parent = parent.as_ref().unwrap_or(file);
            tops.push_str(&super::upstream::verify(
                &dir,
                file,
                parent,
                ns,
                reference,
                design.width,
                &design.flush,
                computing,
            )?);
        }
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
        if computing {
            if design.computed.is_none() {
                lean.push_str(&format!(
                    "namespace {ns}\ndef compute (v : Word) : Word := v\ndef rawSource (s : State) : YosysLean.Pipeline.Packet Word := source s\nend {ns}\n"
                ));
            }
            lean.push_str(
                &include_str!("../../../proofs/lean_yosys/Prove/ComputedSide.lean.in")
                    .replace("@NS@", ns),
            );
        }
    }
    if computing {
        relation.push_str(
            &include_str!("../../../proofs/lean_yosys/Prove/ComputedEquiv.lean.in")
                .replace("@UNFOLD@", &unfold.join(", ")),
        );
    }
    if spec.is_some() {
        relation.push_str(&tops);
        for ns in ["Gold", "Gate"] {
            relation.push_str(
                &if computing {
                    include_str!("../../../proofs/lean_yosys/Prove/RefinementComputed.lean.in")
                } else {
                    include_str!("../../../proofs/lean_yosys/Prove/Refinement.lean.in")
                }
                .replace("@NS@", ns),
            );
        }
        relation.push_str(if computing {
            include_str!("../../../proofs/lean_yosys/Prove/ControlledEquivComputed.lean.in")
        } else {
            include_str!("../../../proofs/lean_yosys/Prove/ControlledEquiv.lean.in")
        });
    }
    relation = relation.replace("@GoldFair@", gf).replace("@GateFair@", df);
    lean.push_str(&relation);
    let file = dir.join("Equiv.lean");
    fs::write(&file, lean).into_diagnostic()?;
    check_lean(&args.lean_project, &file, false, true, &plan)?;
    if spec.is_some() {
        let description = match args.policy {
            Some(file) => format!("ARCH policy {}", file.display()),
            None => "the extracted gold policy".to_owned(),
        };
        println!("PROVED both controllers refine {description} on accepted words via Lean");
        println!("  Equal input histories give consistent retirement prefixes, and equal canceled IDs and outputs after fair drain.");
        return Ok(());
    }
    let policy = if can_flush {
        "shared flush policy"
    } else {
        "empty flush policy (a pipeline has no flush directives)"
    };
    println!("PROVED transaction equivalence via Lean after reset under the {policy}");
    println!("  Matching accepted words give consistent retired prefixes without fairness.");
    println!("  With fair progress, cancellation agrees per ID and finite batches drain to equal outputs.");
    if computing {
        println!("  Both pipelines compute the same function of each accepted word.");
    }
    Ok(())
}

// Use the same source-derived kill predicates as the RTL Link proofs. A
// pipeline can cancel early, with its last flushable stage as the deadline.
// Stages without directives require no assumptions, even after the deadline.
fn controller(ns: &str, flush: &[bool]) -> String {
    let deadline = flush.iter().rposition(|&can| can);
    let mut conditions = Vec::new();
    let mut bindings = Vec::new();
    let mut steps = String::new();
    let mut clear = Vec::new();
    if deadline.is_none() {
        conditions.push("policy = (fun _ => false)".into());
        bindings.push("none".into());
    }
    for (i, &can) in flush.iter().enumerate() {
        let input = if i == 0 {
            "id".to_string()
        } else {
            format!("(path{} x).tag", i - 1)
        };
        let done = deadline.is_none_or(|d| i >= d);
        let drive = format!(
            "Drives (fun k => cell{i} (x (k+1))) (fun k => enter{i} (x (k+1)))
      (fun k => stop{i} (x (k+1))) (fun k => kill{i} (x (k+1))) {input} select {done}"
        );
        let join = if i == 0 {
            String::new()
        } else {
            format!("r{}.join ", i - 1)
        };
        let proj = ".2".repeat(i);
        let link = format!("(fun k => (linksAt r k){proj}.1)");
        if can {
            conditions.push(drive);
            bindings.push(format!("drive{i}"));
        } else {
            let incoming = if !done {
                "by simp".to_string()
            } else if i == 0 {
                "by simp [select,none]".to_string()
            } else {
                format!("fun _ => r{}.safe", i - 1)
            };
            writeln!(
                steps,
                "  have drive{i} : {drive} :=
    passDrive ({incoming}) h{i} {link}"
            )
            .unwrap();
        }
        clear.push(format!("h{i}"));
        writeln!(
            steps,
            "  have r{i} : Routes (path{i} x) select {done} :=
    {join}(routeStage drive{i} h{i} {link})"
        )
        .unwrap();
    }
    format!(
        r#"
namespace {ns}
open Equiv
def controller ({trace} : Nat → State) (policy : Nat → Bool) : Prop :=
  {select}
  {conditions} ∧ True

theorem routes {{x : Nat → State}} {{policy : Nat → Bool}} (r : Run x) (c : controller x policy) :
    Routes (ghost x) (fun i => policy (rank (arrivals x) i)) true := by
  let select := fun i => policy (rank (arrivals x) i)
  obtain ⟨{clear},_⟩ := clear (r.step 0) r.start
  obtain ⟨{bindings},_⟩ := c
{steps}  exact r{last}
end {ns}
"#,
        trace = if deadline.is_some() { "x" } else { "_x" },
        select = if deadline.is_some() {
            "let select := fun i => policy (rank (arrivals x) i)"
        } else {
            ""
        },
        conditions = conditions.join(" ∧\n  "),
        clear = clear.join(","),
        bindings = bindings.join(","),
        last = flush.len() - 1
    )
}
