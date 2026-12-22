import YosysLean
namespace ScopeTest
#smt_import "Scope.smt2"
#smt_prove_unsat
#check smtUnsat
end ScopeTest
namespace SatTest
#smt_import "Sat.smt2"
example : ¬ smtQuery := by unfold smtQuery; decide
#guard_msgs (drop error) in
#smt_prove_unsat
run_cmd do
  if (← Lean.getEnv).contains `SatTest.smtUnsat then
    throwError "SAT input unexpectedly generated a theorem"
end SatTest

open YosysLean.Query
private def rejected (s : String) := !(obligation s.toUTF8).isOk
#guard rejected "(assert false)"
#guard rejected "(assert false)(check-sat)(assert true)"
#guard rejected "(check-sat)(check-sat)"
#guard rejected "(assert #b1)(check-sat)"
#guard rejected "(assert (= #b1 #b00))(check-sat)"
#guard rejected "(assert x)(declare-const x Bool)(check-sat)"
#guard rejected "(set-logic QF_FPBV)(declare-const a (_ FloatingPoint 11 53))(check-sat)"
#guard rejected "(push 1)(assert false)(pop 1)(check-sat)"
#guard rejected "(assert (let ((x true) (x false)) x))(check-sat)"
#guard rejected "(assert (let ((x false) (y x)) y))(check-sat)"

private def badFP (t : String) :=
  rejected ("(set-logic QF_FPBV)(declare-const x Float32)(assert " ++ t ++ ")(check-sat)")
#guard badFP "(= x #x00000000)"
#guard badFP "(fp.eq x #x00000000)"
#guard badFP "(= (fp.fma BAD x x x) x)"
#guard badFP "(= (fp.fma RNE x x) x)"
#guard badFP "(= ((_ to_fp 8 24) #x0000) x)"
#guard badFP "(= (bvadd x x) x)"
#guard badFP "(= ((_ to_fp 11 53) #x0000000000000000) x)"
#guard rejected "(define-sort S () (_ BitVec 4))(define-sort S () Bool)(check-sat)"
#guard rejected "(define-sort S () (_ BitVec 4))(declare-const s S)(assert s)(check-sat)"
#guard rejected "(define-sort S () Unknown_s)(check-sat)"
