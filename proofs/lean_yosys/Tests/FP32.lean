import YosysLean
abbrev Word := BitVec 32
def frac (a : Word) := a.extractLsb' 0 23
def sign (a : Word) := a.extractLsb' 31 1
def bit (a : Word) (i : Nat) := a.getLsbD i

-- The raw input accessors follow declaration order in each pinned Yosys file.
namespace AddFP
#yosys_import "add.smt2"
def pack (a b : Word) : State :=
  ⟨false,
   frac a, bit a 23, bit a 24, bit a 25, bit a 26, bit a 27, bit a 28, bit a 29, bit a 30,
   frac b, bit b 23, bit b 24, bit b 25, bit b 26, bit b 27, bit b 28, bit b 29, bit b 30,
   sign b, sign a⟩
end AddFP

namespace MulFP
#yosys_import "mul.smt2"
def pack (a b : Word) : State :=
  ⟨false,
   frac a, bit a 23, bit a 24, bit a 25, bit a 26, bit a 27, bit a 28, bit a 29, bit a 30,
   frac b, bit b 23, bit b 24, bit b 25, bit b 26, bit b 27, bit b 28, bit b 29, bit b 30,
   sign a, sign b⟩
end MulFP

namespace Fma
#yosys_import "Fma.smt2"
def pack (a b c : Word) : State :=
  ⟨false,
   frac a, bit a 23, bit a 24, bit a 25, bit a 26, bit a 27, bit a 28, bit a 29, bit a 30,
   frac b, bit b 23, bit b 24, bit b 25, bit b 26, bit b 27, bit b 28, bit b 29, bit b 30,
   frac c, bit c 23, bit c 24, bit c 25, bit c 26, bit c 27, bit c 28, bit c 29, bit c 30,
   sign c, sign a, sign b⟩
end Fma

def vectors : List (Word × Word × Word) := [
  (0x3f800000, 0x40000000, 0x40400000), -- 1 * 2 + 3
  (0x80000000, 0x00000000, 0x80000000),
  (0x00000001, 0x3f800000, 0x80000001),
  (0x007fffff, 0x00800000, 0x807fffff),
  (0x7f800000, 0, 0x3f800000),
  (0xff800000, 0x7f800000, 0),
  (0x7fa00001, 0xbf800000, 0xffc00001),
  (0x7f7fffff, 0x40000000, 0xff7fffff),
  (0x3f800001, 0x3f7ffffe, 0xbf800000), -- fused cancellation
  (0x3f800000, 0x33800000, 0xbf800000),
  (0xbeaaaaab, 0xc1200000, 0x3dcccccd),
  (0x00800001, 0x3f000000, 0x80000000)]

def results (a b c : Word) : Word × Word × Word :=
  (AddFP.n_y (AddFP.pack a b), MulFP.n_y (MulFP.pack a b), Fma.n_y (Fma.pack a b c))

#guard results 0x3f800000 0x40000000 0x40400000 == (0x40400000, 0x40000000, 0x40a00000)
#guard (results 0x3f800001 0x3f7ffffe 0xbf800000).2.2 == 0xa8800000

#eval show IO Unit from do
  for (a,b,c) in vectors do
    let p := AddFP.pack a b
    let q := MulFP.pack a b
    let r := Fma.pack a b c
    unless (AddFP.n_a p, AddFP.n_b p) == (a,b) &&
           (MulFP.n_a q, MulFP.n_b q) == (a,b) &&
           (Fma.n_a r, Fma.n_b r, Fma.n_c r) == (a,b,c) do
      throw (IO.userError "input mapping mismatch")

-- Optional differential checks. Each input must be satisfiable, and no
-- satisfying state may disagree with Lean on the corresponding result.
def main : IO Unit := do
  for (file,stem,arity) in [("add","Demo",2), ("mul","Demo",2), ("Fma","F32Fma",3)] do
    let design ← IO.FS.readFile ((System.FilePath.mk "Tests") / (file ++ ".smt2"))
    let mut script := design ++ s!"\n(declare-const s |{stem}_s|)\n"
    for (a,b,c) in vectors do
      let (sum,prod,fused) := results a b c
      let y := if file == "add" then sum else if file == "mul" then prod else fused
      script := script ++ "(push 1)\n"
      for (name,x) in [("a",a),("b",b),("c",c)].take arity do
        script := script ++ s!"(assert (= (|{stem}_n {name}| s) (_ bv{x.toNat} 32)))\n"
      script := script ++ s!"(check-sat)\n(assert (distinct (|{stem}_n y| s) (_ bv{y.toNat} 32)))\n(check-sat)\n(pop 1)\n"
    let solver ← IO.Process.output { cmd := "z3", args := #["-in","-T:60"] } (some script)
    unless solver.exitCode == 0 && solver.stdout == String.join (List.replicate vectors.length "sat\nunsat\n") do
      throw (IO.userError s!"{file} disagreement or solver failure:\n{solver.stdout}{solver.stderr}")
    IO.println s!"{file}: {vectors.length} input and output checks passed"
