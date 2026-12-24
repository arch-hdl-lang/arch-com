import YosysLean.Ghost

namespace GhostRegression
open YosysLean.Pipeline
open YosysLean.Fifo (history)

-- Every transaction has payload 7. ID 0 retires on the edge that cancels
-- incoming ID 1. ID 2 is held under backpressure, then flushed. ID 5 retires.
def input (k : Nat) : Packet Nat := ⟨k ≤ 2 || k == 5, 7⟩
def cell (k : Nat) : Packet Nat := ⟨[1,3,4,6].contains k, 7⟩
def stop (k : Nat) := k == 3 || k == 4
def kill (k : Nat) := k == 1 || k == 4
def path := Ghost.stage cell input stop kill id

example : ∀ k : Fin 7, Link (cell k) (input k) (cell (k.val+1)) (stop k) (kill k) := by
  unfold Link
  decide

example : history (Ghost.ids input id) 7 = [0,1,2,5] := by decide
example : history path.sent 7 = [0,5] := by decide
example : history path.lost 7 = [1,2] := by decide
example : path.held 4 = [2] ∧ path.held 5 = [] := by decide

-- Reusing the first ID preserves payload traces but violates per-ID accounting.
def aliasPath := Ghost.stage cell input stop kill (fun _ => 0)
example : aliasPath.finished 0 7 = 4 ∧ aliasPath.finished 1 7 = 0 := by decide
end GhostRegression
