import YosysLean.Pipeline

/-! A ghost register per stage. No ID is stored in the design. An input's
acceptance cycle identifies it even when every payload is identical. -/
namespace YosysLean.Pipeline.Ghost
open YosysLean.Fifo (history grows)
variable {α : Type}

def mark (p : Packet α) (id : Nat) : Packet Nat := ⟨p.valid,id⟩

def slot (input : Nat → Nat) (stop : Nat → Bool) : Nat → Nat
  | 0 => 0
  | k+1 => if stop k then slot input stop k else input k

/-- Invalid slots have no observable ID. A kill removes the candidate
via the RTL valid bit, including when the old word was blocked. -/
structure Path (α : Type) where
  out : Nat → Packet α
  tag : Nat → Nat
  held : Nat → List Nat
  lost : Nat → List Nat
  pending : Nat → List α
  canceled : Nat → List α

def stage (cell enter : Nat → Packet α) (stop kill : Nat → Bool)
    (input : Nat → Nat) : Path α :=
  let id := slot input stop
  { out := fun k => send (cell k) (stop k)
    tag := id
    held := fun k => words (mark (cell k) (id k))
    lost := fun k => cancel (mark (cell k) (id k)) (mark (enter k) (input k)) (stop k) (kill k)
    pending := fun k => words (cell k)
    canceled := fun k => cancel (cell k) (enter k) (stop k) (kill k) }

def join (p q : Path α) : Path α :=
  { q with held := fun k => q.held k ++ p.held k
           lost := fun k => p.lost k ++ q.lost k
           pending := fun k => q.pending k ++ p.pending k
           canceled := fun k => p.canceled k ++ q.canceled k }

def ids (p : Nat → Packet α) (tag : Nat → Nat) (k : Nat) := words (mark (p k) (tag k))
def Path.sent (p : Path α) := ids p.out p.tag

def Matches (value : Nat → α) (p : Nat → Packet α) (tag : Nat → Nat) :=
  ∀ k, (p k).valid = true → value (tag k) = (p k).data

structure Tracks (value : Nat → α) (enter : Nat → Packet α) (input : Nat → Nat)
    (p : Path α) (fair : Prop) : Prop where
  data : Matches value p.out p.tag
  held : ∀ k, (p.held k).map value = p.pending k
  lost : ∀ k, (p.lost k).map value = p.canceled k
  empty : p.held 0 = []
  move : ∀ k, Account (p.held k ++ ids enter input k) (p.sent k ++ p.held (k+1)) (p.lost k)
  live : fair → Resolves (ids enter input) p.sent p.lost

variable {value : Nat → α} {cell enter : Nat → Packet α} {input : Nat → Nat}
  {stop kill : Nat → Bool} {fair : Prop} {p q : Path α}

theorem erase {a : Packet α} {i : Nat} (h : a.valid = true → value i = a.data) :
    (words (mark a i)).map value = words a := by
  cases v : a.valid <;> simp [words,mark,v,h]

theorem track (incoming : Matches value enter input)
    (initial : (cell 0).valid = false)
    (step : ∀ k, Link (cell k) (enter k) (cell (k+1)) (stop k) (kill k))
    (release : fair → Fair cell stop) :
    Tracks value enter input (stage cell enter stop kill input) fair := by
  let tag := slot input stop
  have same : Matches value cell tag := by
    intro k
    induction k with
    | zero => simp [initial]
    | succ k ih =>
      obtain ⟨_,v,d⟩ := step k
      intro ok
      rw [d ok]
      cases st : stop k <;> simp [st,tag,slot] at v ⊢
      · exact incoming k (by simp_all)
      · exact ih (by simp_all)
  have lift : ∀ k, Link (mark (cell k) (tag k)) (mark (enter k) (input k))
      (mark (cell (k+1)) (tag (k+1))) (stop k) (kill k) := by
    intro k
    refine ⟨(step k).1,(step k).2.1,?_⟩
    cases st : stop k <;> simp [mark,tag,slot,st]
  constructor
  · intro k valid
    exact same k (Bool.and_eq_true_iff.mp valid).1
  · exact fun k => erase (same k)
  · intro k
    change (cancel (mark (cell k) (tag k)) (mark (enter k) (input k)) (stop k) (kill k)).map value =
      cancel (cell k) (enter k) (stop k) (kill k)
    cases st : stop k <;> cases kl : kill k <;> simp [cancel,candidate,erase (same k),erase (incoming k)]
  · simp [stage,words,mark,initial]
  · exact fun k => account (lift k)
  · exact fun h => YosysLean.Pipeline.resolve lift (release h)

theorem Tracks.joined (a : Tracks value enter input p fair)
    (b : Tracks value p.out p.tag q fair) : Tracks value enter input (join p q) fair :=
  ⟨b.data,fun k => by simp [join,a.held,b.held],fun k => by simp [join,a.lost,b.lost],
   by simp [join,a.empty,b.empty],fun k => Account.chain (a.move k) (b.move k),
   fun h => Resolves.trans (a.live h) (b.live h)⟩

/-- Exactly one copy of a fresh ID is introduced on its acceptance edge. -/
theorem fresh (enter : Nat → Packet α) (i n : Nat) :
    (history (ids enter id) n).count i =
      if i < n ∧ (enter i).valid = true then 1 else 0 := by
  induction n with
  | zero => simp [history]
  | succ k ih =>
    rw [history,List.count_append,ih]
    by_cases eq : k = i
    · subst k
      cases v : (enter i).valid <;> simp [ids,words,mark,v]
    · have h : i < k+1 ↔ i < k := by omega
      cases v : (enter k).valid <;> simp [ids,words,mark,v,h,eq]

def Path.finished (p : Path α) (i n : Nat) :=
  (history p.sent n).count i + (history p.lost n).count i

theorem Tracks.balance (a : Tracks value enter id p fair) (n : Nat) :
    Account (history (ids enter id) n) (history p.sent n ++ p.held n) (history p.lost n) :=
  Account.trace a.empty a.move n

theorem Tracks.partition (a : Tracks value enter id p fair) (i n : Nat) :
    p.finished i n + (p.held n).count i =
      if i < n ∧ (enter i).valid = true then 1 else 0 := by
  have h := (a.balance n).payloads.count_eq i
  rw [fresh,List.count_append,List.count_append] at h
  unfold Path.finished
  omega

theorem Tracks.once (a : Tracks value enter id p fair) (f : fair)
    (i : Nat) (accepted : (enter i).valid = true) :
    ∃ b, i < b ∧ ∀ n, b ≤ n → p.finished i n = 1 ∧ (p.held n).count i = 0 := by
  obtain ⟨j,le,endp⟩ := a.live f i i (by simp [ids,mark,words,accepted])
  refine ⟨j+1,by omega,?_⟩
  intro n hn
  have seen (ev : Nat → List Nat) (h : i ∈ ev j) : 0 < (history ev n).count i := by
    apply List.count_pos_iff.mpr
    apply (grows ev hn).subset
    rw [history]
    exact List.mem_append_right _ h
  have pos : 0 < p.finished i n := by
    unfold Path.finished
    rcases endp with out | lost
    · exact Nat.add_pos_left (seen _ out) _
    · exact Nat.add_pos_right _ (seen _ lost)
  have h := a.partition i n
  simp [show i < n by omega,accepted] at h
  omega

end YosysLean.Pipeline.Ghost
