import YosysLean

open System

private def usage := "Usage: lake exe yosyslean (model|query|prove) INPUT.smt2 [-o OUTPUT.lean]
  model  Import a flattened Yosys write_smt2 model.
  query  Translate an SMT-LIB query into the proposition smtQuery.
  prove  Prove smtQuery with bv_decide and print the theorem dependencies.
  -o     Save a checked Lean source file referencing INPUT. Never overwrites."

private def source (mode path : String) : String :=
  let cmd := if mode == "model" then "#yosys_import" else "#smt_import"
  let check := match mode with
    | "model" => "#check State\n#check s_t"
    | "prove" => "#smt_prove_unsat 30\n#print axioms smtUnsat"
    | _ => "#check smtQuery"
  s!"import YosysLean\n\nnamespace Design\nset_option maxRecDepth 32768\nset_option maxHeartbeats 30000000\n{cmd} {reprStr path}\n{check}\nend Design\n"

private def run (mode : String) (input : FilePath) (output : Option FilePath) : IO UInt32 := do
  let path ← IO.FS.realPath input
  -- Check the actual input with Lean before publishing any output.
  let status ← IO.FS.withTempFile fun h tmp => do
    h.putStr (source mode path.toString)
    h.flush
    let child ← IO.Process.spawn { cmd := "lean", args := #["-s65536", tmp.toString] }
    child.wait
  if status != 0 then return status
  if let some dest := output then
    let dir ← IO.FS.realPath (dest.parent.getD ".")
    let ref := if path.parent == some dir then path.fileName.getD path.toString else path.toString
    IO.FS.withFile dest .writeNew fun h => h.putStr (source mode ref)
    IO.println s!"Wrote {dest}"
  return 0

def main (args : List String) : IO UInt32 := do
  if args == ["--help"] || args == ["-h"] then
    IO.println usage
    return 0
  if let mode :: input :: rest := args then
    if ["model", "query", "prove"].contains mode then
      match rest with
      | [] => return ← run mode input none
      | ["-o", dest] => return ← run mode input (some dest)
      | _ => pure ()
  IO.eprintln usage
  return 2
