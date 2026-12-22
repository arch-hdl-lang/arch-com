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
