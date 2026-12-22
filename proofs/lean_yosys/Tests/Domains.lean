import Lean

-- These pinned exports put each top-level assertion on a line starting
-- with "(assert" and put the disagreement last. Only the optional Z3
-- non-vacuity check relies on this convention. Import uses BSmtLib.
def main : IO Unit := do
  for (file,count) in [("Normalizer",3), ("special.miter",2), ("zero_product.miter",5),
      ("low",6), ("mid",6), ("normal",5), ("normal_low",5),
      ("symbolic_low_qfbv",6), ("symbolic_refined_eager_v2",6)] do
    let input ← IO.FS.readFile s!"Tests/Queries/{file}.smt2"
    let parts := input.splitOn "\n(assert\n"
    unless parts.length == count + 1 do
      throw (IO.userError s!"unexpected assertion layout in {file}")
    let domain := "\n(assert\n".intercalate parts.dropLast ++ "\n(check-sat)\n"
    let result ← IO.Process.output {cmd := "z3", args := #["-in","-T:10"]} (some domain)
    unless result.exitCode == 0 && result.stdout == "sat\n" do
      throw (IO.userError s!"{file}: {result.stdout}{result.stderr}")
    IO.println s!"{file}: domain SAT"
  -- The floating-point exports put their one-line disagreement first.
  for name in ["double_equal_magnitudes", "nan_a", "one_point_five",
               "unit_equal_exponents", "unit_gap24", "zero_product"] do
    for mode in ["direct", "yosys"] do
      let file := s!"Tests/FPBV/{name}-{mode}.smt2"
      let lines := (← IO.FS.readFile file).splitOn "\n"
      let assertions := lines.filter (·.startsWith "(assert")
      let [goal, _] := assertions | throw (IO.userError s!"unexpected assertions in {file}")
      unless goal.startsWith "(assert (not (ite (fp.isNaN fr)" do
        throw (IO.userError s!"unexpected disagreement in {file}")
      let domain := "\n".intercalate (lines.erase goal)
      let res ← IO.Process.output {cmd := "z3", args := #["-in","-T:10"]} (some domain)
      unless res.exitCode == 0 && res.stdout == "sat\n" do
        throw (IO.userError s!"{file}: {res.stdout}{res.stderr}")
      IO.println s!"{file}: domain SAT"
