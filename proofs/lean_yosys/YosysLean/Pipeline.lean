import YosysLean.Fifo

namespace YosysLean.Pipeline
open YosysLean.Fifo (history)
variable {α : Type}

/-- Survivors retain their order. Every missing occurrence is accounted for
by a canceled value. Cancellations can occur out of transaction order. -/
structure Account (source live canceled : List α) : Prop where
  ordered : live.Sublist source
  payloads : source.Perm (live ++ canceled)

namespace Account
variable {a b c d e : List α}

theorem count (h : Account a b c) : a.length = b.length + c.length := by
  simpa using h.payloads.length_eq

theorem exact_of_empty (h : Account a b []) : a = b :=
  (h.ordered.eq_of_length (by simpa using h.count.symm)).symm

theorem left (h : Account a b c) (xs : List α) : Account (xs ++ a) (xs ++ b) c :=
  ⟨h.ordered.append_left xs, by simpa using h.payloads.append_left xs⟩

theorem right (h : Account a b c) (xs : List α) : Account (a ++ xs) (b ++ xs) c := by
  refine ⟨h.ordered.append_right xs, (h.payloads.append_right xs).trans ?_⟩
  simp only [List.append_assoc]
  exact List.Perm.append_left b List.perm_append_comm

theorem compose (h : Account a b c) (g : Account b d e) : Account a d (c ++ e) := by
  refine ⟨g.ordered.trans h.ordered, h.payloads.trans ((g.payloads.append_right c).trans ?_)⟩
  rw [List.append_assoc]
  exact List.Perm.append_left d List.perm_append_comm

/-- Append a downstream stage. Pending packets are listed oldest first. -/
theorem chain {old arriving sent kept lost downstream retired next killed : List α}
    (up : Account (old ++ arriving) (sent ++ kept) lost)
    (down : Account (downstream ++ sent) (retired ++ next) killed) :
    Account ((downstream ++ old) ++ arriving) (retired ++ (next ++ kept)) (lost ++ killed) := by
  rw [List.append_assoc downstream]
  apply (up.left downstream).compose
  simpa only [List.append_assoc] using down.right kept

theorem trace {pending accepted retired killed : Nat → List α}
    (initial : pending 0 = [])
    (step : ∀ k, Account (pending k ++ accepted k) (retired k ++ pending (k+1)) (killed k))
    (n : Nat) : Account (history accepted n) (history retired n ++ pending n) (history killed n) := by
  induction n with
  | zero => simp [history,initial]; exact ⟨List.Sublist.refl _,List.Perm.refl _⟩
  | succ k ih =>
    rw [history,history,history]
    apply (ih.right (accepted k)).compose
    simpa only [List.append_assoc] using (step k).left (history retired k)
end Account

structure Packet (α : Type) where
  valid : Bool
  data : α

def words (p : Packet α) : List α := if p.valid then [p.data] else []
def send (p : Packet α) (stall : Bool) : Packet α := ⟨p.valid && !stall,p.data⟩
def candidate (old input : Packet α) (stall : Bool) := bif stall then old else input
def cancel (old input : Packet α) (stall flush : Bool) : List α :=
  if flush then words (candidate old input stall) else []

/-- A flush invalidates the would-be next occupant. A blocked stage must
receive a bubble from upstream, even on a flush. -/
def Link (old input next : Packet α) (stall flush : Bool) : Prop :=
  (stall = true → input.valid = false) ∧
  next.valid = ((bif stall then old.valid else input.valid) && !flush) ∧
  (next.valid = true → next.data = (bif stall then old.data else input.data))

theorem account {old input next : Packet α} {stall flush : Bool}
    (h : Link old input next stall flush) :
    Account (words old ++ words input) (words (send old stall) ++ words next)
      (cancel old input stall flush) := by
  have split : words old ++ words input =
      words (send old stall) ++ words (candidate old input stall) := by
    cases stall <;> simp [candidate,send,words,h.1]
  rw [split]
  apply Account.left
  obtain ⟨_,v,d⟩ := h
  cases flush with
  | true =>
    simp [cancel,words,v]
    exact ⟨List.nil_sublist _,List.Perm.refl _⟩
  | false =>
    have same : words (candidate old input stall) = words next := by
      cases stall <;> simp [words,candidate] at v d ⊢ <;> cases hv : next.valid <;> simp_all [words]
    rw [same]
    simp [cancel]
    exact ⟨List.Sublist.refl _,by simp⟩

variable {a b c : Nat → List α}

/-- An arbitrary finite prefix is eventually delivered, including repeated words. -/
def Flows (arrival departure : Nat → List α) : Prop :=
  ∀ n, ∃ j, n ≤ j ∧ history arrival n <+: history departure j

theorem Flows.trans (ab : Flows a b) (bc : Flows b c) : Flows a c := by
  intro n
  obtain ⟨i,h,p⟩ := ab n
  obtain ⟨j,g,q⟩ := bc i
  exact ⟨j,Nat.le_trans h g,p.trans q⟩

def Fair (cell : Nat → Packet α) (stall : Nat → Bool) : Prop :=
  ∀ i, (cell i).valid = true → ∃ j, i ≤ j ∧ stall j = false

variable {cell enter : Nat → Packet α} {stall kill : Nat → Bool}

theorem flow (initial : (cell 0).valid = false)
    (step : ∀ k, Link (cell k) (enter k) (cell (k+1)) (stall k) (kill k))
    (safe : ∀ k, cancel (cell k) (enter k) (stall k) (kill k) = [])
    (fair : Fair cell stall) :
    Flows (fun k => words (enter k)) (fun k => words (send (cell k) (stall k))) := by
  apply Fifo.delivery (pending := fun k => words (cell k)) (fun k => stall k = false)
  · apply Fifo.ordered
    · simp [words, initial]
    · intro k
      have h := account (step k)
      rw [safe k] at h
      exact h.exact_of_empty.symm
  · intro i h
    apply fair i
    simpa [words] using h
  · intro i h ready
    simpa [send, ready] using h

end YosysLean.Pipeline

namespace YosysLean.Pipeline
variable {w : Nat} {phase : Nat → BitVec w} {guard : BitVec w → Nat → Bool}

/-- A pending phase must eventually see its own guard. Other phases need
not be ready at the same time. Zero denotes idle. -/
def FairWait (phase : Nat → BitVec w) (guard : BitVec w → Nat → Bool) : Prop :=
  ∀ i, phase i ≠ 0 → ∃ j, i ≤ j ∧ guard (phase i) j = true

def WaitStep (phase : Nat → BitVec w) (guard : BitVec w → Nat → Bool) : Prop :=
  ∀ i, phase i ≠ 0 →
    (guard (phase i) i = false → phase (i+1) = phase i) ∧
    (guard (phase i) i = true → phase (i+1) = 0 ∨ phase i < phase (i+1))

theorem stays (step : WaitStep phase guard) (i : Nat) (active : phase i ≠ 0)
    (never : ∀ j, i ≤ j → guard (phase i) j = false) (j : Nat) (le : i ≤ j) :
    phase j = phase i := by
  induction le with
  | refl => rfl
  | @step k hk ih =>
    exact ((step k (ih ▸ active : phase k ≠ 0)).1 (by rw [ih]; exact never k hk)).trans ih

/-- Progress consumes the finite remaining phase range, not a time budget. -/
theorem wait_idle (step : WaitStep phase guard) (fair : FairWait phase guard)
    (i : Nat) : ∃ j, i ≤ j ∧ phase j = 0 := by
  suffices ∀ fuel k, (phase k).toNat + fuel ≥ 2^w → ∃ j, k ≤ j ∧ phase j = 0 from
    this (2^w) i (by omega)
  intro fuel
  induction fuel with
  | zero =>
    intro k h
    have := (phase k).isLt
    omega
  | succ f ih =>
    intro k bound
    by_cases idle : phase k = 0
    · exact ⟨k,Nat.le_refl _,idle⟩
    obtain ⟨m,km,ok⟩ := fair k idle
    have advance : ∃ j, k ≤ j ∧ (phase j = 0 ∨ phase k < phase j) := by
      suffices ∀ n, k ≤ n → phase n = phase k ∨
          ∃ j, k ≤ j ∧ (phase j = 0 ∨ phase k < phase j) by
        rcases this m km with same | moved
        · refine ⟨m+1,by omega,?_⟩
          rw [← same]
          exact (step m (by rwa [same])).2 (by rwa [same])
        · exact moved
      intro n le
      induction le with
      | refl => exact .inl rfl
      | @step n kn prev =>
        rcases prev with same | moved
        · have h := step n (by rwa [same])
          cases g : guard (phase n) n with
          | false => exact .inl ((h.1 g).trans same)
          | true => exact .inr ⟨n+1,Nat.le.step kn,by rw [← same]; exact h.2 g⟩
        · exact .inr moved
    obtain ⟨j,kj,done | larger⟩ := advance
    · exact ⟨j,kj,done⟩
    · change (phase k).toNat < (phase j).toNat at larger
      obtain ⟨l,jl,h⟩ := ih j (by omega)
      exact ⟨l,by omega,h⟩
end YosysLean.Pipeline

namespace YosysLean.Pipeline

/-- Once the local machine finishes, downstream backpressure prevents
it from starting again until the two stages can transfer together. -/
theorem unblock {busy downstream : Nat → Bool}
    (finish : ∀ i, ∃ j, i ≤ j ∧ busy j = false)
    (drain : ∀ i, ∃ j, i ≤ j ∧ downstream j = false)
    (hold : ∀ i, busy i = false → downstream i = true → busy (i+1) = false)
    (i : Nat) : ∃ j, i ≤ j ∧ (busy j || downstream j) = false := by
  obtain ⟨a,ia,idle⟩ := finish i
  obtain ⟨b,ab,free⟩ := drain a
  suffices ∀ k, a ≤ k → busy k = false ∨
      ∃ j, i ≤ j ∧ (busy j || downstream j) = false by
    rcases this b ab with h | done
    · exact ⟨b, Nat.le_trans ia ab, by simp [h, free]⟩
    · exact done
  intro k le
  induction le with
  | refl => exact .inl idle
  | @step k ak ih =>
    rcases ih with h | done
    · cases d : downstream k with
      | false => exact .inr ⟨k, Nat.le_trans ia ak, by simp [h,d]⟩
      | true => exact .inl (hold k h d)
    · exact .inr done
end YosysLean.Pipeline

namespace YosysLean.Pipeline
variable {α : Type} {a b c d e : Nat → List α}

/-- Track an arrival through a stage even if later words are flushed. -/
def Resolves (arrival departure canceled : Nat → List α) : Prop :=
  ∀ i w, w ∈ arrival i → ∃ j, i ≤ j ∧ (w ∈ departure j ∨ w ∈ canceled j)

theorem Resolves.trans (ab : Resolves a b d) (bc : Resolves b c e) :
    Resolves a c (fun k => d k ++ e k) := by
  intro i w h
  obtain ⟨j,ij,out | lost⟩ := ab i w h
  · obtain ⟨k,jk,done⟩ := bc j w out
    exact ⟨k,Nat.le_trans ij jk,done.imp_right (fun g => List.mem_append_right _ g)⟩
  · exact ⟨j,ij,.inr (List.mem_append_left _ lost)⟩

variable {cell enter : Nat → Packet α} {stall kill : Nat → Bool}

theorem resolve (step : ∀ k, Link (cell k) (enter k) (cell (k+1)) (stall k) (kill k))
    (fair : Fair cell stall) :
    Resolves (fun k => words (enter k)) (fun k => words (send (cell k) (stall k)))
      (fun k => cancel (cell k) (enter k) (stall k) (kill k)) := by
  intro i w arrival
  let done := fun k => w ∈ words (send (cell k) (stall k)) ∨
    w ∈ cancel (cell k) (enter k) (stall k) (kill k)
  change ∃ j, i ≤ j ∧ done j
  apply Classical.byContradiction
  intro never
  have keep (k) (le : i ≤ k) (h : w ∈ words (cell k) ++ words (enter k)) :
      w ∈ words (cell (k+1)) := by
    have g := (account (step k)).payloads.mem_iff.mp h
    simp only [List.mem_append] at g
    rcases g with (out | saved) | lost
    · exact False.elim (never ⟨k,le,.inl out⟩)
    · exact saved
    · exact False.elim (never ⟨k,le,.inr lost⟩)
  have held : ∀ k, i+1 ≤ k → w ∈ words (cell k) := by
    intro k le
    induction le with
    | refl =>
      obtain ⟨blocked,v,d⟩ := step i
      cases st : stall i with
      | true => simp [words,blocked st] at arrival
      | false =>
        cases kl : kill i with
        | true => exact False.elim (never ⟨i,Nat.le_refl _,.inr (by simpa [cancel,candidate,st,kl] using arrival)⟩)
        | false =>
          simp [words] at arrival
          simp [st,kl,arrival.1] at v
          simp [words,v,d v,st,arrival.2]
    | @step k hk ih => exact keep k (Nat.le_trans (Nat.le_succ i) hk) (List.mem_append_left _ ih)
  have valid : (cell (i+1)).valid = true := by
    apply Classical.byContradiction
    intro bad
    have h := held (i+1) (Nat.le_refl _)
    simp [words,bad] at h
  obtain ⟨j,le,free⟩ := fair _ valid
  exact never ⟨j,by omega,.inl (by simpa [send,free] using held j le)⟩
end YosysLean.Pipeline
