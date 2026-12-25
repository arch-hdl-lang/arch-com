
-- Append after DuplicateCorrect.lean for the ComputeStalled and ComputeWait
-- parents. The result function is written here by hand, independently of the
-- stage equations of either pipeline.
namespace Duplicate

def spec (w : Gold.Word) : Gold.Word := ((w + 3) &&& 0x0FF0#16) ^^^ 0x00A5#16

-- Distinct words share a result, so results cannot stand in for words.
example : spec 0 = spec 1 := by decide

theorem gold_computes (w : Gold.Word) : Gold.compute w = spec w := by
  simp only [spec, Gold.compute, Gold.after0, Gold.after1, Gold.after2,
    Gold.step0, Gold.step1, Gold.step2]
  all_goals bv_decide

theorem gate_computes (w : Gate.Word) : Gate.compute w = spec w := by
  simp only [spec, Gate.compute, Gate.after0, Gate.after1, Gate.after2,
    Gate.step0, Gate.step1, Gate.step2]
  all_goals bv_decide

-- Every retirement history of either top is a prefix of the results of the
-- deduplicated accepted words, under any stall or wait schedule and without
-- fairness. Deduplication applies to accepted words, before the computation.
-- Once nothing is pending the two are equal.
theorem gold_output {z : Nat → GoldTop.State} (r : GoldTop.Run z) (n : Nat) :
    GoldTop.outputs z n <+: (dedup (GoldTop.inputs z n)).map spec ∧
    ((Gold.ghost (GoldTop.trace z)).pending n = [] →
      GoldTop.outputs z n = (dedup (GoldTop.inputs z n)).map spec) := by
  have e : spec = Gold.compute := funext (fun w => (gold_computes w).symm)
  rw [e, ← survivors_correct]
  exact ⟨(GoldTop.refines r n).1, fun h => ((GoldTop.refines r n).2 h).2⟩

theorem gate_output {z : Nat → GateTop.State} (r : GateTop.Run z) (n : Nat) :
    GateTop.outputs z n <+: (dedup (GateTop.inputs z n)).map spec ∧
    ((Gate.ghost (GateTop.trace z)).pending n = [] →
      GateTop.outputs z n = (dedup (GateTop.inputs z n)).map spec) := by
  have e : spec = Gate.compute := funext (fun w => (gate_computes w).symm)
  rw [e, ← survivors_correct]
  exact ⟨(GateTop.refines r n).1, fun h => ((GateTop.refines r n).2 h).2⟩

#print axioms gold_output
#print axioms gate_output
end Duplicate
