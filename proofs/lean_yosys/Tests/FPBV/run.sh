#!/bin/sh
# Run from the package root. Each query gets a fresh Lean namespace and budget.
set -eu
report="#print axioms smtUnsat"
prove() {
  echo "$1"
  lake env lean -s65536 --stdin <<LEAN
import YosysLean
set_option maxRecDepth 16384
set_option maxHeartbeats 8000000
#smt_import "$1"
#smt_prove_unsat $2
$report
LEAN
}

if [ "${1:-}" = --full ]; then
  result=0
  report=""
  for file in Tests/FPBV/*-fma-proof.smt2; do
    prove "$file" 60 || result=1
  done
  prove Tests/FPBV/Riscv_flag35_none.smt2 90 || result=1
  exit "$result"
fi

for file in Tests/FPBV/*.lean; do
  lake env lean -s65536 "$file"
done
for file in Tests/FPBV/semantics.smt2 Tests/FPBV/Riscv_flag3[234]_none.smt2 Tests/FPBV/*-direct.smt2 Tests/FPBV/*-yosys.smt2; do
  prove "$file" 30
done
