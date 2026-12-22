import YosysLean

#smt_import "SRem.smt2"
#smt_prove_unsat
#check smtUnsat

open YosysLean.Query
private def rejected (term : String) :=
  !(obligation s!"(assert (= {term} {term}))(check-sat)".toUTF8).isOk

#guard rejected "(bvsrem #x00 #x0)"
#guard rejected "(bvsrem true false)"
#guard rejected "(bvsrem #x00)"
#guard rejected "(bvsrem #x00 #x01 #x02)"
