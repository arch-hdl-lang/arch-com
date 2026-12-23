#!/bin/sh
# Replay against the repository's SystemVerilog without building ARCH.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp ../../tests/axi_dma/FsmMm2s.sv "$tmp/"
export_rtl() (
  cd "$tmp"
  yosys -qp 'read_verilog -sv FsmMm2s.sv; prep -flatten -top FsmMm2s; check -assert; write_smt2 -wires dma.smt2; write_smt2 -stbv rtl.model'
)
check_model() {
  lake exe yosyslean model "$tmp/dma.smt2" -o "$tmp/$1.lean"
  cat "$here/Mm2s.lean.in" >>"$tmp/$1.lean"
}
export_rtl
check_model Original
lake env lean -s65536 "$tmp/Original.lean"

# Characterize an out-of-contract responder. Check both the implication
# and a witness that the inputs and transitions are jointly realizable.
cat "$tmp/rtl.model" "$here/early.inputs" >"$tmp/trace.smt2"
cat "$tmp/trace.smt2" "$here/early.goal" >"$tmp/early.smt2"
lake exe yosyslean query "$tmp/early.smt2"
lake exe yosyslean prove "$tmp/early.smt2"
printf '%s\n' '(assert (|FsmMm2s_n done| d))' '(check-sat)' >>"$tmp/trace.smt2"
if lake exe yosyslean prove "$tmp/trace.smt2" >"$tmp/witness.log" 2>&1 ||
   ! grep -q 'The prover found a counterexample' "$tmp/witness.log"; then
  cat "$tmp/witness.log" >&2
  exit 1
fi
echo 'Early RLAST witness found. A four-beat request can finish on its first beat.'

# Mutate only a temporary copy. Fail on unrelated translation errors.
sed 's/push_data = axi_rd_r_data;/push_data = ~axi_rd_r_data;/' \
  ../../tests/axi_dma/FsmMm2s.sv >"$tmp/FsmMm2s.sv"
grep -q 'push_data = ~axi_rd_r_data;' "$tmp/FsmMm2s.sv"
export_rtl
check_model Corrupt
if lake env lean -s65536 "$tmp/Corrupt.lean" >"$tmp/mutation.log" 2>&1 ||
   ! grep -q 'The prover found a counterexample' "$tmp/mutation.log"; then
  cat "$tmp/mutation.log" >&2
  exit 1
fi
echo 'Lean detected the inverted FIFO payload.'

"$here/paths.sh" "$@"
