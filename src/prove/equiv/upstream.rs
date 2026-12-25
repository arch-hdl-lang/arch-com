//! Import the flattened ARCH parent and verify the actual handshake, policy
//! and instance projection before lifting the transport proofs to the top.
use super::{literal, run_check_multi, Codegen, Direction, Item, MultiSource, TypeExpr};
use crate::prove::{execute, pipeline::top::projection};
use arch::ast::{ClockEdge, ModuleBodyItem, ResetKind, ResetLevel};
use miette::{bail, IntoDiagnostic, Result};
use std::{fmt::Write, fs, path::Path};

#[allow(clippy::too_many_arguments)]
pub(super) fn verify(
    dir: &Path,
    file: &Path,
    parent: &Path,
    ns: &str,
    reference: &super::policy::Spec,
    width: u32,
    flush: &[bool],
    computed: bool,
) -> Result<String> {
    if !flush[0] {
        bail!("controller mode needs a flushable ingress stage")
    }
    let mut files = vec![file.to_owned()];
    if parent != file {
        files.push(parent.to_owned());
    }
    let ms = MultiSource::from_files(&files)?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    let [Item::Pipeline(p), item @ Item::Module(m)] = ast.items.as_slice() else {
        bail!("expected one ARCH controller module alongside the pipeline")
    };
    let name = &m.name.name;
    let mut instance = None;

    let mut shadows = vec!["True".to_owned()];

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
    if !m.params.is_empty() {
        bail!("expected a concrete controller")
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
    flatten(dir, &stem, name, inst, &p.name.name)?;
    let mut tail = Vec::new();
    for i in 1..flush.len() {
        tail.push(format!("{ns}.kill{i} (pipe s) = false"));
    }
    tail.push("True".to_owned());
    // A computing transport separates the accepted word from its result.
    let body = if computed {
        include_str!("../../../proofs/lean_yosys/Prove/ControllerComputed.lean.in")
    } else {
        include_str!("../../../proofs/lean_yosys/Prove/Controller.lean.in")
    };
    Ok(format!(
        "{}{body}",
        include_str!("../../../proofs/lean_yosys/Prove/ControllerHead.lean.in")
    )
    .replace("@PIPE@", &projection(dir, &stem, inst)?)
    .replace("@MEMORY@", &reference.project(m)?)
    .replace("@BINDER@", if shadows.len() == 1 { "_s" } else { "s" })
    .replace("@SHADOW@", &shadows.join(" ∧ "))
    .replace("@TAIL@", &tail.join(" ∧ "))
    .replace("@DRIVE@", &drive(flush, computed))
    .replace("@LAST@", &(flush.len() - 1).to_string())
    .replace("@NS@", ns)
    .replace("@STEM@", &stem))
}

// Flatten the parent with its pipeline and keep every named net. Registers
// without reset must stay free state, so `opt` keeps don't-care values.
pub(super) fn flatten(dir: &Path, stem: &str, name: &str, inst: &str, pipe: &str) -> Result<()> {
    let top = format!("{stem}_top");
    let script = format!(
        "read_verilog -sv {stem}.sv {top}.sv
hierarchy -check -top {name}
select -assert-count 1 {name}/c:{inst} {name}/t:{pipe} %i
setattr -set keep 1 w:*
prep -flatten -top {name}
check -assert
memory_map
async2sync
opt -keepdc
dffunmap
write_smt2 -wires {top}.smt2
"
    );
    let ys = format!("{top}.ys");
    fs::write(dir.join(&ys), script).into_diagnostic()?;
    execute(dir, "yosys", &["-qs", &ys])
}

// Prove the stronger rule that no selected word leaves stage zero.
// Propagate that fact across each later link up to the last directive,
// where the general controller contract requires a cancellation deadline.
fn drive(flush: &[bool], computed: bool) -> String {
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
    // The policy reads accepted words. With a computing transport those
    // differ from the pipeline arrivals, which carry results.
    let (words, first) = if computed {
        (
            "(raw z)",
            r#"    obtain ⟨h,_⟩ := pins _ (invariant r k).1
    rw [(invariant r k).2] at h
    change @NS@.kill0 (pipe (z (k+1))) = ((a k).valid && decisions (raw z) (rank a k))
    rw [h,ranks r k]
    change ((a k).valid && _) = _
    cases v : (a k).valid
    · simp
    · rw [decision_at (raw z) k ((enters r k).1.symm.trans v)]
      rfl"#,
        )
    } else {
        (
            "a",
            r#"    have h := (pins _ (invariant r k).1).1
    rw [(invariant r k).2] at h
    change @NS@.kill0 _ = ((a k).valid && dropAt (fold (Equiv.stream a k)) (a k).data) at h
    change @NS@.kill0 (pipe (z (k+1))) = ((a k).valid && decisions a (rank a k))
    rw [h]
    cases v : (a k).valid
    · simp
    · rw [decision_at a k v]"#,
        )
    };
    let subject = if computed {
        "raw z"
    } else {
        "@NS@.arrivals (trace z)"
    };
    format!(
        r#"theorem implementsPolicy (r : Run z) : @NS@.controller (trace z) (decisions ({subject})) := by
  let x := trace z
  let a := @NS@.arrivals x
  let select := fun i => decisions {words} (rank a i)
  have run := connected r
  have first : ∀ k, @NS@.kill0 (x (k+1)) = ((@NS@.enter0 (x (k+1))).valid && select k) := by
    intro k
{first}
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
