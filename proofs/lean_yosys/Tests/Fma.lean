import YosysLean

namespace Fma
#yosys_import "Fma.smt2"

-- The 32 input bits are split into a fraction, eight Bool fields and a sign.
-- Prove the high and low slices are reassembled in the intended order.
theorem input_a (s : State) :
    n_a s = s.v58 ++ (BitVec.ofBool s.v8 ++ (BitVec.ofBool s.v7 ++
      (BitVec.ofBool s.v6 ++ (BitVec.ofBool s.v5 ++ (BitVec.ofBool s.v4 ++
      (BitVec.ofBool s.v3 ++ (BitVec.ofBool s.v2 ++ (BitVec.ofBool s.v1 ++ s.v0)))))))) := by
  simp only [n_a]
  bv_decide
#print axioms input_a
end Fma
