//! Import the flattened ARCH parent and verify the actual handshake, policy
//! and instance projection before lifting the transport proofs to the top.
use super::{literal, run_check_multi, Codegen, Direction, Item, MultiSource, TypeExpr};
use crate::prove::{execute, pipeline::top::projection};
use arch::ast::{ClockEdge, ModuleBodyItem, ResetKind, ResetLevel};
use miette::{bail, IntoDiagnostic, Result};
use std::{fmt::Write, fs, path::Path};

pub(super) fn policy(bits: &str) -> Result<String> {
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
    Ok(format!(
        "
namespace Ingress
abbrev Phase := BitVec {w}
def dropAt (phase : Phase) := {predicate}
def policy (i : Nat) := dropAt (BitVec.ofNat {w} i)
end Ingress
"
    ))
}

pub(super) fn verify(
    dir: &Path,
    file: &Path,
    parent: &Path,
    ns: &str,
    pattern: &str,
    width: u32,
    flush: &[bool],
) -> Result<String> {
    if !flush[0] {
        bail!("controller mode needs a flushable ingress stage")
    }
    let ms = MultiSource::from_files(&[file.to_owned(), parent.to_owned()])?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    let [Item::Pipeline(p), item @ Item::Module(m)] = ast.items.as_slice() else {
        bail!("expected one ARCH controller module alongside the pipeline")
    };
    let name = &m.name.name;
    let mut instance = None;
    let mut phase = false;
    let mut shadows = vec!["True".to_owned()];
    let w = pattern.len().ilog2();
    for b in &m.body {
        match b {
            ModuleBodyItem::Inst(i)
                if instance.is_none()
                    && i.module_name.name == p.name.name
                    && i.param_assigns.is_empty() =>
            {
                instance = Some(&i.name.name);
            }
            ModuleBodyItem::RegDecl(r) => {
                if r.name.name == "phase" && matches!(&r.ty, TypeExpr::UInt(n) if literal(n) == Some(w)) {
                    phase = true;
                }
                // These are induction goals. A mismatched mirror must fail
                // either the reset or the preservation proof.
                if let Some(net) = r.name.name.strip_prefix("shadow_") {
                    shadows.push(format!("n_shadow_{net} s = {ns}.n_{net} (pipe s)"));
                }
            }
            ModuleBodyItem::RegBlock(b)
                if b.clock.name == "clk" && b.clock_edge == ClockEdge::Rising => (),
            ModuleBodyItem::CombBlock(_)
            | ModuleBodyItem::WireDecl(_)
            | ModuleBodyItem::LetBinding(_) => (),
            _ => bail!(
                "unsupported controller body in {name}, expected rising-edge clk and one direct pipeline instance"
            ),
        }
    }
    let Some(inst) = instance else {
        bail!("expected one direct pipeline instance")
    };
    if !phase || !m.params.is_empty() {
        bail!("expected a concrete controller with phase: UInt<{w}>")
    }
    let mut needed = vec![
        "clk",
        "rst",
        "in_valid",
        "in_ready",
        "data_in",
        "out_valid",
        "out_ready",
        "data_out",
    ];
    for port in &m.ports {
        use Direction::{In, Out};
        let pin = port.name.name.as_str();
        match (pin, port.direction, &port.ty) {
            ("clk", In, TypeExpr::Clock(_))
            | ("rst", In, TypeExpr::Reset(ResetKind::Sync, ResetLevel::High))
            | ("in_valid" | "out_ready", In, TypeExpr::Bool)
            | ("in_ready" | "out_valid", Out, TypeExpr::Bool) => (),
            ("data_in", In, TypeExpr::UInt(n)) | ("data_out", Out, TypeExpr::UInt(n))
                if literal(n) == Some(width) => {}
            (_, In, TypeExpr::Bool) if !needed.contains(&pin) => (),
            _ => bail!("unexpected controller port {pin} in {name}"),
        }
        needed.retain(|&s| s != pin);
    }
    if !needed.is_empty() {
        bail!("missing controller ports: {needed:?}")
    }
    let stem = ns.to_ascii_lowercase();
    let top = format!("{stem}_top");
    let rtl = Codegen::new(&symbols, &ast, overloads)
        .with_suppress_auto_sva(true)
        .generate_items(std::slice::from_ref(item));
    fs::write(dir.join(format!("{top}.sv")), rtl).into_diagnostic()?;
    let script = format!(
        "read_verilog -sv {stem}.sv {top}.sv
hierarchy -check -top {name}
select -assert-count 1 {name}/c:{inst} {name}/t:{} %i
setattr -set keep 1 w:*
prep -flatten -top {name}
check -assert
memory_map
async2sync
opt
dffunmap
write_smt2 -wires {top}.smt2
",
        p.name.name
    );
    let ys = format!("{top}.ys");
    fs::write(dir.join(&ys), script).into_diagnostic()?;
    execute(dir, "yosys", &["-qs", &ys])?;
    let mut tail = Vec::new();
    for i in 1..flush.len() {
        tail.push(format!("{ns}.kill{i} (pipe s) = false"));
    }
    tail.push("True".to_owned());
    Ok(
        include_str!("../../../proofs/lean_yosys/Prove/Controller.lean.in")
            .replace("@PIPE@", &projection(dir, &stem, inst)?)
            .replace(
                "@PHASE@",
                if w == 1 {
                    "BitVec.ofBool (n_phase s)"
                } else {
                    "n_phase s"
                },
            )
            .replace("@BINDER@", if shadows.len() == 1 { "_s" } else { "s" })
            .replace("@SHADOW@", &shadows.join(" ∧ "))
            .replace("@TAIL@", &tail.join(" ∧ "))
            .replace("@WIDTH@", &w.to_string())
            .replace("@DRIVE@", &drive(flush))
            .replace("@LAST@", &(flush.len() - 1).to_string())
            .replace("@NS@", ns)
            .replace("@STEM@", &stem),
    )
}

// Prove the stronger rule that no selected word leaves stage zero.
// Propagate that fact across each later link up to the last directive,
// where the general controller contract requires a cancellation deadline.
fn drive(flush: &[bool]) -> String {
    let last = flush.iter().rposition(|&b| b).unwrap();
    let mut facts = Vec::new();
    let mut drives = Vec::new();
    let mut proof = String::new();
    for (i, &can) in flush.iter().enumerate().take(last + 1) {
        facts.push(format!("h{i}"));
        let proj = ".2".repeat(i);
        let input = if i == 0 {
            "id".into()
        } else {
            format!("(@NS@.path{} x).tag", i - 1)
        };
        let link = format!("(fun k => (@NS@.linksAt run k){proj}.1)");
        let how = if i == 0 {
            "admission h0 (fun k => (@NS@.linksAt run k).1) first".to_owned()
        } else {
            format!(
                "downstream r{}.safe h{i} {link} (fun k => (rest k){}.1)",
                i - 1,
                ".2".repeat(i - 1)
            )
        };
        writeln!(proof,
            "  have d{i} : Drives (fun k => @NS@.cell{i} (x (k+1))) (fun k => @NS@.enter{i} (x (k+1)))
      (fun k => @NS@.stop{i} (x (k+1))) (fun k => @NS@.kill{i} (x (k+1))) {input} select true :=
    {how}").unwrap();
        if i < last {
            let join = if i == 0 {
                String::new()
            } else {
                format!("r{}.join ", i - 1)
            };
            writeln!(proof,
                "  have r{i} : Routes (@NS@.path{i} x) select true := {join}(routeStage d{i} h{i} {link})").unwrap();
        }
        if can {
            drives.push(if i == last {
                format!("d{i}")
            } else {
                format!("optional d{i}")
            });
        }
    }
    format!(
        r#"theorem implementsPolicy (r : Run z) : @NS@.controller (trace z) policy := by
  let x := trace z
  let select := fun i => policy (rank (@NS@.arrivals x) i)
  have run := connected r
  have first : ∀ k, @NS@.kill0 (x (k+1)) = ((@NS@.enter0 (x (k+1))).valid && select k) := by
    intro k
    have h := (pins _ (invariant r k).1).1
    rw [(invariant r k).2] at h
    exact h
  have rest : ∀ k, inactive (z (k+1)) := fun k => (pins _ (invariant r k).1).2.1
  obtain ⟨{},_⟩ := @NS@.clear (run.step 0) run.start
{}  exact ⟨{},trivial⟩

#print axioms implementsPolicy
"#,
        facts.join(","),
        proof,
        drives.join(",")
    )
}
