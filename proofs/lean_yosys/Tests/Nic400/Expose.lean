import YosysLean

-- Give the imported SMT let-bindings names usable by trace proofs.
-- Kernel conversion checks that substituting the names leaves exactly
-- the proposition already proved by #smt_prove_unsat.
open Lean Elab Command in
elab "#expose_smt" : command => do
  let ns ← getCurrNamespace
  let some (.defnInfo q) := (← getEnv).find? (ns.str "smtQuery") | throwError "missing query"
  let mut e := q.value
  let mut defs := #[]
  while e.isLet do
    let .letE n ty val body _ := e | unreachable!
    let name := ns ++ n
    let ty := ty.instantiateRev defs
    let val := val.instantiateRev defs
    liftCoreM do
      addDecl (.defnDecl { name, type := ty, value := val, levelParams := [], hints := .regular 1, safety := .safe })
      enableRealizationsForConst name
    defs := defs.push (mkConst name)
    e := body
  let type := e.instantiateRev defs
  liftCoreM <| addDecl (.thmDecl { name := ns.str "checked", type, value := mkConst (ns.str "smtUnsat"), levelParams := [] })
