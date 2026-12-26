//! Compare combinational functions, fixed-rate pipelines, transaction histories or queue streams.
mod comb;
mod extract;
mod fixed;
mod gating;
mod policy;
mod powerup;
mod stream;
mod transaction;
mod upstream;
use super::{
    check_lean, export_banked, literal, output, ram, run_check_multi, Codegen, MultiSource,
};
use arch::ast::{Direction, Item, ModuleDecl, TypeExpr};
use miette::{bail, IntoDiagnostic, Result, WrapErr};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub struct Args {
    /// Gold module, pipeline with optional controller, fifo or linklist queue, or read-first BufMgr directory.
    #[arg(long, required_unless_present = "gating")]
    gold: Option<PathBuf>,
    /// Gate module, pipeline with optional controller, linklist queue or fifo, or pending-write BufMgr directory.
    #[arg(long)]
    gate: PathBuf,
    /// Common top name. By default each file supplies one top, directories select BufMgr.
    #[arg(long)]
    top: Option<String>,
    /// Emit the gate file with arch build --staged-ops and require a staged operator.
    #[arg(long)]
    gate_staged_ops: bool,
    /// Require combinational equivalence (automatic for clockless modules).
    #[arg(long, conflicts_with_all = ["gate_staged_ops","transactions","policy","gold_top","gate_top"])]
    comb: bool,
    /// Prove combinational partitions and replay their SAT certificates.
    #[arg(long, conflicts_with_all = ["gate_staged_ops","transactions","policy","gold_top","gate_top"])]
    partition: bool,
    /// Maximum bits per output partition (default 4).
    #[arg(long, requires = "partition", value_parser = clap::value_parser!(u32).range(1..))]
    partition_bits: Option<u32>,
    /// Prove a matched internal boundary (GOLD=GATE or NAME), in dependency order.
    #[arg(long, requires = "partition", value_name = "GOLD=GATE")]
    cut: Vec<String>,
    /// Discover internal boundaries, keep those Lean proves and fall back when one does not help.
    #[arg(long, requires = "partition")]
    auto_cuts: bool,
    /// Compare a clock-gated design, a file or a directory, with --gold or else with itself after every clkgate is replaced by a wire.
    #[arg(long, conflicts_with_all = ["gate_staged_ops","comb","partition","transactions","policy","gold_top","gate_top"])]
    gating: bool,
    /// One Lean proposition over `s : Gate.State` that the gated design preserves.
    #[arg(long, requires = "gating")]
    invariant: Option<PathBuf>,
    /// Compare UInt transports under a shared flush policy using each pipeline’s flush directives.
    #[arg(long, conflicts_with = "gate_staged_ops")]
    transactions: bool,
    /// ARCH controller module instantiating the gold pipeline.
    #[arg(long, requires = "gate_top", conflicts_with = "gate_staged_ops")]
    gold_top: Option<PathBuf>,
    /// ARCH controller module instantiating the gate pipeline.
    #[arg(long, requires = "gold_top")]
    gate_top: Option<PathBuf>,
    /// Override extraction from the gold top with an ARCH reference controller. Each reference step consumes one accepted word.
    #[arg(long, conflicts_with = "gate_staged_ops")]
    policy: Option<PathBuf>,
    /// Only check that each controller top behaves the same from every power-up state.
    #[arg(long, conflicts_with_all = ["gate_staged_ops", "policy", "transactions"])]
    power_up: bool,
    /// Reset edges held before the power-up comparison starts.
    #[arg(long, default_value_t = 1, requires = "power_up", value_parser = clap::value_parser!(u32).range(1..=8))]
    reset_cycles: u32,
    /// Compare output OUT of each controller top only while its Bool output VALID is high, written OUT=VALID. Other outputs are compared on every cycle.
    #[arg(long, value_name = "OUT=VALID", requires = "power_up", value_parser = paired)]
    power_up_when: Vec<(String, String)>,
    /// Equivalence proof backend.
    #[arg(long, default_value="lean", value_parser=["lean"])]
    backend: String,
    /// YosysLean Lake project.
    #[arg(long, default_value = "proofs/lean_yosys")]
    lean_project: PathBuf,
    /// Keep both generated models and the combined proof in a new directory.
    #[arg(long)]
    out_dir: Option<PathBuf>,
    #[command(flatten)]
    trace: crate::prove::trace::TraceArgs,
}

// Reject additional ports rather than silently leaving an observable unchecked.
fn interface(m: &ModuleDecl) -> Result<()> {
    use Direction::{In, Out};
    let ports = [
        ("clk", In, 0),
        ("rst", In, 0),
        ("enqueue_valid", In, 1),
        ("enqueue_queue_number", In, 8),
        ("enqueue_data", In, 128),
        ("dequeue_valid", In, 1),
        ("dequeue_queue_number", In, 8),
        ("enqueue_ready", Out, 1),
        ("dequeue_ready", Out, 1),
        ("dequeue_resp_valid", Out, 1),
        ("dequeue_data", Out, 128),
        ("free_count_out", Out, 15),
        ("init_done", Out, 1),
    ];
    if m.ports.len() != ports.len()
        || !ports.iter().all(|&(name, dir, width)| {
            m.ports.iter().any(|p| {
                p.name.name == name
                    && p.direction == dir
                    && match &p.ty {
                        TypeExpr::Bool => width == 1,
                        TypeExpr::UInt(w) => width > 1 && literal(w) == Some(width),
                        TypeExpr::Clock(_) => name == "clk",
                        TypeExpr::Reset(..) => name == "rst",
                        _ => false,
                    }
            })
        })
    {
        bail!("expected the exact BufMgr port interface")
    }
    Ok(())
}

fn compile(dir: &Path, profile: ram::Profile) -> Result<(String, String)> {
    let mut files = fs::read_dir(dir)
        .into_diagnostic()?
        .map(|e| e.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()
        .into_diagnostic()?;
    files.retain(|f| f.extension().is_some_and(|ext| ext == "arch"));
    files.sort();
    let ms = MultiSource::from_files(&files)?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    let Some(m) = ast.items.iter().find_map(|item| match item {
        Item::Module(m) if m.name.name == "BufMgr" => Some(m),
        _ => None,
    }) else {
        bail!("missing BufMgr in {}", dir.display())
    };
    interface(m)?;
    let proof = ram::buffer_manager(m, &ast.items, profile)?;
    let sv = Codegen::new(&symbols, &ast, overloads)
        .with_suppress_auto_sva(true)
        .generate_items(&ast.items);
    Ok((sv, proof))
}

impl Args {
    fn gold(&self) -> &PathBuf {
        self.gold.as_ref().expect("clap requires --gold")
    }
}

pub fn run(args: Args) -> Result<()> {
    if args.gating {
        return gating::run(args);
    }
    if args.comb || args.partition {
        return comb::run(args);
    }
    if args.gold_top.is_some() || args.policy.is_some() {
        let combined = args.gold_top.is_none();
        return transaction::run(args, combined);
    }
    if args.gold().is_file() && args.gate.is_file() {
        let ms = MultiSource::from_files(std::slice::from_ref(args.gold()))?;
        let source = crate::parse_source_ast(&ms)?;
        if !args.transactions
            && !args.gate_staged_ops
            && !args.power_up
            && comb::candidate(&source.items)
        {
            return comb::run(args);
        }
        if stream::candidate(&source.items) {
            return stream::run(args);
        }
        let combined = matches!(
            source.items.as_slice(),
            [Item::Pipeline(_), Item::Module(_)]
        );
        if args.transactions || combined || args.power_up {
            return transaction::run(args, combined);
        }
        return fixed::run(args);
    }
    if args.power_up {
        bail!("--power-up needs pipeline files with their controller tops")
    }
    if args.transactions {
        bail!("--transactions requires ARCH pipeline files")
    }
    if args.gate_staged_ops {
        bail!("--gate-staged-ops requires ARCH pipeline files")
    }
    if !args.gold().is_dir()
        || !args.gate.is_dir()
        || args.top.as_deref().is_some_and(|name| name != "BufMgr")
    {
        bail!("expected two ARCH pipeline files or two BufMgr source directories")
    }
    let gold = compile(args.gold(), ram::Profile::Gold).wrap_err("invalid gold design")?;
    let gate = compile(&args.gate, ram::Profile::Gate).wrap_err("invalid gate design")?;
    let plan = args.trace.plan(&args.out_dir);
    let (_temp, dir) = output(&args.lean_project, args.out_dir)?;
    let mut lean = String::new();
    for (name, stem, (sv, body)) in [("Gold", "gold", gold), ("Gate", "gate", gate)] {
        export_banked(&dir, stem, &sv)?;
        // One Lean file, independent namespaces and tactic syntax for each import.
        let (header, pool) = body
            .split_once("namespace Pool")
            .ok_or_else(|| miette::miette!("missing pool template"))?;
        if lean.is_empty() {
            lean.push_str(header);
        }
        lean.push_str(&format!("namespace {name}"));
        lean.push_str(
            &pool
                .replace("Pool", name)
                .replace("buf.smt2", &format!("{stem}.smt2"))
                .replace("unfold_pool", &format!("unfold_{stem}"))
                .replace("rtl h", &format!("rtl_{stem} h"))
                .replace("macro \"rtl\"", &format!("macro \"rtl_{stem}\"")),
        );
        lean.push('\n');
    }
    lean.push_str(include_str!(
        "../../proofs/lean_yosys/Prove/BufMgrEquiv.lean.in"
    ));
    let path = dir.join("Equiv.lean");
    fs::write(&path, lean).into_diagnostic()?;
    check_lean(&args.lean_project, &path, true, false, &plan)?;
    println!("PROVED sequential equivalence of BufMgr via Lean after reset: init_done, free_count_out, both ready signals, response valid and valid payloads on every cycle (no fairness assumption)");
    Ok(())
}

fn paired(text: &str) -> std::result::Result<(String, String), String> {
    match text.split_once('=') {
        Some((pin, valid)) if !pin.is_empty() && !valid.is_empty() => {
            Ok((pin.to_owned(), valid.to_owned()))
        }
        _ => Err("expected OUT=VALID".to_owned()),
    }
}
