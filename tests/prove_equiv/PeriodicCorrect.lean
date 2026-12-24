
-- Append to the generated Equiv.lean. The expected period and offset
-- come from the design specification, independently of either RTL top.
namespace Periodic
open Reference

theorem reset_correct : initial = 0 := by
  unfold_reference <;> bv_decide

theorem step_correct (m : Mem) (w : Gold.Word) : stepMem m w = m + 1 := by
  unfold_reference <;> bv_decide

theorem select_correct (m : Mem) (w : Gold.Word) : dropAt m w = true ↔ m = 1 := by
  unfold_reference <;> bv_decide

theorem phase_correct (xs : List Gold.Word) :
    Ingress.fold xs = BitVec.ofNat 2 xs.length := by
  have count (ys : List Gold.Word) (n : Nat) :
      ys.foldl stepMem (BitVec.ofNat 2 n) = BitVec.ofNat 2 (n + ys.length) := by
    induction ys generalizing n with
    | nil => rfl
    | cons w ys ih =>
      have inc : BitVec.ofNat 2 n + 1 = BitVec.ofNat 2 (n+1) := by
        apply BitVec.eq_of_toNat_eq
        simp [BitVec.toNat_add, BitVec.toNat_ofNat, Nat.add_mod]
      rw [List.foldl_cons, step_correct, inc, ih, List.length_cons]
      congr 1
      omega
  change xs.foldl stepMem initial = _
  rw [reset_correct]
  simpa using count xs 0

theorem policy_correct (xs : List Gold.Word) (w : Gold.Word) :
    dropAt (Ingress.fold xs) w = true ↔ xs.length % 4 = 1 := by
  rw [select_correct, phase_correct, ← BitVec.toNat_inj]
  simp [BitVec.toNat_ofNat]

#print axioms policy_correct
-- Check the actual ingress kill pins on every active cycle, without fairness.
theorem gold_correct {z : Nat → GoldTop.State} (r : GoldTop.Run z) (k : Nat) :
    Gold.kill0 (GoldTop.pipe (z (k+1))) = true ↔
      (GoldTop.incoming (z (k+1))).valid = true ∧ (GoldTop.inputs z k).length % 4 = 1 := by
  rw [GoldTop.cancellation r, Bool.and_eq_true, policy_correct]

theorem gate_correct {z : Nat → GateTop.State} (r : GateTop.Run z) (k : Nat) :
    Gate.kill0 (GateTop.pipe (z (k+1))) = true ↔
      (GateTop.incoming (z (k+1))).valid = true ∧ (GateTop.inputs z k).length % 4 = 1 := by
  rw [GateTop.cancellation r, Bool.and_eq_true, policy_correct]

#print axioms gold_correct
#print axioms gate_correct
end Periodic
