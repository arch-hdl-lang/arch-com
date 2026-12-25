
-- Append after DuplicateCorrect.lean for parents whose transport copies words.
namespace Duplicate
-- Every retirement history of either top is a prefix of the deduplicated
-- accepted history, under any stall or wait schedule and without fairness.
-- Once nothing is pending the two are equal.
theorem gold_output {z : Nat → GoldTop.State} (r : GoldTop.Run z) (n : Nat) :
    GoldTop.outputs z n <+: dedup (GoldTop.inputs z n) ∧
    ((Gold.ghost (GoldTop.trace z)).pending n = [] →
      GoldTop.outputs z n = dedup (GoldTop.inputs z n)) := by
  rw [← survivors_correct]
  exact ⟨(GoldTop.refines r n).1, fun h => ((GoldTop.refines r n).2 h).2⟩

theorem gate_output {z : Nat → GateTop.State} (r : GateTop.Run z) (n : Nat) :
    GateTop.outputs z n <+: dedup (GateTop.inputs z n) ∧
    ((Gate.ghost (GateTop.trace z)).pending n = [] →
      GateTop.outputs z n = dedup (GateTop.inputs z n)) := by
  rw [← survivors_correct]
  exact ⟨(GateTop.refines r n).1, fun h => ((GateTop.refines r n).2 h).2⟩

#print axioms gold_output
#print axioms gate_output
end Duplicate
