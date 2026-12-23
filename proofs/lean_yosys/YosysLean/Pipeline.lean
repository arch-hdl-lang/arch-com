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
