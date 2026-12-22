import YosysLean
open YosysLean.FP32

#guard fma 1757991 1599019219 1601566501 == 1601566501
#guard fma 0x3f800001 0x3f7ffffe 0xbf800000 == 0xa8800000
#guard fma 1 0x3f000000 0 == 0
#guard fma 3 0x3f000000 0 == 2
#guard fma 0x007fffff 0x3f800000 1 == 0x00800000
#guard fma 0x7f7fffff 0x40000000 0xff7fffff == 0x7f7fffff
#guard fma 0x80000000 0x3f800000 0x80000000 == 0x80000000
#guard fma 0xff800000 0x40000000 0x7f800000 == 0x7fc00000
#guard fma 0x7f800000 0 0 == 0x7fc00000
#guard fma 0x7f7fffff 0x40000000 0 == 0x7f800000

private def edge : List Word := [0,0x80000000,1,0x807fffff,0x00800000,0x3f000000,
  0xbf800000,0x3f800001,0x7f7fffff,0xff7fffff,0x7f800000,0xff800000,0x7fc00001]

private def fp (x : Word) := s!"((_ to_fp 8 24) (_ bv{x.toNat} 32))"

private def next (x : Word) := x * 1664525 + 1013904223

-- Compare a deterministic corpus with the solver's own binary32 fma.
def main : IO Unit := do
  let mut cases := #[]
  for a in edge do
    for b in edge do
      for c in edge do
        cases := cases.push (a,b,c)
  let mut seed : Word := 0xc0ffee
  for _ in [:2048] do
    cases := cases.push (seed, next seed, next (next seed))
    seed := next (next (next seed))
  for (name,m) in [("RNE",Mode.rne),("RNA",.rna),("RTZ",.rtz),("RTP",.rtp),("RTN",.rtn)] do
    let mut script := "(set-logic QF_FPBV)\n"
    for (a,b,c) in cases do
      let expected := fmaWith m a b c
      script := script ++ s!"(simplify (= (fp.fma {name} {fp a} {fp b} {fp c}) {fp expected}))\n"
    let res ← IO.Process.output {cmd := "z3", args := #["-in","-T:45"]} (some script)
    let lines := res.stdout.trimAscii.toString.splitOn "\n"
    unless res.exitCode == 0 && lines.length == cases.size do
      throw (IO.userError s!"invalid solver response {res.stderr} {res.stdout.take 200}")
    for result in lines, (a,b,c) in cases do
      unless result == "true" do throw (IO.userError s!"{a} {b} {c}: {result}")
    IO.println s!"{cases.size} FP32 {name} fma comparisons passed"
