#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

cli() { lake exe yosyslean "$@"; }
reject() {
  if cli "$@" >"$tmp/error" 2>&1; then
    echo "Unexpected success for $*" >&2
    exit 1
  fi
}

cp Tests/counter.smt2 "$tmp/my counter.smt2"
cli model "$tmp/my counter.smt2" -o "$tmp/Counter.lean"
grep -F '#yosys_import "my counter.smt2"' "$tmp/Counter.lean"
cat >>"$tmp/Counter.lean" <<'LEAN'

open Design in
example (s : State) : s_i s ↔ n_count s = 0 := by
  simp [s_i, n_count, YosysLean.equalBits]
LEAN
lake env lean "$tmp/Counter.lean"
cp "$tmp/Counter.lean" "$tmp/original"
reject model Tests/counter.smt2 -o "$tmp/Counter.lean"
cmp "$tmp/original" "$tmp/Counter.lean"
cat >"$tmp/Sat.smt2" <<'SMT'
(set-logic QF_BV)
(declare-const x (_ BitVec 8))
(assert (= x #x42))
(check-sat)
SMT
cli query "$tmp/Sat.smt2"
cli prove Tests/Queries/SRem.smt2 -o "$tmp/Proof.lean"
lake env lean "$tmp/Proof.lean"
reject prove "$tmp/Sat.smt2" -o "$tmp/Bad.lean"
grep -q 'The prover found a counterexample' "$tmp/error"
reject model Tests/Invalid.smt2 -o "$tmp/Bad.lean"
grep -q 'unsupported operation' "$tmp/error"
test ! -e "$tmp/Bad.lean"
reject model
echo 'YosysLean CLI tests passed'
