//! Fixed-rate word pipelines. Read latency from source before pipe_reg lowering,
//! then prove the alignment against the two independently generated SMT models.
use super::Args;
use crate::prove::{check_lean, export_model, output};
use crate::{
    lower_pipelined_calls_for_build, parse_source_ast, run_check_multi, Codegen, MultiSource,
};
use arch::ast::{
    ClockEdge, Direction, Item, ModuleBodyItem, ResetKind, ResetLevel, Stmt, TypeExpr,
};
use miette::{bail, IntoDiagnostic, Result, WrapErr};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

struct Design {
    name: String,
    inputs: BTreeSet<String>,
    outputs: BTreeMap<String, usize>,
    sv: String,
}

fn check_body(body: &[ModuleBodyItem]) -> Result<()> {
    for item in body {
        match item {
            ModuleBodyItem::RegBlock(b)
                if b.clock.name == "clk"
                    && b.clock_edge == ClockEdge::Rising
                    && !b
                        .stmts
                        .iter()
                        .any(|s| matches!(s, Stmt::WaitUntil(..) | Stmt::DoUntil { .. })) => {}
            ModuleBodyItem::RegDecl(_)
            | ModuleBodyItem::CombBlock(_)
            | ModuleBodyItem::LetBinding(_)
            | ModuleBodyItem::WireDecl(_)
            | ModuleBodyItem::Assert(_) => {}
            _ => bail!(
                "expected a fixed-rate pipeline with rising-edge clk and no waits or submodules"
            ),
        }
    }
    Ok(())
}

fn compile(file: &PathBuf, top: Option<&str>, staged: bool) -> Result<Design> {
    let ms = MultiSource::from_files(std::slice::from_ref(file))?;
    let source = parse_source_ast(&ms)?;
    let [item] = source.items.as_slice() else {
        bail!("expected one ARCH pipeline or pipe_reg module per file")
    };
    let (name, ports, depth) = match item {
        Item::Module(m) if m.params.is_empty() => {
            check_body(&m.body)?;
            (&m.name.name, &m.ports, None)
        }
        Item::Pipeline(p) if p.params.is_empty() && !p.stages.is_empty() => {
            if !p.stall_conds.is_empty()
                || !p.flush_directives.is_empty()
                || !p.forward_directives.is_empty()
                || p.stages.iter().any(|s| s.stall_cond.is_some())
            {
                bail!("fixed-rate comparison excludes stalls, flushes and forwarding")
            }
            for stage in &p.stages {
                check_body(&stage.body)?;
            }
            (&p.name.name, &p.ports, Some(p.stages.len()))
        }
        _ => bail!("expected an unparameterized pipeline or pipe_reg module"),
    };
    if top.is_some_and(|t| t != name) {
        bail!("requested top does not match {name}")
    }
    let valid =
        |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
    if !valid(name) {
        bail!("unsupported top name")
    }
    let mut inputs = BTreeSet::new();
    let mut outputs = BTreeMap::new();
    let (mut clk, mut rst) = (false, false);
    for port in ports {
        let id = &port.name.name;
        if !valid(id) {
            bail!("unsupported port name")
        }
        match (&port.ty, port.direction, id.as_str()) {
            (TypeExpr::Clock(_), Direction::In, "clk") => clk = true,
            (TypeExpr::Reset(ResetKind::Sync, ResetLevel::High), Direction::In, "rst") => {
                rst = true
            }
            (TypeExpr::FP32, Direction::In, _) => {
                inputs.insert(id.clone());
            }
            (TypeExpr::FP32, Direction::Out, _) => {
                let n = match (depth, &port.reg_info) {
                    (Some(n), None) => n,
                    (None, Some(reg)) => reg.latency as usize,
                    _ => bail!("expected a pipeline output or registered module output {id}"),
                };
                outputs.insert(id.clone(), n);
            }
            _ => bail!("expected clk, active-high synchronous rst and FP32 data ports"),
        }
    }
    if !clk || !rst || inputs.is_empty() || outputs.is_empty() {
        bail!("expected clk, rst, FP32 inputs and outputs")
    }
    let (mut ast, symbols, overloads) = run_check_multi(&ms)?;
    let sites = lower_pipelined_calls_for_build(&mut ast, &ms, staged, arch::FpCompat::default())?;
    if staged && sites.is_empty() {
        bail!("--gate-staged-ops found no staged operator in {name}")
    }
    let mut codegen = Codegen::new(&symbols, &ast, overloads).with_suppress_auto_sva(true);
    codegen.set_staged_sites(sites);
    let sv = codegen.generate_items(&ast.items);
    Ok(Design {
        name: name.clone(),
        inputs,
        outputs,
        sv,
    })
}

fn proof(gold: &Design, gate: &Design) -> String {
    let mut inputs = Vec::new();
    let mut unfold = Vec::new();
    for id in &gold.inputs {
        inputs.push(format!(
            "    (same_{id} : ∀ i, Gold.n_{id} (x i) = Gate.n_{id} (y i))"
        ));
        unfold.push(format!("  unfold Gold.n_{id} Gate.n_{id} at same_{id}"));
    }
    let mut outputs = Vec::new();
    let mut steps = Vec::new();
    for (id, &g) in &gold.outputs {
        let t = gate.outputs[id];
        outputs.push(format!("Gold.n_{id} (x (k+{g})) = Gate.n_{id} (y (k+{t}))"));
        // Match the syntactic time indices in s_t, whose successor is i+1.
        let time = |n| format!("k{}", "+1".repeat(n));
        let depth = g.max(t);
        let goal = format!(
            "Gold.n_{id} (x ({})) = Gate.n_{id} (y ({}))",
            time(g),
            time(t)
        );
        if steps.len() + 1 < gold.outputs.len() {
            steps.push(format!(
                "  constructor\n  · change {goal}\n    align_pipeline k for {depth}"
            ));
        } else {
            steps.push(format!("  change {goal}\n  align_pipeline k for {depth}"));
        }
    }
    include_str!("../../../proofs/lean_yosys/Prove/Latency.lean.in")
        .replace("@inputs@", &inputs.join("\n"))
        .replace("@unfold@", &unfold.join("\n"))
        .replace("@outputs@", &outputs.join(" ∧\n    "))
        .replace("@proof@", &steps.join("\n"))
}

pub(super) fn run(args: Args) -> Result<()> {
    let gold =
        compile(args.gold(), args.top.as_deref(), false).wrap_err("invalid gold pipeline")?;
    let gate = compile(&args.gate, args.top.as_deref(), args.gate_staged_ops)
        .wrap_err("invalid gate pipeline")?;
    if gold.inputs != gate.inputs || !gold.outputs.keys().eq(gate.outputs.keys()) {
        bail!("FP32 input and output names must match on both sides")
    }
    let plan = args.trace.plan(&args.out_dir);
    let (_tmp, dir) = output(&args.lean_project, args.out_dir)?;
    // Keep the original arithmetic widths across register boundaries.
    // Hide internal aliases so Yosys exports each input as one word even
    // when the staged operator names individual exponent/sign fields.
    for (stem, design) in [("gold", &gold), ("gate", &gate)] {
        export_model(
            &dir,
            stem,
            &design.sv,
            &format!("hierarchy -check -top {}\nproc -noopt\nflatten\nopt_clean\nrename -hide\ncheck -assert", design.name),
        )?;
    }
    let file = dir.join("Equiv.lean");
    fs::write(&file, proof(&gold, &gate)).into_diagnostic()?;
    check_lean(&args.lean_project, &file, false, false, &plan)?;
    println!(
        "PROVED latency-aligned equivalence via Lean for {} and {} (continuous inputs, reset inactive)",
        gold.name, gate.name
    );
    for (id, g) in &gold.outputs {
        println!("  {id}: gold k+{g} = gate k+{}", gate.outputs[id]);
    }
    Ok(())
}
