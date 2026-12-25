//! Compare the complete observable interface of two stateless RTL models.
mod auto;
mod discover;
mod partition;
use super::{
    check_lean, output, run_check_multi, Args, Codegen, Direction, Item, MultiSource, TypeExpr,
};
use crate::prove::export_model;
use arch::ast::{ModuleBodyItem as Body, ModuleDecl};
use miette::{bail, miette, IntoDiagnostic, Result, WrapErr};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    fs,
    path::Path,
};

struct Design {
    name: String,
    ports: BTreeMap<String, (Direction, bool)>,
    sv: String,
}

pub(super) fn candidate(items: &[Item]) -> bool {
    items.iter().any(|i| matches!(i, Item::Module(_)))
        && items.iter().all(|i| match i {
            Item::Module(m) => m.ports.iter().all(|p| {
                p.reg_info.is_none() && !matches!(p.ty, TypeExpr::Clock(_) | TypeExpr::Reset(..))
            }),
            Item::Function(_) | Item::Struct(_) | Item::Enum(_) => true,
            _ => false,
        })
}

fn top<'a>(items: &'a [Item], requested: Option<&str>) -> Result<&'a ModuleDecl> {
    let mut children = BTreeSet::new();
    let mut modules = Vec::new();
    for item in items {
        match item {
            Item::Module(m) => {
                modules.push(m);
                for b in &m.body {
                    match b {
                        Body::Inst(i) => {
                            children.insert(i.module_name.name.as_str());
                        }
                        Body::RegDecl(_)
                        | Body::RegBlock(_)
                        | Body::LatchBlock(_)
                        | Body::PipeRegDecl(_)
                        | Body::Thread(_)
                        | Body::Resource(_) => {
                            bail!("stateful construct in combinational module {}", m.name.name)
                        }
                        _ => {}
                    }
                }
                if m.ports.iter().any(|p| {
                    p.reg_info.is_some() || matches!(p.ty, TypeExpr::Clock(_) | TypeExpr::Reset(..))
                }) {
                    bail!("combinational modules cannot have clocks, resets or registered ports")
                }
            }
            Item::Function(_) | Item::Struct(_) | Item::Enum(_) => (),
            _ => bail!("expected combinational ARCH modules"),
        }
    }
    modules.retain(|m| {
        requested.map_or_else(
            || !children.contains(m.name.name.as_str()),
            |t| t == m.name.name,
        )
    });
    match modules.as_slice() {
        [m] => Ok(*m),
        _ => bail!("expected one combinational root module, use --top to select a common name"),
    }
}

fn valid(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn compile(path: &Path, requested: Option<&str>) -> Result<Design> {
    let ms = MultiSource::from_files(&[path.to_owned()])?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    let m = top(&ast.items, requested)?;
    if !valid(&m.name.name) {
        bail!("unsupported combinational module name")
    }
    let mut ports = BTreeMap::new();
    for p in &m.ports {
        if !valid(&p.name.name)
            || p.bus_info.is_some()
            || p.unpacked
            || !matches!(
                p.ty,
                TypeExpr::UInt(_) | TypeExpr::SInt(_) | TypeExpr::Bool | TypeExpr::Bit
            )
        {
            bail!("expected Bool, Bit, UInt or SInt port: {}", p.name.name)
        }
        ports.insert(
            p.name.name.clone(),
            (p.direction, matches!(p.ty, TypeExpr::SInt(_))),
        );
    }
    if !ports.values().any(|p| p.0 == Direction::Out) {
        bail!("expected at least one combinational output")
    }
    let sv = Codegen::new(&symbols, &ast, overloads)
        .with_suppress_auto_sva(true)
        .generate_items(&ast.items);
    Ok(Design {
        name: m.name.name.clone(),
        ports,
        sv,
    })
}

// Get widths after parameter elaboration. Check both directions of the
// correspondence so a missing or additional observable cannot go unnoticed.
fn export(
    dir: &Path,
    stem: &str,
    design: &Design,
    names: &[&str],
) -> Result<BTreeMap<String, u32>> {
    let (keep, hide) = partition::lowering(names);
    export_model(
        dir,
        stem,
        &design.sv,
        &format!(
            "hierarchy -check -top {}
proc
flatten
select -assert-none t:*ff* t:*latch* t:$sr t:$any* t:$all* t:$initstate
memory_map
{keep}opt -keepdc
check -assert
rename -hide{hide}",
            design.name
        ),
    )?;
    let smt = fs::read_to_string(dir.join(format!("{stem}.smt2"))).into_diagnostic()?;
    let mut widths = BTreeMap::new();
    for line in smt.lines() {
        let Some(info) = line.strip_prefix("; yosys-smt2-") else {
            continue;
        };
        let mut parts = info.split_whitespace();
        let direction = match parts.next() {
            Some("wire") => {
                if let Some(name) = parts.next().filter(|n| names.contains(n)) {
                    let width = parts
                        .next()
                        .and_then(|s| s.parse::<u32>().ok())
                        .filter(|w| *w > 0)
                        .ok_or_else(|| miette!("invalid width in {line}"))?;
                    widths.insert(name.to_owned(), width);
                }
                continue;
            }
            Some("input") => Direction::In,
            Some("output") => Direction::Out,
            Some("register" | "memory") => bail!("unexpected state in {stem} model"),
            _ => continue,
        };
        let id = parts
            .next()
            .ok_or_else(|| miette!("missing port in {line}"))?;
        let width = parts
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|w| *w > 0)
            .ok_or_else(|| miette!("invalid width in {line}"))?;
        if design.ports.get(id).map(|p| p.0) != Some(direction)
            || widths.insert(id.to_string(), width).is_some()
        {
            bail!("unexpected {stem} model port {id}")
        }
    }
    for name in names {
        if !widths.contains_key(*name) {
            bail!("missing {stem} cut {name}")
        }
    }
    if widths.len() != design.ports.len() + names.len() {
        bail!("missing {stem} model ports")
    }
    Ok(widths)
}

fn interface(design: &Design) -> (String, String, Vec<(&String, String)>) {
    let mut params = "(x : Gold.State) (y : Gate.State)".to_owned();
    let mut args = "x y".to_owned();
    let mut goals = Vec::new();
    for (id, (dir, _)) in &design.ports {
        let eq = format!("Gold.n_{id} x = Gate.n_{id} y");
        if *dir == Direction::In {
            write!(params, "\n    (same_{id} : {eq})").unwrap();
            write!(args, " same_{id}").unwrap();
        } else {
            goals.push((id, eq));
        }
    }
    (params, args, goals)
}

fn proof(design: &Design) -> String {
    let (params, args, goals) = interface(design);
    let mut body = String::new();
    for (id, eq) in &goals {
        writeln!(
            body,
            r#"theorem output_{id} {params} :
    {eq} := by
  cases x
  cases y
  trace "Checking output {id}"
  unfold_circuits <;> bv_decide
"#
        )
        .unwrap();
    }
    assemble(&params, &args, &goals, body)
}

fn assemble(params: &str, args: &str, goals: &[(&String, String)], mut body: String) -> String {
    let mut terms = Vec::new();
    let mut outputs = Vec::new();
    for (id, eq) in goals {
        terms.push(format!("output_{id} {args}"));
        outputs.push(eq.as_str());
    }
    let term = if terms.len() == 1 {
        terms.remove(0)
    } else {
        format!("⟨{}⟩", terms.join(",\n   "))
    };
    writeln!(
        body,
        "theorem combinational {params} :\n    {} :=\n  {term}",
        outputs.join(" ∧\n    ")
    )
    .unwrap();
    include_str!("../../../proofs/lean_yosys/Prove/Combinational.lean.in")
        .replace("@THEOREMS@", &body)
}

// Export both models with the given boundaries kept. Port widths must agree.
// A cut whose two sides differ in width is returned for the caller to judge.
fn models(
    dir: &Path,
    gold: &Design,
    gate: &Design,
    cuts: &[partition::Cut],
) -> Result<(BTreeMap<String, u32>, Vec<usize>)> {
    let widths = export(
        dir,
        "gold",
        gold,
        &cuts.iter().map(|c| c.gold.as_str()).collect::<Vec<_>>(),
    )?;
    let other = export(
        dir,
        "gate",
        gate,
        &cuts.iter().map(|c| c.gate.as_str()).collect::<Vec<_>>(),
    )?;
    for id in gold.ports.keys() {
        let w = widths[id];
        if w != other[id] {
            bail!(
                "combinational port width mismatch for {id}: gold {w}, gate {}",
                other[id]
            )
        }
    }
    let uneven = (0..cuts.len())
        .filter(|i| widths[&cuts[*i].gold] != other[&cuts[*i].gate])
        .collect();
    Ok((widths, uneven))
}

pub(super) fn run(args: Args) -> Result<()> {
    let gold =
        compile(args.gold(), args.top.as_deref()).wrap_err("invalid gold combinational design")?;
    let gate =
        compile(&args.gate, args.top.as_deref()).wrap_err("invalid gate combinational design")?;
    if gold.ports != gate.ports {
        bail!("combinational port names, directions and signedness must match")
    }
    let plan = args.trace.plan(&args.out_dir);
    let cuts = partition::cuts(&args.cut, &gold)?;
    let (_tmp, dir) = output(&args.lean_project, args.out_dir.clone())?;
    if args.auto_cuts {
        auto::run(&args, &dir, &gold, &gate, &cuts, &plan)?;
    } else {
        let (widths, uneven) = models(&dir, &gold, &gate, &cuts)?;
        if let Some(cut) = uneven.first().map(|i| &cuts[*i]) {
            bail!("cut width mismatch for {}={}", cut.gold, cut.gate)
        }
        if args.partition {
            partition::verify(&args, &dir, &gold, &widths, &cuts, &plan)?;
        } else {
            let file = dir.join("Equiv.lean");
            fs::write(&file, proof(&gold)).into_diagnostic()?;
            check_lean(&args.lean_project, &file, false, false, &plan)?;
        }
    }
    println!(
        "PROVED combinational equivalence via Lean for {} and {} (all two-state inputs)",
        gold.name, gate.name
    );
    Ok(())
}
