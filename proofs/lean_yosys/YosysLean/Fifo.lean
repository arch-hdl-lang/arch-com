import Std

/-! FIFO history theorems independent of the payload type and physical storage.
    Each sample contributes a list of accepted or delivered words. -/
namespace YosysLean.Fifo
variable {α : Type} {push pop pending : Nat → List α}

def history (events : Nat → List α) : Nat → List α
  | 0 => []
  | n+1 => history events n ++ events n

theorem grows (events : Nat → List α) {i j : Nat} (le : i ≤ j) :
    history events i <+: history events j := by
  induction le with
  | refl => exact List.prefix_refl _
  | step h ih => rw [history]; exact ih.trans (List.prefix_append _ _)

theorem ordered (empty : pending 0 = [])
    (move : ∀ k, pop k ++ pending (k+1) = pending k ++ push k) (n : Nat) :
    history push n = history pop n ++ pending n := by
  induction n with
  | zero => simp [history,empty]
  | succ k ih => simp only [history,ih,List.append_assoc,move k]

/-- One step of a queue held in indexed storage: an optional removal at
    the front and an optional addition at the back. -/
theorem shift {old new : Nat → α} {d e : Nat} {g p : Bool} {x y : α}
    (pos : g = true → d ≠ 0) (head : g = true → x = old 0)
    (size : e = d - g.toNat + p.toNat)
    (keep : ∀ i, i < d - g.toNat → new i = old (i + g.toNat))
    (add : p = true → new (d - g.toNat) = y) :
    (if g then [x] else []) ++ List.ofFn (fun i : Fin e => new i) =
      List.ofFn (fun i : Fin d => old i) ++ (if p then [y] else []) := by
  subst size
  have front : (if g then [x] else []) ++ List.ofFn (fun i : Fin (d - g.toNat) => new i) =
      List.ofFn (fun i : Fin d => old i) := by
    apply List.ext_getElem
    · cases g
      · simp
      · have := pos rfl; simp; omega
    intro i h1 h2
    cases g
    · simp at h1; simpa using keep i (by simpa using h1)
    · cases i with
      | zero => simpa using head rfl
      | succ i =>
        have b : i < d - 1 := by simp at h1; omega
        simpa using keep i (by simpa using b)
  have back : List.ofFn (fun i : Fin (d - g.toNat + p.toNat) => new i) =
      List.ofFn (fun i : Fin (d - g.toNat) => new i) ++ (if p then [y] else []) := by
    cases p
    · simp
    · apply List.ext_getElem
      · simp [-List.ofFn_succ]
      intro i h1 h2
      by_cases lt : i < d - g.toNat
      · simp [-List.ofFn_succ, lt]
      · have eq : i = d - g.toNat := by simp [-List.ofFn_succ] at h1; omega
        subst eq
        simpa [-List.ofFn_succ, List.getElem_append] using add rfl
  rw [back, ← List.append_assoc, front]

/-- Once a word is waiting, the sink must eventually offer readiness.
    If other words arrive meanwhile, they cannot delay the fixed prefix. -/
theorem delivery (ready : Nat → Prop)
    (order : ∀ n, history push n = history pop n ++ pending n)
    (fair : ∀ i, pending i ≠ [] → ∃ j, i ≤ j ∧ ready j)
    (service : ∀ i, pending i ≠ [] → ready i → pop i ≠ []) (n : Nat) :
    ∃ j, n ≤ j ∧ history push n <+: history pop j := by
  have lag (i : Nat) (le : n ≤ i) (h : (history pop i).length < (history push n).length) :
      pending i ≠ [] := by
    intro e
    have g := (grows push le).length_le
    rw [order i,e,List.append_nil] at g
    omega
  suffices ∀ m, m ≤ (history push n).length →
      ∃ i, n ≤ i ∧ m ≤ (history pop i).length by
    obtain ⟨i,le,len⟩ := this _ (Nat.le_refl _)
    refine ⟨i,le,List.prefix_of_prefix_length_le (grows push le) ?_ len⟩
    rw [order i]
    exact List.prefix_append _ _
  intro m
  induction m with
  | zero => exact fun _ => ⟨n,Nat.le_refl _,Nat.zero_le _⟩
  | succ m ih =>
    intro lt
    obtain ⟨i,ni,mi⟩ := ih (by omega)
    by_cases enough : m+1 ≤ (history pop i).length
    · exact ⟨i,ni,enough⟩
    obtain ⟨j,ij,r⟩ := fair i (lag i ni (by omega))
    by_cases done : m+1 ≤ (history pop j).length
    · exact ⟨j,by omega,done⟩
    have grew := (grows pop ij).length_le
    have pos := List.length_pos_iff.mpr (service j (lag j (by omega) (by omega)) r)
    refine ⟨j+1,by omega,?_⟩
    rw [history,List.length_append]
    omega
end YosysLean.Fifo
