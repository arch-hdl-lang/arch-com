import History
import SameID

namespace Nic400.RTL
noncomputable section
private abbrev Domain {A B : Type} (_ : A → B) := A
abbrev State := Domain Nic400Read2x2_t
abbrev active := «Nic400Read2x2_n rst»
abbrev transition := Nic400Read2x2_t

variable {s t : State} {m : Bool} {id : BitVec 3}

-- Pin the interface independently of the query generator.
theorem issue_iff (s : State) (m : Bool) (id : BitVec 3) :
    issue s m id = true ↔
      (if m then «Nic400Read2x2_n m1_ar_valid» s else «Nic400Read2x2_n m0_ar_valid» s) = true ∧
      (if m then «Nic400Read2x2_n m1_ar_ready» s else «Nic400Read2x2_n m0_ar_ready» s) = true ∧
      (if m then «Nic400Read2x2_n m1_ar_id» s else «Nic400Read2x2_n m0_ar_id» s) = id := by
  cases m <;> simp [issue, YosysLean.equalBits]

theorem retire_iff (s : State) (m : Bool) (id : BitVec 3) :
    retire s m id = true ↔
      (if m then «Nic400Read2x2_n m1_r_valid» s else «Nic400Read2x2_n m0_r_valid» s) = true ∧
      (if m then «Nic400Read2x2_n m1_r_ready» s else «Nic400Read2x2_n m0_r_ready» s) = true ∧
      (if m then «Nic400Read2x2_n m1_r_id» s else «Nic400Read2x2_n m0_r_id» s) = id ∧
      (if m then «Nic400Read2x2_n m1_r_last» s else «Nic400Read2x2_n m0_r_last» s) = true := by
  cases m <;> simp [retire, YosysLean.equalBits, and_assoc]

theorem release (step : transition s t = true)
    (reset : active s = false) (up : active t = true) (m : Bool) (id : BitVec 3) :
    validAR t = true ∧ occupied t m id = false := by
  have h := checked s t false m id
  simp only [active, transition] at *
  simp [step, reset, up] at h
  exact h.1

theorem advance (step : transition s t = true)
    (now : active s = true) (up : active t = true)
    (inv : validAR s = true) (stable : stableAR s t = true) (m : Bool) (id : BitVec 3) :
    validAR t = true ∧ (occupied s m id = true → issue s m id = false) ∧
    occupied t m id = (issue s m id || (occupied s m id && !retire s m id)) := by
  have h := checked s t false m id
  simp only [active, transition] at *
  simp [step, now, up, inv, stable, YosysLean.equalBool] at h
  have h := h.1
  exact ⟨h.1, fun hb => by simpa [hb] using h.2.1, h.2.2⟩

/-- Count handshakes in samples 1..n without consulting internal state. -/
def tally (x : Nat → State) (event : State → Bool) : Nat → Nat
  | 0 => 0
  | k+1 => tally x event k + (if event (x (k+1)) then 1 else 0)

/-- Sample 0 is reset. Samples 1 through n carry the events, with
sample n+1 exposing the resulting registers. No extension to an infinite
legal run is required. The only response assumption rules out an RLAST
handshake for an ID without a live request. -/
structure Run (x : Nat → State) (m : Bool) (id : BitVec 3) (n : Nat) : Prop where
  reset : active (x 0) = false
  up : ∀ k, k ≤ n → active (x (k+1)) = true
  step : ∀ k, k ≤ n → transition (x k) (x (k+1)) = true
  stable : ∀ k, k < n → stableAR (x (k+1)) (x (k+2)) = true
  legal : ∀ k, k < n → retire (x (k+1)) m id = true →
    tally x (fun s => retire s m id) k < tally x (fun s => issue s m id) k

variable {x : Nat → State} {n : Nat} {α : Type}

theorem Run.prefix (r : Run x m id n) {k : Nat} (le : k ≤ n) : Run x m id k :=
  ⟨r.reset, fun j h => r.up j (by omega), fun j h => r.step j (by omega),
   fun j h => r.stable j (by omega), fun j h => r.legal j (by omega)⟩

/-- Observer driven only by AR and RLAST handshakes. Tags may be the
acceptance cycle itself, so repeated addresses remain distinguishable.
R has no request sequence number. Attribute the kth response to the kth
accepted request, checking below that it exists and is the unique live one. -/
structure Log (α : Type) where
  accepted : List α
  completed : List α
  responses : List Nat

def observe (tag : Nat → State → α) (x : Nat → State) (m : Bool) (id : BitVec 3) :
    Nat → Log α
  | 0 => ⟨[], [], []⟩
  | k+1 =>
    let l := observe tag x m id k
    let s := x (k+1)
    let input := if issue s m id then some (tag (k+1) s) else none
    let last := retire s m id
    ⟨l.accepted ++ input.toList,
     l.completed ++ (if last then l.accepted[l.responses.length]?.toList else []),
     l.responses ++ (if last then [k+1] else [])⟩

theorem counts (tag : Nat → State → α) (x : Nat → State) (m : Bool) (id : BitVec 3) (n : Nat) :
    let l := observe tag x m id n
    l.accepted.length = tally x (fun s => issue s m id) n ∧
    l.responses.length = tally x (fun s => retire s m id) n := by
  induction n with
  | zero => exact ⟨rfl, rfl⟩
  | succ k ih =>
    cases hi : issue (x (k+1)) m id <;> cases hr : retire (x (k+1)) m id <;>
      simp [observe, tally, hi, hr, ih.1, ih.2]

private theorem live (tag : Nat → State → α) (r : Run x m id (n+1))
    {slot : Option α}
    (count : (observe tag x m id n).completed.length = (observe tag x m id n).responses.length)
    (hist : History (observe tag x m id n).accepted (observe tag x m id n).completed
      slot (occupied (x (n+1)) m id))
    (last : retire (x (n+1)) m id = true) : occupied (x (n+1)) m id = true := by
  have pos := r.legal n (by omega) last
  obtain ⟨split, busy⟩ := conservation hist
  obtain ⟨ar, resp⟩ := counts tag x m id n
  rw [← resp, ← ar, split, List.length_append, count] at pos
  rw [busy]
  cases slot <;> simp_all

theorem refines (tag : Nat → State → α) (r : Run x m id n) :
    let l := observe tag x m id n
    validAR (x (n+1)) = true ∧ l.completed.length = l.responses.length ∧
      ∃ slot, History l.accepted l.completed slot (occupied (x (n+1)) m id) := by
  induction n with
  | zero =>
    obtain ⟨inv, empty⟩ := release (r.step 0 (by decide)) r.reset (r.up 0 (by decide)) m id
    exact ⟨inv, rfl, none, empty.symm ▸ History.reset⟩
  | succ k ih =>
    obtain ⟨inv, count, slot, hist⟩ := ih (r.prefix (Nat.le_succ k))
    obtain ⟨nextInv, blocked, update⟩ := advance (r.step (k+1) (by omega))
      (r.up k (by omega)) (r.up (k+1) (by omega)) inv (r.stable k (by omega)) m id
    have legal := live tag r count hist
    let l := observe tag x m id k
    have lookup : l.accepted[l.responses.length]? = slot := by
      rw [← count, (conservation hist).1, List.getElem?_append_right (by omega)]
      cases slot <;> simp
    let input := if issue (x (k+1)) m id then some (tag (k+1) (x (k+1))) else none
    have b : occupied (x (k+1)) m id = true → input = none :=
      fun h => by simp [input, blocked h]
    have eq : input.isSome = issue (x (k+1)) m id := by simp [input]; split <;> simp_all
    rw [← eq] at update
    have h := History.step hist b update legal
    have len : retire (x (k+1)) m id = true → slot.toList.length = 1 := by
      intro hr
      have full := (conservation hist).2.symm.trans (legal hr)
      cases slot <;> simp_all
    dsimp only [l] at lookup
    simp only [observe, lookup]
    refine ⟨nextInv, ?_, _, h⟩
    cases hr : retire (x (k+1)) m id
    · simp [count]
    · simp [count, len hr]

/-- Across any finite prefix, the completed tags are exactly the ordered
prefix selected by the number of observed RLAST transfers. The suffix
has length zero or one and agrees with the physical scoreboard. -/
theorem transaction_order (tag : Nat → State → α) (r : Run x m id n) :
    let l := observe tag x m id n
    l.completed = l.accepted.take l.responses.length ∧
    l.completed.length = l.responses.length ∧
    ∃ slot : Option α, l.accepted = l.completed ++ slot.toList ∧
      occupied (x (n+1)) m id = slot.isSome := by
  obtain ⟨_, count, slot, hist⟩ := refines tag r
  obtain ⟨split, busy⟩ := conservation hist
  refine ⟨?_, count, slot, split, busy⟩
  rw [← count, split, List.take_left]

/-- Before a completing beat there is exactly one unmatched request,
and simultaneous reuse of this ID is impossible. -/
theorem unique_pending (tag : Nat → State → α) (r : Run x m id (n+1))
    (last : retire (x (n+1)) m id = true) :
    let l := observe tag x m id n
    issue (x (n+1)) m id = false ∧
      ∃ a, l.accepted = l.completed ++ [a] ∧ l.accepted[l.responses.length]? = some a := by
  obtain ⟨inv, count, slot, hist⟩ := refines tag (r.prefix (Nat.le_succ n))
  have busy := live tag r count hist last
  have blocked := (advance (r.step (n+1) (by omega)) (r.up n (by omega))
    (r.up (n+1) (by omega)) inv (r.stable n (by omega)) m id).2.1 busy
  obtain ⟨split, full⟩ := conservation hist
  cases slot with
  | none => simp [busy] at full
  | some a =>
    refine ⟨blocked, a, split, ?_⟩
    rw [← count, split, List.getElem?_append_right (by omega)]
    simp

/-- A statement directly about the two interface counts, independent
of the observer's tagging or pairing convention. -/
theorem balance (r : Run x m id n) :
    tally x (fun s => issue s m id) n =
      tally x (fun s => retire s m id) n + (if occupied (x (n+1)) m id then 1 else 0) := by
  obtain ⟨_, count, slot, split, busy⟩ := transaction_order (fun k _ => k) r
  obtain ⟨ar, resp⟩ := counts (fun k _ => k) x m id n
  rw [← ar, ← resp, split, List.length_append, count, busy]
  cases slot <;> rfl

/-- Pure interface ordering, independent of tag attribution. Index k
denotes sample k+1. The intervening completion is strictly earlier than
reuse, even if the two requests go to different slaves. -/
theorem serialized (r : Run x m id n) {a b : Nat} (ab : a < b) (bn : b < n)
    (first : issue (x (a+1)) m id = true) (second : issue (x (b+1)) m id = true) :
    ∃ j, a < j ∧ j < b ∧ retire (x (j+1)) m id = true := by
  have localStep := fun k (hk : k < n) =>
    advance (r.step (k+1) hk) (r.up k (by omega)) (r.up (k+1) hk)
      (refines (fun i _ => i) (r.prefix (Nat.le_of_lt hk))).1 (r.stable k hk) m id
  refine Classical.byContradiction fun missing => ?_
  have held : ∀ k, a < k → k ≤ b → occupied (x (k+1)) m id = true := by
    intro k
    induction k with
    | zero => omega
    | succ j ih =>
      intro lo hi
      rw [(localStep j (by omega)).2.2]
      by_cases same : a = j
      · subst j
        simp [first]
      · have noLast : retire (x (j+1)) m id ≠ true :=
          fun h => missing ⟨j, by omega, by omega, h⟩
        simp [ih (by omega) (by omega), noLast]
  have blocked := (localStep b bn).2.1 (held b ab (by omega))
  simp [second] at blocked

#print axioms serialized
#print axioms balance
#print axioms transaction_order
#print axioms unique_pending
end
end Nic400.RTL
