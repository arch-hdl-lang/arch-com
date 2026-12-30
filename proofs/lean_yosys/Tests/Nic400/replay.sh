#!/bin/sh
# Run from any directory. No pinned SMT file is read or overwritten.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
project=$(cd "$here/../.." && pwd)
root=$(cd "$project/../.." && pwd)
cd "$root"
cargo build --bin arch
arch_bin="${CARGO_TARGET_DIR:-target}/debug/arch"
case "$arch_bin" in /*) ;; *) arch_bin="$root/$arch_bin" ;; esac
cd "$project"
lake build
LEAN_PATH="$(lake env printenv LEAN_PATH)"
export LEAN_PATH
lean_bin="$(lean --print-prefix)/bin/lean"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp "$root"/examples/nic400/*.arch "$root/stdlib/BusApb.arch" "$tmp/"
cd "$tmp"
inventory="$here/transitions.txt"
tops=$(awk '!seen[$1]++ {print $1}' "$inventory")
test "$(echo "$tops" | wc -l)" -eq 10
test "$(wc -l < "$inventory")" -eq 168

# Keep all probes in the same RTL context. For a mutant, isolate just the
# original assertion whose transition was changed.
check_model() {
  top=$1
  rtl=$2
  only=${3:-}
  awk -v top="$top" -v tail=query.tail -v only="$only" -f "$here/threads.awk" "$inventory" "$rtl" > probes.sv
  sv2v probes.sv > probes.v
  yosys -qp "read_verilog probes.v; hierarchy -top $top; proc; check -assert"
  # opt -keepdc keeps undefined power-up registers as free state (see #1233).
  # opt_expr -full first strength-reduces the constant power-of-two divide in
  # Nic400Axi3ToAxi4 (num_sub_r = (ar_len + MAX_BURST) / MAX_BURST); -keepdc
  # alone leaves it as a $div the YosysLean importer cannot read.
  yosys -qp "read_verilog probes.v; prep -flatten -top $top; delete -output */o:*; async2sync; opt_expr -full; opt -full -keepdc; opt_clean -purge; dffunmap; write_smt2 -stbv -wires model.smt2"
  if [ "$top" = Nic400SlavePort ]; then grep -q '(bvsrem ' model.smt2; fi
  {
    echo '(set-logic QF_BV)'
    cat model.smt2 query.tail
  } > query.smt2
  cat > Query.lean <<'LEAN'
import YosysLean
set_option maxRecDepth 32768
set_option maxHeartbeats 18000000
#smt_import "query.smt2"
#smt_prove_unsat 30
LEAN
  if [ -z "$only" ]; then
    echo '#print axioms smtUnsat' >> Query.lean
    "$lean_bin" -s65536 Query.lean
    echo "$top proved $(grep -c '_threads.pre' query.tail) transitions"
    return
  fi
  if "$lean_bin" -s65536 Query.lean > mutation.log 2>&1; then
    echo "$top $only unexpectedly proved" >&2
    exit 1
  fi
  grep -q 'The prover found a counterexample' mutation.log || { cat mutation.log >&2; exit 1; }
  # Replay the two concrete BitVec values from bv_decide. A timeout,
  # import error or unrelated SAT model cannot satisfy this check.
  sed '/^(check-sat)/d' query.smt2 > witness.smt2
  awk '/^[st][^ ]* = [0-9]+#[0-9]+$/ {
    name=substr($1,1,1)
    split($3,v,"#")
    print "(assert (= " name " (_ bv" v[1] " " v[2] ")))"
    seen[name]++
  }
  END {
    if (seen["s"] != 1 || seen["t"] != 1) exit 1
    print "(check-sat)"
  }' mutation.log >> witness.smt2
  test "$(z3 witness.smt2)" = sat
  echo "$top $only rejected by Lean, counterexample verified by Z3"
}

for top in $tops; do
  "$arch_bin" build "$top.arch" BusAxi4.arch BusAxi3.arch BusAhbLite.arch BusApb.arch IncrHwdataFifo.arch \
    --auto-thread-asserts -o "$top.sv" > build.log || { cat build.log; exit 1; }
  check_model "$top" "$top.sv"
done

mutate() {
  awk -v old="$3" -v new="$4" '
    index($0,old) { hits++; sub(old,new) }
    { print }
    END { if (hits != 1) exit 1 }
  ' "$1.sv" > mutant.sv
  check_model "$1" mutant.sv "$2"
}
# Ignore backpressure, then incorrectly continue a finished read burst.
mutate Nic400Read2x2 _auto_thread_t4_wait_until_s0_pending \
  '_t4_state <= _t4_S1_wait_until;' '_t4_state <= _t4_S0_wait_until;'
mutate Nic400DefaultSlave _auto_thread_t0_branch_s1_b1 \
  '_t0_state <= _t0_S0_wait_until;' '_t0_state <= _t0_S1_dispatch;'
echo 'PASS: 168 transitions in 10 modules, 2 RTL mutations caught'
