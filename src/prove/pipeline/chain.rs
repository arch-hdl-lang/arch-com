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
    resolve: String,
    pub conditions: &'static str,
    flush: bool,
}

impl Chain {
    pub fn build(p: &PipelineDecl, waiting: &[bool]) -> Result<Self> {
        let mut proof = Self::default();
        let n = waiting.len();
        let mut has_stalls = false;
        writeln!(proof.machines, "def stop{n} (_s : State) := false").unwrap();
        writeln!(
            proof.unblock,
            "  have free{n} : ∀ i, ∃ j, i ≤ j ∧ stop{n} (x (j+1)) = false :=
    fun i => ⟨i, Nat.le_refl _, rfl⟩"
        )
        .unwrap();
        for i in (0..n).rev() {
            let next = i + 1;
            let stage = &p.stages[i];
            let mut local = stage
                .stall_cond
                .iter()
                .map(|e| super::control(p, e))
                .collect::<Result<Vec<_>>>()?;
            // Global stalls propagate from the final stage.
            if next == n {
                for c in &p.stall_conds {
                    local.push(super::control(p, &c.condition)?);
                }
            }
            let kills = p
                .flush_directives
                .iter()
                .filter(|f| f.target_stage.name == stage.name.name)
                .map(|f| super::control(p, &f.condition))
                .collect::<Result<Vec<_>>>()?;
            if kills.is_empty() {
                writeln!(proof.machines, "@[simp] def kill{i} (_s : State) := false").unwrap();
            } else {
                proof.flush = true;
                writeln!(
                    proof.machines,
                    "def kill{i} (s : State) := {}",
                    kills.join(" || ")
                )
                .unwrap();
            }
            let mut block = format!("stop{next}");
            if !local.is_empty() {
                writeln!(
                    proof.machines,
                    "def block{i} (s : State) := stop{next} s || {}",
                    local.join(" || ")
                )
                .unwrap();
                writeln!(
                    proof.fairness,
                    "  release{i} : (∀ i, ∃ j, i ≤ j ∧ stop{next} (x (j+1)) = false) →
    ∀ i, ∃ j, i ≤ j ∧ block{i} (x (j+1)) = false"
                )
                .unwrap();
                block = format!("block{i}");
                has_stalls = true;
            }
            let down = format!("{block} s");
            let available = if local.is_empty() {
                format!("free{next}")
            } else {
                format!("(fair.release{i} free{next})")
            };
            if !waiting[i] {
                writeln!(proof.machines, "def stop{i} (s : State) := {down}").unwrap();
                writeln!(proof.unblock, "  have free{i} := {available}").unwrap();
                continue;
            }
            let launch = if i == 0 {
                "true".to_owned()
            } else {
                let prev = p.stages[i - 1].name.name.to_ascii_lowercase();
                format!("n_{prev}_valid_r s && !n_{prev}_stall s")
            };
            let (machine, _) = wait::machine(
                p,
                &p.stages[i],
                false,
                &launch,
                &down,
                &format!("kill{i} s"),
            )?;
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
    (downstream := fun k => {block} (x (k+1)))
    (Gate{i}.eventually_idle r fair.gate{i}) {available}
    (fun k => (Gate{i}.phase_step (r.step (k+1)) (r.active k)
      (r.active (k+1)) (Gate{i}.legalAt r k)).2.2.2.1)"
            )
            .unwrap();
        }
        let mut composed = "route0".to_string();
        for i in 0..n {
            let right = ".2".repeat(i);
            write!(
                proof.resolve,
                "have route{i} := YosysLean.Pipeline.resolve
    (enter := fun k => enter{i} (x (k+1))) (kill := fun k => kill{i} (x (k+1)))
    (fun k => (links k){right}.1) advances{right}.1
  "
            )
            .unwrap();
            if i > 0 {
                composed = format!("Resolves.trans ({composed}) route{i}");
            }
            write!(proof.fair_stages, "fun i _ => free{i} i, ").unwrap();
        }
        write!(proof.resolve, "exact {composed}").unwrap();
        proof.conditions = match (proof.flush, has_stalls) {
            (true, true) => ", fair stall release and no cancellations for full delivery",
            (true, false) => " and no cancellations for full delivery",
            (false, true) => " and fair stall release",
            _ => "",
        };
        Ok(proof)
    }

    pub fn finish(self, template: String) -> String {
        let (name, liveness) = if self.fairness.is_empty() {
            ("eventual_delivery", String::new())
        } else {
            // Keep the unconditional API for pipelines without flush directives.
            let (safe, no_kills, empty, safe_proof) = if self.flush {
                (
                    "(safe : ∀ k, canceled (x (k+1)) = [])",
                    "(noKills : flushed x n = [])",
                    "exact noKills",
                    "exact safe",
                )
            } else {
                (
                    "",
                    "",
                    "induction n with
  | zero => rfl
  | succ k ih =>
    unfold flushed at *
    rw [history, ih]
    simp [canceled, cancel]",
                    "intro k; simp [canceled, cancel]",
                )
            };
            (
                "delivery_of_advances",
                include_str!("../../../proofs/lean_yosys/Prove/WaitChain.lean.in")
                    .replace("@RESOLVE@", &self.resolve)
                    .replace("@AT@", &self.reachable)
                    .replace("@FAIR_GUARDS@", &self.fairness)
                    .replace("@SAFE@", safe)
                    .replace("@NO_KILLS@", no_kills)
                    .replace("@EMPTY@", empty)
                    .replace("@SAFE_PROOF@", safe_proof)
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
