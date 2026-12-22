import YosysLean
#smt_import "Sat.smt2"
example : ¬ smtQuery := by unfold smtQuery; decide +kernel
#guard_msgs (drop error) in
#smt_prove_unsat
run_cmd do
  if (← Lean.getEnv).contains `smtUnsat then
    throwError "satisfiable FMA input generated an UNSAT theorem"
