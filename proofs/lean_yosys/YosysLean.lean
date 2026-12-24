import YosysLean.FP32
import YosysLean.Translate

namespace YosysLean
open Lean Elab Command

def width (s : String) : Except String Nat := do
  if s == "Bool" then return 0
  if let ["BitVec", n] := s.splitOn " " then
    if let some w := n.toNat? then
      if w > 0 then return w
  throw s!"unsupported result sort {s}"

-- Only fixed keywords and checked numeric widths enter the structure parser.
-- Names from the file are always single Lean name components, never source text.
private def localName (stem name : String) : Except String String := do
  if name.startsWith (stem ++ "#") then
    let id := (name.drop (stem.length + 1)).toString
    if id.toNat?.isSome then return "v" ++ id
    if let [n,k] := id.splitOn "#" then
      if n.toNat?.isSome && k.toNat?.isSome then return "v" ++ n ++ "_" ++ k
  if name.startsWith (stem ++ "_") then
    let id := (name.drop (stem.length + 1)).toString
    if id.startsWith "n " then return "n_" ++ (id.drop 2).toString
    if ["is","i","h","t","u","a"].contains id then return "s_" ++ id
    return "aux_" ++ id
  throw s!"unexpected Yosys symbol {name}"

private def checked {α} (v : Except String α) : CommandElabM α :=
  match v with
  | .ok a => pure a
  | .error msg => throwError "{msg}"

private def shape (s : String) : Except String (Nat × Nat) := do
  if let ["Array","BitVec",a,"BitVec",d] := s.splitOn " " then
    return (← width ("BitVec " ++ a), ← width ("BitVec " ++ d))
  return (0, ← width s)

private def generate (script : Script) : CommandElabM Unit := do
  let [state] := script.sorts.toList | throwError "expected one flattened Yosys module"
  unless state.endsWith "_s" do throwError "expected a Yosys state sort"
  let stem := (state.dropEnd 2).toString
  let ns ← getCurrNamespace
  let st := ns ++ `State
  let mut fields := "structure State where\n"
  let mut env : Symbols := {}
  for sig in script.fields do
    unless sig.params[0]!.2 == state do throwError "bad field {sig.name}"
    let id ← checked (localName stem sig.name)
    unless id == "s_is" || id.startsWith "v" do throwError "invalid field {sig.name}"
    let (a,w) ← checked (shape sig.result)
    let ty := if a > 0 then s!"BitVec {a} → BitVec {w}" else if w == 0 then "Bool" else s!"BitVec {w}"
    fields := fields ++ s!"  {id} : {ty}\n"
    env := env.insert sig.name ⟨st.str id,1,w,a⟩
  let cmd ← checked (Parser.runParserCategory (← getEnv) `command fields)
  elabCommand cmd
  for (sig,body) in script.defs do
    let id ← checked (localName stem sig.name)
    let params := sig.params.toList.map Prod.fst
    unless (params.length == 1 || params.length == 2) && params.eraseDups == params &&
           sig.params.all (·.2 == state) && !env.contains sig.name do
      throwError "invalid or repeated definition {sig.name}"
    let (a,w) ← checked (shape sig.result)
    let val ← checked ((translate env params body).mapError (s!"{sig.name}: " ++ ·))
    unless a == val.address && w == val.width do throwError "result sort mismatch for {sig.name}"
    let name := ns.str id
    let mut type := if a == 0 then valueType w else mkForall .anonymous .default (valueType a) (valueType w)
    let mut value := val.expr
    for p in params.reverse do
      type := mkForall (Name.mkSimple p) .default (mkConst st) type
      value := mkLambda (Name.mkSimple p) .default (mkConst st) value
    let decl := Declaration.defnDecl {
      name, type, value, levelParams := [], hints := .regular 1, safety := .safe }
    if script.fields.any (·.result.startsWith "Array ") then
      liftCoreM <| addDecl decl
    else
      liftCoreM <| addAndCompile decl
    liftCoreM <| enableRealizationsForConst name
    env := env.insert sig.name ⟨name,params.length,w,a⟩

/-- Import a flattened Yosys write_smt2 file into the current namespace. -/
elab "#yosys_import " path:str : command => do
  let src := System.FilePath.mk (← readThe Lean.Elab.Command.Context).fileName
  let file := src.parent.getD "." / path.getString
  let script ← checked (parse (← IO.FS.readBinFile file))
  generate script

end YosysLean

namespace YosysLean.Query
open Lean Elab Command

-- Keep FP values distinct from 32-bit bit-vectors until type checking
-- finishes. Generic bit-vector operations must never consume an FP value.
inductive Kind where
  | bits (width : Nat)
  | fp
  deriving BEq, Inhabited

def Kind.type : Kind → Expr
  | .bits w => valueType w
  | .fp => valueType 32

def kind (s : String) : Except String Kind :=
  if s == "Float32" then pure .fp else Kind.bits <$> width s

structure Typed where
  sort : Kind
  expr : Expr

private def floatingOp (mode : Expr) (op : String) (idx : List Nat) (vs : List Typed) :
    Except String Typed := do
  let pred := fun f x => Typed.mk (.bits 0) (mkApp (mkConst f) x)
  let cmp := fun f x y => mkApp2 (mkConst f) x y
  match op, idx, vs with
  | "to_fp", [8,24], [⟨.bits 32,x⟩] => return ⟨.fp,x⟩
  | "fp", [], [⟨.bits 1,s⟩,⟨.bits 8,e⟩,⟨.bits 23,f⟩] =>
    let ef := mkApp4 (mkConst ``BitVec.append) (mkNatLit 8) (mkNatLit 23) e f
    return ⟨.fp,mkApp4 (mkConst ``BitVec.append) (mkNatLit 1) (mkNatLit 31) s ef⟩
  | _, [8,24], [] =>
    let some bits := [("NaN",0x7fc00000),("+oo",0x7f800000),("-oo",0xff800000),
      ("+zero",0),("-zero",0x80000000)].lookup op | throw "unsupported FP constant"
    return ⟨.fp,mkApp2 (mkConst ``BitVec.ofNat) (mkNatLit 32) (mkNatLit bits)⟩
  | "ite", [], [⟨.bits 0,c⟩,⟨.fp,x⟩,⟨.fp,y⟩] =>
    return ⟨.fp,mkApp4 (mkConst ``cond [1]) (valueType 32) c x y⟩
  | "fp.fma", [], [⟨.fp,a⟩,⟨.fp,b⟩,⟨.fp,c⟩] =>
    return ⟨.fp,mkApp4 (mkConst ``FP32.fmaWith) mode a b c⟩
  | _, [], [⟨.fp,x⟩] =>
    match op with
    | "fp.isNaN" => return pred ``FP32.nan x
    | "fp.isInfinite" => return pred ``FP32.inf x
    | "fp.isZero" => return pred ``FP32.zero x
    | "fp.isNegative" => return pred ``FP32.negative x
    | "fp.isPositive" => return pred ``FP32.positive x
    | "fp.isNormal" => return pred ``FP32.normal x
    | "fp.isSubnormal" => return pred ``FP32.subnormal x
    | "fp.abs" => return ⟨.fp,mkApp (mkConst ``FP32.abs) x⟩
    | "fp.neg" => return ⟨.fp,mkApp (mkConst ``FP32.neg) x⟩
    | _ => throw s!"unsupported FP unary operator {op}"
  | _, [], [⟨.fp,x⟩,⟨.fp,y⟩] =>
    match op with
    | "=" => return ⟨.bits 0,cmp ``FP32.eq x y⟩
    | "distinct" => return ⟨.bits 0,mkApp (mkConst ``Bool.not) (cmp ``FP32.eq x y)⟩
    | "fp.eq" => return ⟨.bits 0,cmp ``FP32.ieeeEq x y⟩
    | "fp.lt" | "fp.gt" | "fp.leq" | "fp.geq" =>
      let lt := if op == "fp.lt" || op == "fp.leq" then cmp ``FP32.lt x y else cmp ``FP32.lt y x
      return ⟨.bits 0, if op.endsWith "eq" then cmp ``Bool.or lt (cmp ``FP32.ieeeEq x y) else lt⟩
    | "fp.mul" => return ⟨.fp,mkApp3 (mkConst ``FP32.mul) mode x y⟩
    | "fp.add" => return ⟨.fp,mkApp3 (mkConst ``FP32.add) mode x y⟩
    | "fp.sub" => return ⟨.fp,mkApp3 (mkConst ``FP32.add) mode x (mkApp (mkConst ``FP32.neg) y)⟩
    | _ => throw s!"unsupported FP binary operator {op}"
  | _, _, _ => throw s!"invalid or unsupported FP operation {op}"

-- Levels count binders from the outside. SMT simultaneous lets translate
-- all right-hand sides in the original scope before introducing any names.
structure Entry where
  level : Nat
  sort : Kind
  params : List Kind := []

structure Scope where
  floating : Bool := false
  depth : Nat := 0
  names : Std.HashMap String Entry := {}

def Scope.bind (ctx : Scope) (n : String) (w : Kind) (args : List Kind := []) : Scope :=
  ⟨ctx.floating, ctx.depth + 1, ctx.names.insert n ⟨ctx.depth,w,args⟩⟩

def reduceAnd {n : Nat} (x : BitVec n) := BitVec.ofBool (x == BitVec.allOnes n)
def reduceOr {n : Nat} (x : BitVec n) := BitVec.ofBool (x != 0)

private def call (ctx : Scope) (name : String) (args : List Typed) : Except String Typed := do
  let some f := ctx.names[name]? | throw s!"unknown symbol {name}"
  unless f.params == args.map (·.sort) do throw s!"argument mismatch for {name}"
  return ⟨f.sort, mkAppN (mkBVar (ctx.depth - f.level - 1)) (args.map (·.expr)).toArray⟩

private def bitOp (op : String) (idx : List Nat) (vs : List Value) : Except String Value := do
    if idx.isEmpty && (op == "bvredand" || op == "bvredor") then
      let [v] := vs | throw "expected one reduction operand"
      if v.width == 0 then throw "expected bit-vector"
      let fn := if op == "bvredand" then ``reduceAnd else ``reduceOr
      return ⟨1,mkApp2 (mkConst fn) (mkNatLit v.width) v.expr⟩
    if idx.isEmpty && ["bvand","bvor","bvxor","bvadd","bvmul","concat"].contains op then
      let a :: b :: rest := vs | throw s!"expected at least two arguments for {op}"
      return ← (b :: rest).foldlM (fun x y => operation op [] [x,y]) a
    operation op idx vs

partial def term (ctx : Scope) : Node → Except String Typed
  | .lets bindings body => do
    let mut inner := ctx
    let mut vals := #[]
    for (name,rhs) in bindings do
      let v ← term ctx rhs
      if name == "true" || name == "false" then throw s!"reserved name {name}"
      if let some e := inner.names[name]? then
        if e.level ≥ ctx.depth then throw s!"duplicate let binding {name}"
      vals := vals.push (name, v.sort, v.expr.liftLooseBVars 0 vals.size)
      inner := inner.bind name v.sort
    let result ← term inner body
    let mut e := result.expr
    for (name,w,v) in vals.reverse do
      e := mkLet (Name.mkSimple name) w.type v e
    return ⟨result.sort,e⟩
  | .atom "true" => pure ⟨.bits 0,mkConst ``Bool.true⟩
  | .atom "false" => pure ⟨.bits 0,mkConst ``Bool.false⟩
  | .atom n => call ctx n []
  | .bits w v => pure ⟨.bits w,mkApp2 (mkConst ``BitVec.ofNat) (mkNatLit w) (mkNatLit v)⟩
  | .app op idx args => do
    let mut operands := args.toList
    let mut rm := mkConst ``FP32.Mode.rne
    if ["fp.fma","fp.add","fp.sub","fp.mul"].contains op then
      let .atom mode :: tail := operands | throw "expected literal rounding mode"
      if ctx.names.contains mode then throw "expected literal rounding mode"
      rm ← match mode with
        | "RNE" | "roundNearestTiesToEven" => pure (mkConst ``FP32.Mode.rne)
        | "RNA" | "roundNearestTiesToAway" => pure (mkConst ``FP32.Mode.rna)
        | "RTZ" | "roundTowardZero" => pure (mkConst ``FP32.Mode.rtz)
        | "RTP" | "roundTowardPositive" => pure (mkConst ``FP32.Mode.rtp)
        | "RTN" | "roundTowardNegative" => pure (mkConst ``FP32.Mode.rtn)
        | _ => throw "unsupported rounding mode"
      operands := tail
    let vs ← operands.mapM (term ctx)
    if idx.isEmpty && ctx.names.contains op then return ← call ctx op vs
    if vs.any (·.sort == .fp) || ["fp","to_fp"].contains op || idx == [8,24] && vs.isEmpty then
      unless ctx.floating do throw "expected QF_FPBV"
      return ← floatingOp rm op idx vs
    let bits ← vs.mapM fun v => do
      let .bits w := v.sort | throw "expected bits"
      pure (Value.mk w v.expr)
    let v ← bitOp op idx bits
    return ⟨.bits v.width,v.expr⟩

-- Wrap each declaration around the remaining query. Earlier assertions
-- are bound once and conjoined at the final check-sat.
private partial def formula (ctx : Scope) (assertions : List Nat) :
    List QueryCmd → Except String Expr
  | [.checkSat] => do
    let mut e := mkConst ``Bool.true
    for i in assertions do
      e := mkApp2 (mkConst ``Bool.and) (mkBVar (ctx.depth-i-1)) e
    return mkApp3 (mkConst ``Eq [1]) (mkConst ``Bool) e (mkConst ``Bool.false)
  | .assertion node :: tail => do
    let v ← term ctx node
    unless v.sort == .bits 0 do throw "assert requires Bool"
    let rest ← formula {ctx with depth := ctx.depth+1} (ctx.depth :: assertions) tail
    return mkLet `constraint (mkConst ``Bool) v.expr rest
  | .declare n sort :: tail => do
    if ctx.names.contains n || n == "true" || n == "false" then throw s!"duplicate symbol {n}"
    let w ← kind sort
    return mkForall (Name.mkSimple n) .default w.type (← formula (ctx.bind n w) assertions tail)
  | .define sig rhs :: tail => do
    let n := sig.name
    if ctx.names.contains n || n == "true" || n == "false" then throw s!"duplicate symbol {n}"
    let mut inner := ctx
    let mut ws := #[]
    for (p,s) in sig.params do
      if p == "true" || p == "false" then throw s!"reserved name {p}"
      if let some e := inner.names[p]? then
        if e.level ≥ ctx.depth then throw s!"duplicate parameter {p}"
      let w ← kind s
      inner := inner.bind p w
      ws := ws.push w
    let w ← kind sig.result
    let v ← term inner rhs
    unless v.sort == w do throw s!"result mismatch for {n}"
    let mut ty := w.type
    let mut body := v.expr
    for (p,k) in ((sig.params.map Prod.fst).zip ws).reverse do
      ty := mkForall (Name.mkSimple p) .default k.type ty
      body := mkLambda (Name.mkSimple p) .default k.type body
    let rest ← formula (ctx.bind n w ws.toList) assertions tail
    return mkLet (Name.mkSimple n) ty body rest
  | _ => throw "expected exactly one final check-sat"

def obligation (input : ByteArray) : Except String Expr := do
  let script ← parse input true
  formula {floating := script.floating} [] script.commands.toList

elab "#smt_import " path:str : command => do
  let src := System.FilePath.mk (← readThe Lean.Elab.Command.Context).fileName
  let value ← checked (obligation (← IO.FS.readBinFile (src.parent.getD "." / path.getString)))
  let name := (← getCurrNamespace).str "smtQuery"
  liftCoreM do
    addDecl (.defnDecl {name, value, type := mkSort .zero, levelParams := [], hints := .regular 1, safety := .safe})
    enableRealizationsForConst name

elab "#smt_prove_unsat" secs:(num)? : command => do
  let limit := secs.getD (Lean.Syntax.mkNumLit "10")
  let ns ← getCurrNamespace
  unless (← getEnv).contains (ns.str "smtQuery") do throwError "use #smt_import first"
  let query := ns.str "smtQuery"
  let queryId := mkIdent query
  let proof ← `(by
    unfold $queryId
    simp only [equalBits, equalBool, reduceAnd, reduceOr, Bool.and_true,
      FP32.eq, FP32.ieeeEq, FP32.lt, FP32.mul, FP32.add, FP32.neg, FP32.fmaWith,
      FP32.positive, FP32.negative, FP32.normal, FP32.subnormal, FP32.abs,
      FP32.round, FP32.stage, FP32.signedMag, FP32.scale, FP32.mant, FP32.inf,
      FP32.nan, FP32.zero, FP32.exp, FP32.frac, FP32.sign]
    all_goals intros; bv_decide (config := {timeout := $limit}))
  liftTermElabM do
    let type := mkConst query
    let value ← Term.withoutErrToSorry do
      let e ← Term.elabTermEnsuringType proof type
      Term.synthesizeSyntheticMVarsNoPostponing
      instantiateMVars e
    if value.hasSorry || value.hasMVar then throwError "incomplete UNSAT proof"
    addDecl (.thmDecl { name := ns.str "smtUnsat", type, value, levelParams := [] })

end YosysLean.Query
