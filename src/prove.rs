//! Specialize FIFO, pipeline and arbiter proofs against this compiler's fresh RTL.
mod arbiter;
mod defs;
pub mod equiv;
mod linklist;
mod pipeline;
mod powerup;
mod ram;
pub mod trace;

use super::{run_check_multi, Codegen, MultiSource};
use arch::ast::{
    Direction, Expr, ExprKind, FifoDecl, FifoKind, Item, LitKind, ParamKind, ResetLevel, TypeExpr,
};
use miette::{bail, IntoDiagnostic, Result, WrapErr};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(clap::Args)]
pub struct Args {
    /// ARCH sources containing the target and its dependencies, including any selected RAM.
    #[arg(required = true)]
    files: Vec<PathBuf>,
    /// Select a FIFO, linklist, pipeline, arbiter or (with --ram) ARCH module by name.
    #[arg(long)]
    top: Option<String>,
    /// Verify a latency-1 RAM with a wait pipeline or the BufMgr or BufMgrSm shared queue manager.
    #[arg(long)]
    ram: Option<String>,
    /// Check a supplied SystemVerilog RamTop wrapper instead of the generated one.
    #[arg(long, requires = "ram")]
    ram_top: Option<PathBuf>,
    /// Specialize FIFO DATA_WIDTH, e.g. 33 for the DMA read path including RLAST.
    #[arg(long)]
    width: Option<u32>,
    /// Lean definitions kept beside the design that say what the proof is about. For a pipeline: Word, source, data0.. per stage and datapath.
    #[arg(long, conflicts_with_all = ["ram", "ram_top", "width", "power_up"])]
    defs: Option<PathBuf>,
    /// YosysLean Lake project (requires lake and yosys on PATH).
    #[arg(long, default_value = "proofs/lean_yosys")]
    lean_project: PathBuf,
    /// Keep SV, Yosys script, SMT model and Lean proof in a new directory.
    #[arg(long)]
    out_dir: Option<PathBuf>,
    /// Search a module for an output that depends on power-up state (bounded, no Lean).
    #[arg(long, conflicts_with_all = ["ram", "ram_top", "width"])]
    power_up: bool,
    /// Reset edges held before the power-up comparison starts.
    #[arg(long, default_value_t = 1, requires = "power_up")]
    reset_cycles: u32,
    /// Compare output PORT only while SIGNAL is high (PORT=SIGNAL) or low (PORT=!SIGNAL).
    #[arg(long, value_name = "PORT=SIGNAL", requires = "power_up")]
    valid: Vec<String>,
    /// For tests of the failure report: check the SystemVerilog already in --out-dir
    /// instead of the compiler's. The result says nothing about the ARCH source.
    #[arg(long, hide = true, requires = "out_dir", conflicts_with = "power_up")]
    reuse_sv: bool,
    #[command(flatten)]
    trace: trace::TraceArgs,
}

fn literal(e: &Expr) -> Option<u32> {
    match e.kind {
        ExprKind::Literal(LitKind::Dec(n)) => n.try_into().ok(),
        _ => None,
    }
}

struct FifoShape {
    depth: u32,
    width: u32,
    low: bool,
    dual: bool,
}

impl FifoShape {
    fn check(f: &FifoDecl, width: Option<u32>) -> Result<Self> {
        let dual = arch::resolve::detect_async_fifo(&f.ports);
        let clocks: Vec<_> = f
            .ports
            .iter()
            .filter(|p| matches!(p.ty, TypeExpr::Clock(_)))
            .map(|p| p.name.name.as_str())
            .collect();
        if f.ports
            .iter()
            .any(|p| matches!(p.ty, TypeExpr::Clock(_)) && p.direction != Direction::In)
        {
            bail!("FIFO clocks must be inputs");
        }
        if dual {
            if clocks != ["wr_clk", "rd_clk"] {
                bail!("expected wr_clk then rd_clk in distinct domains");
            }
        } else if clocks != ["clk"] {
            bail!("expected clk or two clocks in distinct domains");
        }
        if !matches!(f.kind, FifoKind::Fifo)
            || f.latency != 0
            || f.params.iter().any(|p| p.name.name == "OVERFLOW")
        {
            bail!("arch prove supports latency-0 FIFO declarations without OVERFLOW");
        }
        let depth = f
            .params
            .iter()
            .find(|p| p.name.name == "DEPTH")
            .and_then(|p| p.default.as_ref())
            .and_then(literal)
            .filter(|d| d.is_power_of_two() && (2..=256).contains(d))
            .ok_or_else(|| miette::miette!("expected literal power-of-two DEPTH in 2..=256"))?;
        let Some((ty, default)) = f.params.iter().find_map(|p| match &p.kind {
            ParamKind::Type(TypeExpr::UInt(w)) => Some((&p.name.name, literal(w))),
            _ => None,
        }) else {
            bail!("expected UInt payload type parameter")
        };
        let Some(width) = width.or(default).filter(|w| (2..=1024).contains(w)) else {
            bail!("expected literal UInt width in 2..=1024 or --width");
        };
        let mut low = false;
        for (name, dir) in [
            ("rst", Direction::In),
            ("push_valid", Direction::In),
            ("push_ready", Direction::Out),
            ("push_data", Direction::In),
            ("pop_valid", Direction::Out),
            ("pop_ready", Direction::In),
            ("pop_data", Direction::Out),
        ] {
            let Some(port) = f
                .ports
                .iter()
                .find(|p| p.name.name == name && p.direction == dir)
            else {
                bail!("expected FIFO port {name} with direction {dir:?}")
            };
            match (name, &port.ty) {
                ("rst", TypeExpr::Reset(_, level)) => low = matches!(level, ResetLevel::Low),
                ("push_data" | "pop_data", TypeExpr::Named(id)) if &id.name == ty => (),
                ("push_valid" | "pop_valid" | "push_ready" | "pop_ready", TypeExpr::Bool) => (),
                _ => bail!("unsupported FIFO port type for {name}"),
            }
        }
        Ok(Self {
            depth,
            width,
            low,
            dual,
        })
    }

    // Only numbers and fixed strings enter the Lean source.
    fn proof(&self) -> String {
        let addr = self.depth.ilog2();
        let mut lookup = String::new();
        for i in 0..self.depth - 1 {
            lookup.push_str(&format!("bif addr == {i} then «n_mem[{i}]» s else\n  "));
        }
        lookup.push_str(&format!("«n_mem[{}]» s", self.depth - 1));
        let (model, progress) = if self.dual {
            (
                include_str!("../proofs/lean_yosys/Prove/Async.lean.in"),
                include_str!("../proofs/lean_yosys/Prove/AsyncProgress.lean.in"),
            )
        } else {
            (
                include_str!("../proofs/lean_yosys/Prove/Sync.lean.in"),
                include_str!("../proofs/lean_yosys/Prove/SyncProgress.lean.in"),
            )
        };
        let mut decode = String::from("g");
        for i in 1..=addr {
            decode.push_str(&format!(" ^^^ (g >>> {i})"));
        }
        include_str!("../proofs/lean_yosys/Prove/Fifo.lean.in")
            .replace("@MODEL@", model)
            .replace("@PROGRESS@", progress)
            .replace("@DECODE@", &decode)
            .replace("@ADDR@", &addr.to_string())
            .replace("@BITS@", &(addr + 1).to_string())
            .replace("@WIDTH@", &self.width.to_string())
            .replace("@DEPTH@", &self.depth.to_string())
            .replace("@RESET@", if self.low { "!n_rst s" } else { "n_rst s" })
            .replace("@LOOKUP@", &lookup)
    }
}

/// Lean's stack in KiB, 512 MB: a deep linklist queue overflows 128 MB.
pub(crate) const LEAN_STACK: &str = "-s524288";

// Lowering for one clock. Keeps registers without reset as free state.
const SINGLE_CLOCK: &str = "async2sync\nopt -keepdc\ndffunmap";

fn execute(dir: &Path, tool: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(tool)
        .args(args)
        .current_dir(dir)
        .status()
        .into_diagnostic()
        .wrap_err_with(|| format!("cannot run {tool} in {}", dir.display()))?;
    if !status.success() {
        bail!("{tool} failed ({status}), Lean proof incomplete");
    }
    Ok(())
}

pub fn run(args: Args) -> Result<()> {
    let ms = MultiSource::from_files(&args.files)?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    if args.power_up {
        let mut codegen = Codegen::new(&symbols, &ast, overloads).with_suppress_auto_sva(true);
        return powerup::run(
            &ast,
            &mut codegen,
            powerup::Request {
                top: args.top.as_deref(),
                cycles: args.reset_cycles,
                valid: &args.valid,
                plan: &args.trace.plan(&args.out_dir),
                out_dir: args.out_dir,
            },
        );
    }
    let pool_module = |name: &str| {
        args.ram.is_some()
            && args.top.as_deref().is_none_or(|top| top == name)
            && ast
                .items
                .iter()
                .any(|i| matches!(i, Item::Module(m) if m.name.name == name))
    };
    let banked = pool_module("BufMgr");
    let pool = banked || pool_module("BufMgrSm");
    let (manager, payload) = if banked {
        ("BufMgr", "DataMem")
    } else {
        ("BufMgrSm", "DataMemSm")
    };
    if pool
        && (args.ram.as_deref() != Some(payload) || args.ram_top.is_some() || args.width.is_some())
    {
        bail!("{manager} requires --ram {payload} without --ram-top or --width")
    }
    let design = match args.ram.as_deref() {
        _ if pool => None,
        Some(ram) if args.ram_top.is_none() || args.top.is_some() => {
            pipeline::top::select(&ast.items, args.top.as_deref(), ram)?
        }
        _ => None,
    };
    if design.is_some() && args.ram_top.is_some() {
        bail!("cannot combine an ARCH module --top with --ram-top")
    }
    let target = design.as_ref().map(|d| d.pipeline).or(args.top.as_deref());
    let targets: Vec<_> = ast
        .items
        .iter()
        .filter_map(|item| {
            let name = match item {
                Item::Module(m)
                    if pool && matches!(m.name.name.as_str(), "BufMgrSm" | "BufMgr") =>
                {
                    &m.name.name
                }
                Item::Fifo(f) => &f.name.name,
                Item::Linklist(l) => &l.name.name,
                Item::Arbiter(a) => &a.name.name,
                Item::Pipeline(p) => &p.name.name,
                _ => return None,
            };
            target.is_none_or(|top| top == name).then_some((item, name))
        })
        .collect();
    let (item, name) = match targets.as_slice() {
        [] => bail!("no matching FIFO, linklist, pipeline or arbiter declaration in input"),
        [one] => *one,
        _ => {
            let names = targets
                .iter()
                .map(|(_, name)| name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            bail!(
                "multiple FIFOs, linklists, pipelines or arbiters, select one with --top ({names})"
            )
        }
    };
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        bail!("unsupported construct identifier");
    }
    let memory = if let Some(selected) = args.ram.as_ref().filter(|_| !pool) {
        let Item::Pipeline(p) = item else {
            bail!("--ram requires a request/wait/writeback pipeline")
        };
        let Some((declaration, r)) = ast.items.iter().find_map(|i| match i {
            Item::Ram(r) if r.name.name == *selected => Some((i, r)),
            _ => None,
        }) else {
            bail!("no matching RAM {selected} in input")
        };
        Some((declaration, ram::prepare(r, p)?))
    } else {
        None
    };
    if args.defs.is_some() && !matches!(item, Item::Pipeline(_)) {
        bail!("--defs is supported for pipelines only")
    }
    let mut codegen = Codegen::new(&symbols, &ast, overloads).with_suppress_auto_sva(true);
    let (stem, proof_name, sv, lean, dual, summary) = match item {
        Item::Module(m) if pool => {
            let proof = ram::buffer_manager(m, &ast.items, ram::Profile::Standard)?;
            let summary = "via Lean: shared slot ownership, per-queue conservation, FIFO order, \
                payload integrity and exactly-once delivery under fair dequeue requests";
            (
                "buf",
                if banked {
                    "BufMgr.lean"
                } else {
                    "BufMgrSm.lean"
                },
                codegen.generate_items(&ast.items),
                proof,
                false,
                if banked {
                    format!("{summary}, sustained paired transfers on one nonempty queue even at full capacity")
                } else {
                    summary.to_owned()
                },
            )
        }
        Item::Fifo(f) => {
            let shape = FifoShape::check(f, args.width)?;
            let fairness = if shape.dual {
                "recurring read edges and fair pop_ready on read edges"
            } else {
                "fair pop_ready"
            };
            let summary = format!(
                "(depth {}, width {}) via Lean: reset, capacity, handshakes, stall stability, \
                 conservation, ordered payloads and eventual delivery under {fairness}",
                shape.depth, shape.width
            );
            (
                "fifo",
                "Fifo.lean",
                codegen.generate_items(std::slice::from_ref(item)),
                shape.proof(),
                shape.dual,
                summary,
            )
        }
        Item::Linklist(l) => {
            if args.width.is_some() {
                bail!("--width applies only to FIFOs")
            }
            let shape = linklist::Shape::check(l)?;
            let summary = if shape.pool {
                format!(
                    "(depth {}, width {}) via Lean, for requests that meet Linklist.Env \
                     (free only of a held handle): reset, one op at a time, slot ownership, \
                     status flags that count list nodes \
                     apart from held handles, alloc of an unheld slot, two-cycle responses, \
                     conservation and ordered payloads from accepted inserts to delete responses",
                    shape.depth, shape.width
                )
            } else if shape.stack {
                format!(
                    "(depth {}, width {}) via Lean: reset, slot ownership, capacity, status \
                     flags, two-cycle responses, and last in, first out: each delete response \
                     is the top of the stack that the accepted requests describe",
                    shape.depth, shape.width
                )
            } else if shape.heads > 1 {
                format!(
                    "(depth {}, width {}, {} heads) via Lean: reset, slot ownership, capacity, \
                     pool status flags, two-cycle responses, and for each head conservation and \
                     ordered payloads from its accepted inserts to its delete responses",
                    shape.depth, shape.width, shape.heads
                )
            } else {
                format!(
                    "(depth {}, width {}) via Lean: reset, slot ownership, capacity, status \
                     flags, two-cycle responses, conservation and ordered payloads from \
                     accepted inserts to delete responses",
                    shape.depth, shape.width
                )
            };
            (
                "linklist",
                "Linklist.lean",
                shape.specialize(&codegen.generate_items(std::slice::from_ref(item)))?,
                shape.proof(),
                false,
                summary,
            )
        }
        Item::Pipeline(p) => {
            if args.width.is_some() {
                bail!("--width applies only to FIFOs")
            }
            let (lean, contract) =
                pipeline::prepare(p, memory.as_ref().map(|(_, m)| m), args.defs.as_deref())?;
            let items: Vec<_> = ast
                .items
                .iter()
                // Emit the selected parent separately in top.sv.
                .filter(|i| match i {
                    Item::Function(_) | Item::Package(_) => true,
                    Item::Module(m) => design.as_ref().is_none_or(|d| d.name != m.name.name),
                    _ => false,
                })
                .chain(std::iter::once(item))
                .cloned()
                .collect();
            let summary = format!("via Lean: {contract}, exactly-once resolution by ghost ID");
            (
                "pipeline",
                "Pipeline.lean",
                codegen.generate_items(&items),
                lean,
                false,
                summary,
            )
        }
        Item::Arbiter(a) => {
            if args.width.is_some() {
                bail!("--width applies only to FIFOs")
            }
            let proof = arbiter::prepare(a)?;
            // Keep the source functions used by custom policies alongside the arbiter.
            let mut items: Vec<_> = ast
                .items
                .iter()
                .filter(|i| a.hook.is_some() && matches!(i, Item::Function(_) | Item::Package(_)))
                .cloned()
                .collect();
            items.push(item.clone());
            (
                "arbiter",
                "Arbiter.lean",
                codegen.generate_items(&items),
                proof.lean,
                false,
                format!("via Lean: {}", proof.summary),
            )
        }
        _ => unreachable!(),
    };
    let project = &args.lean_project;
    let plan = args.trace.plan(&args.out_dir);
    let kept = args.reuse_sv;
    let (_temp, dir) = output_in(project, args.out_dir, kept)?;
    if kept {
        println!(
            "NOTE: checking the SystemVerilog found in {}, not the ARCH source",
            dir.display()
        );
    }
    let specialize = args.width.map_or_else(String::new, |w| {
        format!("chparam -set DATA_WIDTH {w} {name}\n")
    });
    // Preserve both clock levels and the sampled inputs at each edge.
    let lower = if dual {
        "clk2fflogic\nopt_clean"
    } else {
        SINGLE_CLOCK
    };
    // Keep proof signals observable even if faulty RTL bypasses a stage.
    let keep = if dual {
        "setattr -set keep 1 w:*_gray_s1\n"
    } else if pool && !banked {
        "hierarchy -check -top BufMgrSm\nsetattr -set keep 1 w:*\n"
    } else if stem == "pipeline" {
        "setattr -set keep 1 w:*\n"
    } else {
        ""
    };

    let proof = dir.join(proof_name);
    let mut lean = lean;
    if banked {
        export_banked_in(&dir, stem, &sv, kept)?;
    } else {
        export_model_in(
            &dir,
            stem,
            &sv,
            &format!(
                "{specialize}{keep}prep -flatten -top {name}\ncheck -assert\nmemory_map\n{lower}"
            ),
            kept,
        )?;
    }
    if let Some((declaration, ram)) = memory {
        source(
            &dir.join("ram.sv"),
            &codegen.generate_items(std::slice::from_ref(declaration)),
            kept,
        )?;
        fs::write(
            dir.join("ram.ys"),
            format!(
                "read_verilog -sv ram.sv
prep -flatten -top {}
check -assert
memory_map
opt -keepdc
dffunmap
write_smt2 -wires ram.smt2
",
                ram.name
            ),
        )
        .into_diagnostic()?;
        execute(&dir, "yosys", &["-qs", "ram.ys"])?;
        let Item::Pipeline(p) = item else {
            unreachable!()
        };
        lean.push_str(&pipeline::top::verify(
            p,
            &ram,
            &dir,
            args.ram_top.as_deref(),
            design.as_ref().map(|d| {
                let items: Vec<_> = ast
                    .items
                    .iter()
                    .filter(|i| matches!(i, Item::Function(_) | Item::Package(_)))
                    .chain(std::iter::once(d.item))
                    .cloned()
                    .collect();
                (d, codegen.generate_items(&items))
            }),
            kept,
        )?);
    }
    fs::write(&proof, lean).into_diagnostic()?;
    let report = check_lean(
        project,
        &proof,
        stem == "fifo" || stem == "linklist" || pool,
        stem == "pipeline",
        &plan,
    )
    .wrap_err_with(|| match &args.defs {
        Some(defs) => format!(
            "the design or the definitions in {} may be at fault",
            defs.display()
        ),
        None => "the proof did not go through".to_owned(),
    })?;
    if args.defs.is_some() {
        defs::check_axioms(&report, "Pipe.exactly_once")?;
    }
    let scope = if let Some(d) = design {
        format!(
            ", verified ARCH module {} wiring and external read results",
            d.name
        )
    } else if args.ram.is_some() && !pool {
        ", verified RamTop wiring and external read results".to_owned()
    } else {
        String::new()
    };
    if kept {
        println!("CHECKED {name} {summary}{scope}, on SystemVerilog kept in the output directory");
    } else {
        println!("PROVED {name} {summary}{scope}");
    }
    Ok(())
}

fn output(
    project: &Path,
    out_dir: Option<PathBuf>,
) -> Result<(Option<tempfile::TempDir>, PathBuf)> {
    output_in(project, out_dir, false)
}

// With `kept`, the directory exists and holds the SystemVerilog to check.
fn output_in(
    project: &Path,
    out_dir: Option<PathBuf>,
    kept: bool,
) -> Result<(Option<tempfile::TempDir>, PathBuf)> {
    if !project.join("YosysLean.lean").is_file() {
        bail!("YosysLean project not found, pass --lean-project <arch-com>/proofs/lean_yosys");
    }
    let mut temp = None;
    let dir = if let Some(path) = out_dir {
        if !kept {
            fs::create_dir(&path)
                .into_diagnostic()
                .wrap_err("expected a new output directory")?;
        }
        path
    } else {
        temp.insert(tempfile::tempdir().into_diagnostic()?)
            .path()
            .to_owned()
    };
    let dir = dir.canonicalize().into_diagnostic()?;
    Ok((temp, dir))
}

fn check_lean(
    project: &Path,
    proof: &Path,
    fifo: bool,
    pipeline: bool,
    plan: &trace::Plan,
) -> Result<String> {
    let mut build = vec!["build", "YosysLean"];
    if fifo {
        build.push("YosysLean.Fifo");
    } else if pipeline {
        build.push("YosysLean.Ghost");
    }
    execute(project, "lake", &build)?;
    let (status, stdout, stderr) = lean_output(project, proof)?;
    print!("{stdout}");
    eprint!("{stderr}");
    if !status.success() {
        trace::report(project, proof, &stdout, plan);
        bail!("lake failed ({status}), Lean proof incomplete");
    }
    Ok(stdout)
}

// Run Lean on one file and return its verdict and report. The caller decides
// what a failure means, so a tolerated failure prints nothing.
fn lean_output(project: &Path, proof: &Path) -> Result<(std::process::ExitStatus, String, String)> {
    let file = proof
        .to_str()
        .ok_or_else(|| miette::miette!("expected UTF-8 proof path"))?;
    let out = Command::new("lake")
        .args(["env", "lean", LEAN_STACK, file])
        .current_dir(project)
        .output()
        .into_diagnostic()
        .wrap_err_with(|| format!("cannot run lake in {}", project.display()))?;
    Ok((
        out.status,
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

// Write generated SystemVerilog, or leave the file a test has altered.
fn source(path: &Path, sv: &str, kept: bool) -> Result<()> {
    if kept {
        if !path.is_file() {
            bail!("--reuse-sv found no {}", path.display());
        }
        return Ok(());
    }
    fs::write(path, sv).into_diagnostic()
}

fn export_model(dir: &Path, stem: &str, sv: &str, commands: &str) -> Result<()> {
    export_model_in(dir, stem, sv, commands, false)
}

fn export_model_in(dir: &Path, stem: &str, sv: &str, commands: &str, kept: bool) -> Result<()> {
    let script = format!(
        "read_verilog -sv {stem}.sv
{commands}
write_smt2 -wires {stem}.smt2
"
    );
    source(&dir.join(format!("{stem}.sv")), sv, kept)?;
    let ys = format!("{stem}.ys");
    fs::write(dir.join(&ys), script).into_diagnostic()?;
    execute(dir, "yosys", &["-qs", &ys])?;
    Ok(())
}

// Keep the seven large memories as SMT arrays, including the three metadata files.
// Use the same clock lowering and observable wires for both proof commands.
fn export_banked(dir: &Path, stem: &str, sv: &str) -> Result<()> {
    export_banked_in(dir, stem, sv, false)
}

fn export_banked_in(dir: &Path, stem: &str, sv: &str, kept: bool) -> Result<()> {
    export_model_in(
        dir,
        stem,
        sv,
        "hierarchy -check -top BufMgr
setattr -set keep 1 w:*
prep -flatten -top BufMgr
check -assert
async2sync
opt -keepdc
dffunmap",
        kept,
    )
}
