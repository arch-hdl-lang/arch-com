import YosysLean

namespace Counter
#yosys_import "counter.smt2"

theorem init (s : State) : s_i s ↔ n_count s = 0 := by
  simp [s_i, n_count, YosysLean.equalBits]

theorem step (s t : State) : s_t s t ↔
    n_count t = (bif n_en s then n_count s + 1 else n_count s) := by
  simp only [s_t, v4, v3, n_count, n_en, YosysLean.equalBits]
  rw [beq_iff_eq, eq_comm]
  rfl
#print axioms step
end Counter
