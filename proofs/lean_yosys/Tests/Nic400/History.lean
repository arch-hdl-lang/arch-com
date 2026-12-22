import Std

namespace Nic400

/-- A single (master, ID) between resets. Tags can include the address,
destination and a sequence number. The slot tracks the accepted request.
A legal slave retires only the outstanding request on an RLAST handshake. -/
inductive History {α : Type} : List α → List α → Option α → Bool → Prop where
  | reset : History [] [] none false
  | step {accepted completed : List α} {slot issue : Option α} {busy retire next : Bool}
      (prev : History accepted completed slot busy)
      -- The two local guarantees checked in Protocol.runSameID.
      (blocked : busy = true → issue = none)
      (update : next = (issue.isSome || (busy && !retire)))
      -- Environment premise. Completion is attributed to the occupied slot.
      (legal : retire = true → busy = true) :
      History (accepted ++ issue.toList)
        (completed ++ if retire then slot.toList else [])
        (issue.or (if retire then none else slot)) next

/-- Every finite prefix, including arbitrarily many stalls and ID reuses. -/
theorem conservation {α : Type} {accepted completed : List α} {slot : Option α}
    {busy : Bool} (h : History accepted completed slot busy) :
    accepted = completed ++ slot.toList ∧ busy = slot.isSome := by
  induction h with
  | reset => simp
  | @step accepted completed slot issue busy retire next prev blocked update legal ih =>
    obtain ⟨rfl, rfl⟩ := ih
    cases slot <;> cases issue <;> cases retire <;> simp_all [Option.or]

#print axioms conservation
end Nic400
