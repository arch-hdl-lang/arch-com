import YosysLean
open YosysLean

#guard (parse "(assert false)".toUTF8).isOk == false
#guard (parse "(declare-sort |M_s| 0".toUTF8).isOk == false
#guard (parse "(declare-fun x () (Array Bool Bool))".toUTF8).isOk == false

namespace Invalid
/-- error: Bad_n y: unsupported operation or invalid operands: extract [4, 1] [4] -/
#guard_msgs in
#yosys_import "Invalid.smt2"
end Invalid

namespace Ops
#yosys_import "Ops.smt2"
#guard n_test ⟨true⟩
end Ops

namespace Memory
#yosys_import "Memory.smt2"

example (s t : State) (h : s_t s t) :
    n_read t = (bif s.v1 then 0x15 else n_read s) ∧
    ∀ a, a ≠ 10 → t.v0_0 a = s.v0_0 a := by
  simp only [s_t,equalMem_true,v0_1] at h
  unfold n_read
  rw [h]
  cases en : s.v1 <;> simp [muxBits,storeBits] <;>
    intro a ne <;> simp [Ne.symm ne]
end Memory

namespace InvalidStore
/-- error: Bad#0#1: invalid memory operation store -/
#guard_msgs in
#yosys_import "InvalidStore.smt2"
end InvalidStore

#guard (parse "(declare-const a (Array (_ BitVec 4) (_ BitVec 8)))".toUTF8 true).isOk == false
