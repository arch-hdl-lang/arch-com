import BSmtLib

namespace YosysLean
open BSmtLib
open BSmtLib.Handler (PartialCommandError PartialCommandHandler)

inductive Node where
  | lets (bindings : Array (String × Node)) (body : Node)
  | atom (name : String)
  | bits (width value : Nat)
  | app (op : String) (indices : List Nat) (args : Array Node)
  deriving Inhabited

structure Signature where
  name : String
  params : Array (String × String)
  result : String

inductive QueryCmd where
  | declare (name sort : String)
  | define (sig : Signature) (body : Node)
  | assertion (term : Node)
  | checkSat

structure Script where
  query : Bool := false
  floating : Bool := false
  aliasName : Option String := none
  aliases : List (String × String) := []
  commands : Array QueryCmd := #[]
  sorts : Array String := #[]
  fields : Array Signature := #[]
  pending : Option Signature := none
  defs : Array (Signature × Node) := #[]

private def bytes (b : ByteSlice) := String.fromUTF8! b.toByteArray
private def sym (s : Lexicon.Value.Symbol) := bytes s.asSlice
private abbrev ParseM := ExceptT (PartialCommandError String) (StateT Script Id)

private def indices (i : Grammar.Ident) : ParseM (List Nat) :=
  i.indices.toList.mapM fun
    | .numeral n => pure (bytes n.asSlice).toNat!
    | _ => throw (.handler "expected numeric index")

private def literal (size : Nat) (b : ByteSlice) : Node :=
  .bits (b.size * size) (b.toByteArray.foldl (init := 0) fun n c =>
    let d := c.toNat
    (n <<< size) + (if d ≤ 57 then d - 48 else d % 32 + 9))

instance : Handler Script Id where
  Error := PartialCommandError String
  SExpr := Unit
  Attribute := Unit
  «Sort» := String
  Term := Node
  Scope := Array (String × Node)
  setVersion _ := pure ()
  handleSort i args := do
    if !args.asSlice.isEmpty then
      let [a,d] := args.asSlice.toList | throw (.handler "unsupported compound sort")
      unless !(← get).query && sym i.name == "Array" && (← indices i).isEmpty &&
          a.startsWith "BitVec " && d.startsWith "BitVec " do
        throw (.handler "expected an array of bit-vectors indexed by bit-vectors")
      return s!"Array {a} {d}"
    match sym i.name, ← indices i with
    | "BitVec", [w+1] => return s!"BitVec {w+1}"
    | "FloatingPoint", [8,24] =>
      unless (← get).floating do throw (.handler "expected QF_FPBV")
      return "Float32"
    | name, [] =>
      let h ← get
      if let some target := h.aliases.lookup name then return target
      if h.floating && name == "Float32" then return name
      unless name == "Bool" || name.endsWith "_s" do throw (.handler "unknown sort")
      return name
    | _, _ => throw (.handler "unsupported indexed sort")
  handleTerm
    | .specialConstant (.binary b) => pure (literal 1 b.asSlice)
    | .specialConstant (.hexadecimal b) => pure (literal 4 b.asSlice)
    | .qualifiedIdent i none => do
      if i.indices.isEmpty then return .atom (sym i.name)
      if (← get).floating then
        if (← indices i) == [8,24] then
          return .app (sym i.name) [8,24] #[]
      if (← get).query && (sym i.name).startsWith "bv" then
        if let [w] ← indices i then
          if let some v := ((sym i.name).drop 2).toString.toNat? then
            if w > 0 then return .bits w v
      throw (.handler "unsupported indexed constant")
    | .application f none args _ => do
      return .app (sym f.name) (← indices f) args.asSlice
    | _ => throw (.handler "unsupported term")
  handleSExpr _ := throw (.handler "s-expression")
  handleAttribute _ _ := pure ()
  annotateTerm _ _ := throw (.handler "annotation")
  startLet bs := do
    unless (← get).query do throw (.handler "let")
    return bs.toArray.map fun (s,t) => (sym s,t)
  endLet bs body := pure (.lets bs body)
  startQuantifier _ _ := throw (.handler "quantifier")
  endQuantifier _ _ _ := throw (.handler "quantifier")
  startLambda _ := throw (.handler "lambda")
  endLambda _ _ := throw (.handler "lambda")
  startMatch _ := throw (.handler "match")
  startMatchCase _ _ := throw (.handler "match")
  endMatchCase _ _ _ := throw (.handler "match")
  endMatch _ _ := throw (.handler "match")

instance : PartialCommandHandler Script Id where
  HandlerError := String
  NonstandardParser := Empty
  commandSetLogic s := do
    unless (← get).query && ["QF_BV","QF_FPBV","QF_BVFP"].contains (sym s) do
      throw (.handler "expected QF_BV or QF_FPBV")
    modify fun h => {h with floating := sym s != "QF_BV"}
  startDefineSort s ps := do
    let h ← get
    unless h.query && ps.toArray.isEmpty && (h.aliases.lookup (sym s)).isNone &&
        !(["Bool","BitVec","Float32","FloatingPoint"].contains (sym s)) do
      throw (.handler "expected fresh nullary sort alias")
    modify fun x => {x with aliasName := some (sym s)}
  endDefineSort t := do
    let some n := (← get).aliasName | throw (.handler "missing sort name")
    let target : String := t
    unless target == "Float32" || target == "Bool" || target.startsWith "BitVec " do
      throw (.handler "unsupported sort alias")
    modify fun h => {h with aliasName := none, aliases := (n,target) :: h.aliases}
  commandSetInfo _ := do
    unless (← get).query do throw (.handler "set-info")
  commandCheckSat := do
    unless (← get).query do throw (.handler "check-sat")
    modify fun h => { h with commands := h.commands.push .checkSat }
  commandAssert t := do
    unless (← get).query do throw (.handler "assert")
    modify fun h => { h with commands := h.commands.push (.assertion t) }
  commandDeclareConst s r := do
    unless (← get).query do throw (.handler "declare-const")
    modify fun h => { h with commands := h.commands.push (.declare (sym s) r) }
  commandDeclareSort s n := do
    if (← get).query then throw (.handler "unsupported sort declaration")
    unless bytes n.asSlice == "0" do throw (.handler "expected nullary state sort")
    modify fun h => { h with sorts := h.sorts.push (sym s) }
  commandDeclareFun s ps r := do
    if (← get).query then
      unless ps.asSlice.isEmpty do throw (.handler "uninterpreted function")
      return ← modify fun h => { h with commands := h.commands.push (.declare (sym s) r) }
    let [arg] := ps.asSlice.toList | throw (.handler "expected unary state accessor")
    modify fun h => { h with fields := h.fields.push ⟨sym s, #[("s", arg)], r⟩ }
  startDefineFun sig := modify fun h => { h with pending := some ⟨sym sig.name, sig.params.map (fun (s,t) => (sym s,t)), sig.resultSort⟩ }
  endDefineFun b := do
    let some sig := (← get).pending | throw (.handler "missing signature")
    if (← get).query then
      return ← modify fun h => { h with pending := none, commands := h.commands.push (.define sig b) }
    modify fun h => { h with pending := none, defs := h.defs.push (sig,b) }

def parse (input : ByteArray) (query := false) : Except String Script :=
  match (Id.run (Reader.readSmt (n := Id) ({query} : Script) input.toByteSlice)).1 with
  | .ok h => .ok h
  | .error e => .error (toString (show BSmtLib.Reader.ReadError (PartialCommandError String) from e.error))

end YosysLean
