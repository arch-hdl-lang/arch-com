
-- Append to the Equiv.lean generated for the consecutive-duplicate controllers.
-- The specification is stated over the accepted payload history alone,
-- independently of either RTL top: a word is canceled exactly when an earlier
-- accepted word exists and the most recent one equals it.
namespace Duplicate
open Reference

-- The lemmas below never name a component of the extracted policy state, so
-- they do not depend on how extraction orders or encodes its registers.

-- Nothing is canceled before the first accepted word, even a zero word.
theorem first_kept (w : Gold.Word) : dropAt initial w = false := by
  unfold_reference <;> bv_decide

-- After any accepted word the decision depends on that word alone.
theorem select_correct (m : Mem) (v w : Gold.Word) :
    dropAt (stepMem m v) w = true ↔ v = w := by
  obtain ⟨first, second⟩ := m
  unfold_reference <;> bv_decide

theorem policy_correct (xs : List Gold.Word) (w : Gold.Word) :
    dropAt (Ingress.fold xs) w = true ↔ xs.getLast? = some w := by
  rcases List.eq_nil_or_concat xs with rfl | ⟨ys, v, rfl⟩
  · simpa [Ingress.fold] using first_kept w
  · have last : Ingress.fold (ys.concat v) = stepMem (Ingress.fold ys) v := by
      simp [Ingress.fold, List.concat_eq_append, List.foldl_append]
    rw [last, select_correct]
    simp [List.concat_eq_append]

#print axioms policy_correct
-- Check the actual ingress kill pins on every active cycle, without fairness.
theorem gold_correct {z : Nat → GoldTop.State} (r : GoldTop.Run z) (k : Nat) :
    Gold.kill0 (GoldTop.pipe (z (k+1))) = true ↔
      (GoldTop.incoming (z (k+1))).valid = true ∧
        (GoldTop.inputs z k).getLast? = some (GoldTop.n_data_in (z (k+1))) := by
  rw [GoldTop.cancellation r, Bool.and_eq_true, policy_correct]

theorem gate_correct {z : Nat → GateTop.State} (r : GateTop.Run z) (k : Nat) :
    Gate.kill0 (GateTop.pipe (z (k+1))) = true ↔
      (GateTop.incoming (z (k+1))).valid = true ∧
        (GateTop.inputs z k).getLast? = some (GateTop.n_data_in (z (k+1))) := by
  rw [GateTop.cancellation r, Bool.and_eq_true, policy_correct]

#print axioms gold_correct
#print axioms gate_correct
end Duplicate
