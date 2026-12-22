import Lean

-- Independent bounded witnesses for the pinned models. A separate SAT
-- query per target permits distinct input traces. State 0 holds reset low.
private def trace (top : String) (last : Nat) : IO String := do
  let text ← IO.FS.readFile s!"Tests/Nic400/{top}.smt2"
  let [model,_] := text.splitOn "(declare-const s " | throw (IO.userError "missing query boundary")
  let mut script := model
  for i in [:last+1] do
    let rst := if i == 0 then "false" else "true"
    script := script ++ s!"(declare-const x{i} |{top}_s|)\n(assert (= (|{top}_n rst| x{i}) {rst}))\n"
    if i > 0 then script := script ++ s!"(assert (|{top}_t| x{i-1} x{i}))\n"
  return script

private def check (script : String) (targets : Array (String × String)) : IO Unit := do
  let mut query := script
  for (_,goal) in targets do
    query := query ++ s!"(push 1)\n(assert {goal})\n(check-sat)\n(pop 1)\n"
  let res ← IO.Process.output {cmd := "z3", args := #["-in","-T:30"]} (some query)
  let replies := res.stdout.trimAscii.toString.splitOn "\n"
  unless res.exitCode == 0 && replies.length == targets.size do
    throw (IO.userError s!"solver failure {res.stdout} {res.stderr}")
  for reply in replies, (name,_) in targets do
    unless reply == "sat" do throw (IO.userError s!"{name}: expected SAT, got {reply}")
    IO.println s!"{name}: SAT"

def main : IO Unit := do
  let mut targets := #[]
  for i in [:8] do
    for j in [:2] do
      let id := s!"_auto_thread_t{i}_wait_until_s{j}"
      -- Each trace activates a specific generated guard and would refute
      -- a mutation swapping its required next state with the other state.
      let cases := if i ≥ 4 && j == 0 then [("_pending",true),("_complete",false)]
                   else [("",j == 0)]
      for (suffix, expected) in cases do
        let label := id ++ suffix
        let pre := s!"(|Nic400Read2x2_n _threads.pre{label}| x4)"
        let state := s!"(|Nic400Read2x2_n _threads._t{i}_state| x5)"
        targets := targets.push (label, s!"(and {pre} (= {state} {expected}))")
  check (← trace "Nic400Read2x2" 5) targets
  -- Dropping push_ready or pop_valid from the safety property is refutable.
  check (← trace "IncrHwdataFifo" 17) #[
    ("push offered when full", "(and (|IncrHwdataFifo_n full| x17) (|IncrHwdataFifo_n push_valid| x17))"),
    ("pop requested when empty", "(and (|IncrHwdataFifo_n empty| x1) (|IncrHwdataFifo_n pop_ready| x1))"),
    ("push accepted", "(and (|IncrHwdataFifo_n push_valid| x1) (|IncrHwdataFifo_n push_ready| x1))"),
    ("pop accepted", "(and (|IncrHwdataFifo_n pop_valid| x2) (|IncrHwdataFifo_n pop_ready| x2))")]
  for (top, count) in [("Nic400DefaultSlave", 27), ("Nic400SlavePort", 15)] do
    let mut guards := #[]
    let tail ← IO.FS.readFile s!"Tests/Nic400/{top}.tail"
    for line in tail.splitOn "\n" do
      if let [_, rest] := line.splitOn "_threads.pre" then
        let label := (rest.splitOn "|").head!
        guards := guards.push (s!"{top}.{label}", s!"(|{top}_n _threads.pre{label}| x4)")
    unless guards.size == count do throw (IO.userError s!"missing {top} guards")
    check (← trace top 5) guards
