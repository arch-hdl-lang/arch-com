//! Turn a one-step-per-acceptance ARCH reference into a Lean transducer.
//! The extracted expressions are candidates. Lean checks the entire graph
//! against the imported SMT transition before using it as the specification.
use super::{
    literal, run_check_multi, Codegen, Direction, Item, ModuleDecl, MultiSource, TypeExpr,
};
use crate::prove::export_model;
use arch::ast::{ClockEdge, ModuleBodyItem, ResetKind, ResetLevel};
use miette::{bail, miette, IntoDiagnostic, Result};
use std::{collections::BTreeMap, fs, path::Path};

pub(super) struct Spec {
    pub lean: String,
    regs: Vec<(String, u32)>,
}

fn bits(ty: &TypeExpr) -> Option<u32> {
    match ty {
        TypeExpr::Bool | TypeExpr::Bit => Some(1),
        TypeExpr::UInt(n) => literal(n),
        _ => None,
    }
}

fn tuple(items: &[String]) -> String {
    if items.is_empty() {
        "()".into()
    } else {
        format!("({})", items.join(", "))
    }
}

impl Spec {
    // Explicit policy_<name> views allow a different implementation encoding.
    pub fn project(&self, top: &ModuleDecl) -> Result<String> {
        let mut fields = Vec::new();
        for (name, w) in &self.regs {
            let view = format!("policy_{name}");
            let signal = [&view, name]
                .into_iter()
                .find(|id| {
                    top.body.iter().any(|b| match b {
                        ModuleBodyItem::RegDecl(r) => {
                            r.name.name == **id && bits(&r.ty) == Some(*w)
                        }
                        ModuleBodyItem::LetBinding(l) => {
                            l.name.name == **id && l.ty.as_ref().and_then(bits) == Some(*w)
                        }
                        ModuleBodyItem::WireDecl(wire) => {
                            wire.name.name == **id && bits(&wire.ty) == Some(*w)
                        }
                        _ => false,
                    })
                })
                .ok_or_else(|| {
                    miette!(
                        "{} needs {name} or {view} ({w} bits) to represent the policy state",
                        top.name.name
                    )
                })?;
            fields.push(if *w == 1 {
                format!("BitVec.ofBool (n_{signal} _s)")
            } else {
                format!("n_{signal} _s")
            });
        }
        Ok(tuple(&fields))
    }
}

pub(super) fn pattern(bits: &str) -> Result<Spec> {
    if bits.len() < 2
        || !bits.len().is_power_of_two()
        || !bits.bytes().all(|b| matches!(b, b'0' | b'1'))
    {
        bail!("--flush-pattern requires a power-of-two number of binary digits (at least two)")
    }
    let w = bits.len().ilog2();
    let mut terms = vec!["false".to_owned()];
    for (i, b) in bits.bytes().enumerate() {
        if b == b'1' {
            terms.push(format!("(phase == {i})"));
        }
    }
    let predicate = terms.join(" || ");
    Ok(Spec {
        regs: vec![("phase".into(), w)],
        lean: format!(
            "
namespace Ingress
abbrev Memory := BitVec {w}
def initial : Memory := 0
def stepMem (phase : Memory) (_ : Gold.Word) := phase + 1
def dropAt (phase : Memory) (_ : Gold.Word) := {predicate}
end Ingress
"
        ),
    })
}

pub(super) fn compile(file: &Path, dir: &Path, width: u32) -> Result<Spec> {
    let ms = MultiSource::from_files(&[file.to_owned()])?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    let [Item::Module(m)] = ast.items.as_slice() else {
        bail!("--policy expects one ARCH reference module")
    };
    use Direction::{In, Out};
    if !m.params.is_empty()
        || m.ports.len() != 4
        || !m
            .ports
            .iter()
            .all(|p| match (p.name.name.as_str(), p.direction, &p.ty) {
                ("clk", In, TypeExpr::Clock(_))
                | ("rst", In, TypeExpr::Reset(ResetKind::Sync, ResetLevel::High))
                | ("discard", Out, TypeExpr::Bool) => true,
                ("data_in", In, TypeExpr::UInt(n)) => literal(n) == Some(width),
                _ => false,
            })
    {
        bail!("--policy expects clk, active-high synchronous rst, data_in: UInt<{width}> and discard: out Bool")
    }
    let mut regs = vec![];
    for b in &m.body {
        match b {
            ModuleBodyItem::RegDecl(r) => {
                let width = bits(&r.ty).ok_or_else(|| {
                    miette!(
                        "policy register {} needs a scalar bit or UInt type",
                        r.name.name
                    )
                })?;
                regs.push((r.name.name.clone(), width));
            }
            ModuleBodyItem::RegBlock(b)
                if b.clock.name == "clk" && b.clock_edge == ClockEdge::Rising => {}
            ModuleBodyItem::CombBlock(_)
            | ModuleBodyItem::WireDecl(_)
            | ModuleBodyItem::LetBinding(_) => (),
            _ => bail!("--policy expects a flat reference with rising-edge clk"),
        }
    }
    let sv = Codegen::new(&symbols, &ast, overloads)
        .with_suppress_auto_sva(true)
        .generate_items(&ast.items);
    export_model(
        dir,
        "policy",
        &sv,
        &format!(
            "setattr -set keep 1 w:*\nprep -flatten -top {}\ncheck -assert\nopt\ndffunmap",
            m.name.name
        ),
    )?;
    let smt = fs::read_to_string(dir.join("policy.smt2")).into_diagnostic()?;
    let lean = transducer(&smt, &regs)?;
    Ok(Spec { regs, lean })
}

fn transducer(smt: &str, regs: &[(String, u32)]) -> Result<String> {
    let mut fields = BTreeMap::new();
    let mut updates = BTreeMap::new();
    for l in smt.lines() {
        if l.starts_with("(declare-fun ") && l.contains('#') {
            let (sort, net) = l
                .split_once("; \\")
                .ok_or_else(|| miette!("missing policy field name"))?;
            fields.insert(net.trim(), (index(sort)?, sort.contains("BitVec 1)")));
        } else if l.contains(" next_state)") {
            let (lhs, rhs) = l
                .split_once(" state)")
                .ok_or_else(|| miette!("unsupported policy transition: {l}"))?;
            updates.insert(index(rhs)?, index(lhs)?);
        }
    }
    let mut pack = vec!["  s_is := false".to_string()];
    let mut read = Vec::new();
    let mut next = Vec::new();
    let mut types = Vec::new();
    for (&net, &(idx, one)) in &fields {
        let arg = match net {
            "clk" => "false".into(),
            "rst" => "reset".into(),
            "data_in" => "word".into(),
            // Yosys can lower a reduction to one Boolean input per bit.
            n if n.starts_with("data_in [") => {
                let bit = n
                    .strip_prefix("data_in [")
                    .and_then(|s| s.strip_suffix(']'))
                    .and_then(|s| s.parse::<u32>().ok())
                    .ok_or_else(|| miette!("unsupported policy input {n}"))?;
                format!("(word.getLsbD {bit})")
            }
            _ => {
                let i = regs
                    .iter()
                    .position(|(n, _)| n == net)
                    .ok_or_else(|| miette!("unsupported policy state field {net}"))?;
                let path = format!(
                    "_m{}{}",
                    ".2".repeat(i),
                    if i + 1 < regs.len() { ".1" } else { "" }
                );
                pack.push(format!("  v{idx} := {path}"));
                continue;
            }
        };
        let arg = if one {
            format!("BitVec.ofBool {arg}")
        } else {
            arg
        };
        pack.push(format!("  v{idx} := {arg}"));
    }
    for (name, w) in regs {
        let &(idx, _) = fields.get(name.as_str()).ok_or_else(|| {
            miette!("policy register {name} must be preserved in the Yosys model")
        })?;
        let src = updates
            .get(&idx)
            .ok_or_else(|| miette!("no policy update for {name}"))?;
        types.push(format!("BitVec {w}"));
        read.push(format!("_s.v{idx}"));
        next.push(if fields.values().any(|(id, _)| id == src) {
            format!("_s.v{src}")
        } else {
            format!("v{src} _s")
        });
    }
    Ok(
        include_str!("../../../proofs/lean_yosys/Prove/Reference.lean.in")
            .replace(
                "@MEM@",
                if types.is_empty() {
                    "Unit".into()
                } else {
                    types.join(" × ")
                }
                .as_str(),
            )
            .replace("@PACK@", &pack.join("\n"))
            .replace("@READ@", &tuple(&read))
            .replace("@NEXT@", &tuple(&next))
            .replace("@ZERO@", &tuple(&vec!["0".into(); regs.len()])),
    )
}

fn index(term: &str) -> Result<usize> {
    term.split_once('#')
        .and_then(|(_, s)| s.split_once('|'))
        .and_then(|(n, _)| n.parse().ok())
        .ok_or_else(|| miette!("expected numeric Yosys net in policy transition: {term}"))
}
