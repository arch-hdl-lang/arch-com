import Lean
import YosysLean.Parse

namespace YosysLean
open Lean

-- Width zero represents Bool. SMT-LIB bit-vectors always have positive width.
def valueType (w : Nat) : Expr :=
  if w == 0 then mkConst ``Bool else mkApp (mkConst ``BitVec) (mkNatLit w)

def equalBits {w : Nat} (x y : BitVec w) := x == y
def equalBool (x y : Bool) := x == y

structure Value where
  width : Nat
  expr : Expr
  deriving Inhabited

structure Binding where
  name : Name
  arity : Nat
  width : Nat
  address : Nat

abbrev Symbols := Std.HashMap String Binding

def operation (op : String) (idx : List Nat) (args : List Value) :
    Except String Value := do
  let bad := s!"unsupported operation or invalid operands: {op} {idx} {args.map (·.width)}"
  match op, idx, args with
  | "ite", [], [⟨0,c⟩, ⟨n,x⟩, ⟨m,y⟩] =>
    unless n == m do throw bad
    return ⟨n, mkApp4 (mkConst ``cond [1]) (valueType n) c x y⟩
  | "not", [], [⟨0,x⟩] => return ⟨0, mkApp (mkConst ``Bool.not) x⟩
  | "and", [], _ | "or", [], _ | "xor", [], _ =>
    let a :: b :: rest := args | throw bad
    unless args.all (·.width == 0) do throw bad
    let fn := if op == "and" then ``Bool.and else if op == "or" then ``Bool.or else ``Bool.xor
    return ⟨0, (b :: rest).foldl (fun x y => mkApp2 (mkConst fn) x y.expr) a.expr⟩
  | "=>", [], [⟨0,x⟩, ⟨0,y⟩] =>
    return ⟨0, mkApp2 (mkConst ``Bool.or) (mkApp (mkConst ``Bool.not) x) y⟩
  | "=", [], [⟨n,x⟩,⟨m,y⟩] | "distinct", [], [⟨n,x⟩,⟨m,y⟩] =>
    unless n == m do throw bad
    let fn := if n == 0 then mkConst ``equalBool else mkApp (mkConst ``equalBits) (mkNatLit n)
    let eq := mkApp2 fn x y
    return ⟨0, if op == "=" then eq else mkApp (mkConst ``Bool.not) eq⟩
  | "concat", [], [⟨n,x⟩,⟨m,y⟩] =>
    unless n > 0 && m > 0 do throw bad
    return ⟨n+m, mkApp4 (mkConst ``BitVec.append) (mkNatLit n) (mkNatLit m) x y⟩
  | "extract", [hi,lo], [⟨n,x⟩] =>
    unless lo ≤ hi && hi < n do throw bad
    let w := hi + 1 - lo
    return ⟨w, mkApp4 (mkConst ``BitVec.extractLsb') (mkNatLit n) (mkNatLit lo) (mkNatLit w) x⟩
  | "zero_extend", [k], [⟨n,x⟩] | "sign_extend", [k], [⟨n,x⟩] =>
    unless n > 0 do throw bad
    let fn := if op == "zero_extend" then ``BitVec.zeroExtend else ``BitVec.signExtend
    return ⟨n+k, mkApp3 (mkConst fn) (mkNatLit n) (mkNatLit (n+k)) x⟩
  | "bvnot", [], [⟨n,x⟩] | "bvneg", [], [⟨n,x⟩] =>
    unless n > 0 do throw bad
    let fn := if op == "bvnot" then ``BitVec.not else ``BitVec.neg
    return ⟨n, mkApp2 (mkConst fn) (mkNatLit n) x⟩
  | _, [], [⟨n,x⟩,⟨m,y⟩] =>
    unless n > 0 && n == m do throw bad
    let w := mkNatLit n
    let binary := fun f => Value.mk n (mkApp3 (mkConst f) w x y)
    let cmp := fun f a b => Value.mk 0 (mkApp3 (mkConst f) w a b)
    match op with
    | "bvadd" => return binary ``BitVec.add
    | "bvsub" => return binary ``BitVec.sub
    | "bvmul" => return binary ``BitVec.mul
    | "bvurem" => return binary ``BitVec.umod
    | "bvsrem" => return binary ``BitVec.srem
    | "bvand" => return binary ``BitVec.and
    | "bvor" => return binary ``BitVec.or
    | "bvxor" => return binary ``BitVec.xor
    | "bvult" => return cmp ``BitVec.ult x y
    | "bvule" => return cmp ``BitVec.ule x y
    | "bvugt" => return cmp ``BitVec.ult y x
    | "bvuge" => return cmp ``BitVec.ule y x
    | "bvslt" => return cmp ``BitVec.slt x y
    | "bvsle" => return cmp ``BitVec.sle x y
    | "bvsgt" => return cmp ``BitVec.slt y x
    | "bvsge" => return cmp ``BitVec.sle y x
    | "bvashr" => return ⟨n, mkApp4 (mkConst ``BitVec.sshiftRight') w w x y⟩
    | "bvshl" | "bvlshr" =>
      let f := if op == "bvshl" then ``BitVec.shiftLeft else ``BitVec.ushiftRight
      return ⟨n, mkApp3 (mkConst f) w x (mkApp2 (mkConst ``BitVec.toNat) w y)⟩
    | _ => throw bad
  | _, _, _ => throw bad

-- Yosys memories are total functions. Keep muxes and stores pointwise
-- so a proof can specialize a memory transition at a symbolic address.
def storeBits {a d : Nat} (m : BitVec a → BitVec d) (i : BitVec a) (v : BitVec d)
    (j : BitVec a) := bif i == j then v else m j
def muxBits {a d : Nat} (c : Bool) (m n : BitVec a → BitVec d) (i : BitVec a) :=
  bif c then m i else n i
noncomputable def equalMem {a d : Nat} (m n : BitVec a → BitVec d) : Bool :=
  open Classical in decide (m = n)
theorem equalMem_true {a d : Nat} {m n : BitVec a → BitVec d} :
    equalMem m n = true ↔ n = m := by
  classical
  simp [equalMem, eq_comm]

structure TermValue where
  address : Nat
  width : Nat
  expr : Expr
  deriving Inhabited

private def typedOperation (op : String) (idx : List Nat) (args : List TermValue) :
    Except String TermValue := do
  if args.all (·.address == 0) then
    let v ← operation op idx (args.map fun x => ⟨x.width,x.expr⟩)
    return ⟨0,v.width,v.expr⟩
  let bad := s!"invalid memory operation {op}"
  unless idx.isEmpty do throw bad
  match op,args with
  | "select",[⟨a,d,m⟩,⟨0,b,i⟩] =>
    unless a == b do throw bad
    return ⟨0,d,mkApp m i⟩
  | "store",[⟨a,d,m⟩,⟨0,b,i⟩,⟨0,w,v⟩] =>
    unless a == b && d == w do throw bad
    return ⟨a,d,mkApp5 (mkConst ``storeBits) (mkNatLit a) (mkNatLit d) m i v⟩
  | "ite",[⟨0,0,c⟩,⟨a,d,m⟩,⟨b,w,n⟩] =>
    unless a == b && d == w do throw bad
    return ⟨a,d,mkApp5 (mkConst ``muxBits) (mkNatLit a) (mkNatLit d) c m n⟩
  | "=",[⟨a,d,m⟩,⟨b,w,n⟩] =>
    unless a == b && d == w do throw bad
    return ⟨0,0,mkApp4 (mkConst ``equalMem) (mkNatLit a) (mkNatLit d) m n⟩
  | _,_ => throw bad

-- State arguments are bound variables in the enclosing generated function.
partial def translate (env : Symbols) (params : List String) : Node → Except String TermValue
  | .lets .. => throw "unexpected let"
  | .bits w v => pure ⟨0,w, mkApp2 (mkConst ``BitVec.ofNat) (mkNatLit w) (mkNatLit v)⟩
  | .atom "true" => pure ⟨0,0, mkConst ``Bool.true⟩
  | .atom "false" => pure ⟨0,0, mkConst ``Bool.false⟩
  | .atom s => throw s!"unknown atom {s}"
  | .app op idx args => do
    if let some f := env[op]? then
      unless idx.isEmpty && args.size == f.arity do throw s!"bad call to {op}"
      let mut e := mkConst f.name
      for arg in args do
        let .atom p := arg | throw s!"expected state argument to {op}"
        let i := params.reverse.idxOf p
        unless i < params.length do throw s!"unknown state {p}"
        e := mkApp e (mkBVar i)
      return ⟨f.address,f.width,e⟩
    typedOperation op idx (← args.toList.mapM (translate env params))

end YosysLean
