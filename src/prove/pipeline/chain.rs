//! Compose independently waiting stages with registered transport stages.
//! Build downstream first so each proof can use the progress of its suffix.
use super::{wait, PipelineDecl};
use miette::Result;
use std::fmt::Write;

#[derive(Default)]
pub(super) struct Chain {
    pub machines: String,
    assume: String,
    args: String,
    reachable: String,
    fairness: String,
    unblock: String,
    fair_stages: String,
    kills: String,
}

impl Chain {
    pub fn build(p: &PipelineDecl, waiting: &[bool]) -> Result<Self> {
        let mut proof = Self::default();
        let n = waiting.len();
        writeln!(proof.machines, "def stop{n} (_s : State) := false").unwrap();
        writeln!(
            proof.unblock,
            "  have free{n} : ∀ i, ∃ j, i ≤ j ∧ stop{n} (x (j+1)) = false :=
    fun i => ⟨i, Nat.le_refl _, rfl⟩"
        )
        .unwrap();
        for i in (0..n).rev() {
            let next = i + 1;
            let down = format!("stop{next} s");
            if !waiting[i] {
                writeln!(proof.machines, "def stop{i} (s : State) := {down}").unwrap();
                writeln!(proof.unblock, "  have free{i} := free{next}").unwrap();
                continue;
            }
            let launch = if i == 0 {
                "true".to_owned()
            } else {
                let prev = p.stages[i - 1].name.name.to_ascii_lowercase();
                format!("n_{prev}_valid_r s && !n_{prev}_stall s")
            };
            let (machine, _) = wait::machine(p, &p.stages[i], false, &launch, &down)?;
            writeln!(
                proof.machines,
                "namespace Gate{i}\n{machine}\nend Gate{i}
def stop{i} (s : State) := Gate{i}.busy s || {down}"
            )
            .unwrap();
            write!(proof.assume, " (legal{i} : Gate{i}.legal s)").unwrap();
            write!(proof.args, " legal{i}").unwrap();
            write!(proof.reachable, " (Gate{i}.legalAt r k)").unwrap();
            writeln!(proof.fairness, "  gate{i} : Gate{i}.FairRun x").unwrap();
            writeln!(
                proof.unblock,
                "  have free{i} := unblock
    (busy := fun k => Gate{i}.busy (x (k+1)))
    (downstream := fun k => stop{next} (x (k+1)))
    (Gate{i}.eventually_idle r fair.gate{i}) free{next}
    (fun k => (Gate{i}.phase_step (r.step (k+1)) (r.active k)
      (r.active (k+1)) (Gate{i}.legalAt r k)).2.2.2.1)"
            )
            .unwrap();
        }
        for i in 0..n {
            write!(proof.fair_stages, "fun i _ => free{i} i, ").unwrap();
            write!(proof.kills, ", kill{i}").unwrap();
        }
        Ok(proof)
    }

    pub fn finish(self, template: String) -> String {
        let (name, liveness) = if self.fairness.is_empty() {
            ("eventual_delivery", String::new())
        } else {
            (
                "delivery_of_advances",
                include_str!("../../../proofs/lean_yosys/Prove/WaitChain.lean.in")
                    .replace("@FAIR_GUARDS@", &self.fairness)
                    .replace("@KILLS@", &self.kills)
                    .replace("@UNBLOCK@", &self.unblock)
                    .replace("@FAIR_STAGES@", &self.fair_stages),
            )
        };
        template
            .replace("@ASSUME@", &self.assume)
            .replace("@USE@", &self.args)
            .replace("@AT@", &self.reachable)
            .replace("@DELIVERY@", name)
            .replace("@LIVENESS@", &liveness)
    }
}
