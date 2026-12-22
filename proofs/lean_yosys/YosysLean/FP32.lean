import Lean

/-! Binary32 semantics for the arithmetic fragment of SMT-LIB FloatingPoint.
Values use raw bits. The only observations of NaNs identify every payload.
https://smt-lib.org/theories-FloatingPoint.shtml -/
namespace YosysLean.FP32
inductive Mode where
  | rne | rna | rtz | rtp | rtn

abbrev Word := BitVec 32

def exp (x : Word) := x.extractLsb' 23 8
def frac (x : Word) := x.extractLsb' 0 23
def sign (x : Word) := x.getMsbD 0
def nan (x : Word) := exp x == 255 && frac x != 0
def inf (x : Word) := exp x == 255 && frac x == 0
def zero (x : Word) := x.extractLsb' 0 31 == 0
def positive (x : Word) := !nan x && !sign x
def negative (x : Word) := !nan x && sign x
def normal (x : Word) := exp x != 0 && exp x != 255
def subnormal (x : Word) := exp x == 0 && frac x != 0
def abs (x : Word) := x &&& 0x7fffffff
def eq (x y : Word) := x == y || (nan x && nan y)
def ieeeEq (x y : Word) := !(nan x || nan y) && (x == y || (zero x && zero y))
def lt (x y : Word) :=
  !(nan x || nan y || (zero x && zero y)) &&
    (bif sign x then (!sign y || BitVec.ult y x) else (!sign y && BitVec.ult x y))
def neg (x : Word) := x ^^^ 0x80000000
def mant (x : Word) : BitVec 48 :=
  (BitVec.ofBool (exp x != 0) ++ frac x).zeroExtend 48
def scale (x : Word) : BitVec 10 :=
  bif exp x == 0 then 0 else (exp x).zeroExtend 10 - 1

-- Each finite magnitude is mant * 2^(scale - 149). In units of 2^-298
-- the product is below 2^554 and the addend below 2^426.
abbrev Wide := BitVec 560
def signedMag (negative : Bool) (x : Wide) := bif negative then -x else x

-- Shift down to a 24-bit significand with two extra rounding bits.
-- The smallest quantum is 2^-149, i.e. bit 149 of the accumulator.
def stage (k : Nat) (state : BitVec 413 × Word × Bool) :=
  let v := state.1
  let take := (v >>> (25 + k : Nat)) != 0
  (bif take then v >>> k else v,
   bif take then state.2.1 + BitVec.ofNat 32 k else state.2.1,
   state.2.2 || (take && ((v >>> k) <<< k != v)))

def round (mode : Mode) (neg : Bool) (mag : Wide) : Word :=
  let s := (mag.extractLsb' 147 413, (0 : Word), mag.extractLsb' 0 147 != 0)
  let s := stage 32 (stage 64 (stage 128 (stage 256 s)))
  let s := stage 1 (stage 2 (stage 4 (stage 8 (stage 16 s))))
  let v := s.1
  let shift := s.2.1
  let sticky := s.2.2
  let kept := (v.extractLsb' 2 24).zeroExtend 32
  let half := v.getLsbD 1
  let lower := sticky || v.getLsbD 0
  let discarded := half || lower
  let up := match mode with
    | .rne => half && (lower || v.getLsbD 2)
    | .rna => half
    | .rtp => !neg && discarded
    | .rtn => neg && discarded
    | .rtz => false
  let overflow := match mode with
    | .rne | .rna => true
    | .rtp => !neg
    | .rtn => neg
    | .rtz => false
  -- The implicit leading bit supplies one exponent unit for normals.
  let bits := (shift <<< 23) + kept + (bif up then 1 else 0)
  bif BitVec.ult bits 0x7f800000 then bits else bif overflow then 0x7f800000 else 0x7f7fffff

def fmaWith (mode : Mode) (a b c : Word) : Word :=
  let ps := sign a ^^ sign b
  let pi := inf a || inf b
  let invalid := (zero a && inf b) || (inf a && zero b) || (pi && inf c && ps != sign c)
  let p : Wide := (mant a * mant b).zeroExtend 560 <<< (scale a + scale b)
  let z : Wide := (mant c).zeroExtend 560 <<< (scale c + 149)
  let total := signedMag ps p + signedMag (sign c) z
  let negZero := match mode with
    | .rtn => ps || sign c
    | _ => ps && sign c
  let negative := total.getMsbD 0 || (total == 0 && negZero)
  bif nan a || nan b || nan c || invalid then 0x7fc00000
  else bif pi then (bif ps then 0xff800000 else 0x7f800000)
  else bif inf c then c
  else (bif negative then 0x80000000 else 0) ||| round mode negative (signedMag negative total)

def fma := fmaWith .rne
-- Choose the zero addend so both signs of an exact zero product survive.
def mul (m : Mode) (a b : Word) :=
  fmaWith m a b (bif sign a ^^ sign b then 0x80000000 else 0)
def add (m : Mode) (a b : Word) := fmaWith m a 0x3f800000 b
end YosysLean.FP32
