import YosysLean
namespace Canon
#yosys_import "canon.smt2"

theorem input (s : State) : n_a s = s.v0 := rfl

theorem correct (s : State) :
    n_y s = if (n_a s).extractLsb' 23 8 == 255 &&
        (n_a s).extractLsb' 0 23 != 0 then 0x7fc00000 else n_a s := by
  simp only [n_y, n_a, v4, v3, v2, v1, YosysLean.equalBits]
  bv_decide
#print axioms correct
end Canon
