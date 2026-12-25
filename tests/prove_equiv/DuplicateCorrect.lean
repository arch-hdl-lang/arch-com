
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

-- The specification of the external output stream, written without any
-- reference to the policy: keep a word unless it repeats its predecessor.
def keepFirst (prev : Option Gold.Word) : List Gold.Word → List Gold.Word
  | [] => []
  | w :: ws => if prev = some w then keepFirst (some w) ws else w :: keepFirst (some w) ws

def dedup (xs : List Gold.Word) := keepFirst none xs

example : dedup [0, 0, 5, 5, 5, 0, 7] = [0, 5, 0, 7] := by decide

theorem answer_correct (pre ys : List Gold.Word) (w : Gold.Word) :
    Ingress.answer (pre ++ w :: ys) pre.length = true ↔ pre.getLast? = some w := by
  have t : (pre ++ w :: ys).take pre.length = pre := by simp
  have g : (pre ++ w :: ys)[pre.length]?.getD 0 = w := by simp
  rw [Ingress.answer, t, g, policy_correct]

theorem survivors_from (ys : List Gold.Word) : ∀ pre : List Gold.Word,
    ((ys.zipIdx pre.length).filter (fun z => !Ingress.answer (pre ++ ys) z.2)).map Prod.fst =
      keepFirst pre.getLast? ys := by
  induction ys with
  | nil => intro pre; simp [keepFirst]
  | cons w ys ih =>
    intro pre
    have tail := ih (pre ++ [w])
    have e1 : (pre ++ [w]) ++ ys = pre ++ w :: ys := by simp
    have e2 : (pre ++ [w]).length = pre.length + 1 := by simp
    have e3 : (pre ++ [w]).getLast? = some w := by simp
    rw [e1, e2, e3] at tail
    by_cases h : pre.getLast? = some w
    · have a := (answer_correct pre ys w).mpr h
      simp [a, tail, keepFirst, h]
    · have a : Ingress.answer (pre ++ w :: ys) pre.length = false :=
        Bool.eq_false_iff.mpr (fun t => h ((answer_correct pre ys w).mp t))
      simp [a, tail, keepFirst, h]

-- The survivors used by the generic equivalence proof are exactly the
-- independently specified stream.
theorem survivors_correct (xs : List Gold.Word) : Ingress.survivorsOf xs = dedup xs := by
  simpa [Ingress.survivorsOf, Equiv.expected, dedup] using survivors_from xs []

#print axioms survivors_correct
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
