//! Specialize the FIFO refinement proof against this compiler's fresh RTL.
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
    /// ARCH source containing a FIFO declaration.
    file: PathBuf,
    /// Select a FIFO by name when the file has multiple declarations.
    #[arg(long)]
    top: Option<String>,
    /// Specialize DATA_WIDTH, e.g. 33 for the DMA read path including RLAST.
    #[arg(long)]
    width: Option<u32>,
    /// YosysLean Lake project (requires lake and yosys on PATH).
    #[arg(long, default_value = "proofs/lean_yosys")]
    lean_project: PathBuf,
    /// Keep SV, Yosys script, SMT model and Lean proof in a new directory.
    #[arg(long)]
    out_dir: Option<PathBuf>,
}

fn literal(e: &Expr) -> Option<u32> {
    match e.kind {
        ExprKind::Literal(LitKind::Dec(n)) => n.try_into().ok(),
        _ => None,
    }
}

struct Shape {
    depth: u32,
    width: u32,
    low: bool,
    dual: bool,
}

impl Shape {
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

fn execute(dir: &Path, tool: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(tool)
        .args(args)
        .current_dir(dir)
        .status()
        .into_diagnostic()
        .wrap_err_with(|| format!("cannot run {tool} in {}", dir.display()))?;
    if !status.success() {
        bail!("{tool} failed ({status}), FIFO proof incomplete");
    }
    Ok(())
}

pub fn run(args: Args) -> Result<()> {
    let ms = MultiSource::from_files(&[args.file])?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    let mut targets = ast.items.iter().filter_map(|item| match item {
        Item::Fifo(f) if args.top.as_ref().is_none_or(|top| top == &f.name.name) => Some((item, f)),
        _ => None,
    });
    let Some((item, f)) = targets.next() else {
        bail!("no matching FIFO declaration in input")
    };
    if targets.next().is_some() {
        bail!("multiple FIFOs, select one with --top")
    }
    let shape = Shape::check(f, args.width)?;
    let name = &f.name.name;
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        bail!("unsupported FIFO identifier");
    }
    let sv = Codegen::new(&symbols, &ast, overloads)
        .with_suppress_auto_sva(true)
        .generate_items(std::slice::from_ref(item));
    let project = &args.lean_project;
    if !project.join("YosysLean.lean").is_file() {
        bail!("YosysLean project not found, pass --lean-project <arch-com>/proofs/lean_yosys");
    }
    let temp;
    let dir = if let Some(path) = args.out_dir {
        fs::create_dir(&path)
            .into_diagnostic()
            .wrap_err("expected a new output directory")?;
        path
    } else {
        temp = tempfile::tempdir().into_diagnostic()?;
        temp.path().to_owned()
    };
    let dir = dir.canonicalize().into_diagnostic()?;
    let specialize = args.width.map_or_else(String::new, |w| {
        format!("chparam -set DATA_WIDTH {w} {name}\n")
    });
    // Preserve both clock levels and the sampled inputs at each edge.
    let lower = if shape.dual {
        "clk2fflogic\nopt_clean"
    } else {
        "async2sync\nopt\ndffunmap"
    };
    // Keep the first stages observable even if faulty RTL bypasses them.
    let keep = if shape.dual {
        "setattr -set keep 1 w:*_gray_s1\n"
    } else {
        ""
    };
    let script = format!(
        "read_verilog -sv fifo.sv
{specialize}{keep}prep -flatten -top {name}
check -assert
memory_map
{lower}
write_smt2 -wires fifo.smt2
"
    );
    let proof = dir.join("Fifo.lean");
    fs::write(dir.join("fifo.sv"), sv).into_diagnostic()?;
    fs::write(dir.join("fifo.ys"), script).into_diagnostic()?;
    fs::write(&proof, shape.proof()).into_diagnostic()?;
    execute(&dir, "yosys", &["-qs", "fifo.ys"])?;
    execute(project, "lake", &["build", "YosysLean", "YosysLean.Fifo"])?;
    execute(
        project,
        "lake",
        &[
            "env",
            "lean",
            "-s131072",
            proof
                .to_str()
                .ok_or_else(|| miette::miette!("expected UTF-8 proof path"))?,
        ],
    )?;
    let fairness = if shape.dual {
        "recurring read edges and fair pop_ready on read edges"
    } else {
        "fair pop_ready"
    };
    println!("PROVED {name} (depth {}, width {}) via Lean: reset, capacity, handshakes, stall stability, conservation, ordered payloads and eventual delivery under {fairness}",shape.depth,shape.width);
    Ok(())
}
