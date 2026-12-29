#!/bin/sh
# Set ARCH_BIN to an ARCH compiler to use it as it is. Otherwise the script
# builds the debug compiler from this checkout first, so that it never runs a
# binary older than the source.
set -eu
cd "$(dirname "$0")"
root=$(cd ../../../.. && pwd)
here=$PWD
if [ -z "${ARCH_BIN:-}" ]; then
  cargo build --manifest-path "$root/Cargo.toml" --bin arch
  ARCH_BIN=$root/target/debug/arch
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp "$root/examples/nic400/Nic400Read2x2.arch" "$root/examples/nic400/IncrHwdataFifo.arch" "$root/examples/nic400/Nic400DefaultSlave.arch" "$root/examples/nic400/Nic400SlavePort.arch" "$root/examples/nic400/BusAxi4.arch" "$tmp/"
cd "$tmp"
for top in Nic400Read2x2 IncrHwdataFifo Nic400DefaultSlave Nic400SlavePort; do
  set -- "$top.arch"
  case "$top" in Nic400DefaultSlave|Nic400SlavePort) set -- "$@" BusAxi4.arch ;; esac
  "$ARCH_BIN" build "$@" --auto-thread-asserts -o "$top.sv"
  awk -v top="$top" -f "$here/probes.awk" "$top.sv" > probes.sv
  sv2v probes.sv > probes.v
  # Check immediately after process lowering, before optimization can
  # discard an unused lane or resolve a conflicting constant driver.
  yosys -qp "read_verilog probes.v; hierarchy -top $top; proc; check -assert"
  yosys -qp "read_verilog probes.v; prep -flatten -top $top; delete -output */o:*; async2sync; opt -full -keepdc; opt_clean -purge; dffunmap; write_smt2 -stbv -wires model.smt2"
  {
    echo '(set-logic QF_BV)'
    grep 'assert property' "$top.sv" | sed 's/^/; /'
    cat model.smt2
    cat "$here/$top.tail"
  } > "$top.smt2"
  if [ "$top" = Nic400SlavePort ]; then
    # Ensure this regression still exercises the native signed remainder.
    grep -q '(bvsrem ' model.smt2
    # Require a one-to-one match between emitted transitions and the query.
    awk '/assert property/ {sub(/:$/, "", $1); print $1}' "$top.sv" | sort > labels
    awk -F '_threads.pre|[|]' '/_threads.pre/ {print $3}' "$here/$top.tail" | sort > targets
    cmp labels targets
  fi
  test "$(z3 "$top.smt2")" = unsat
done
cp Nic400Read2x2.smt2 IncrHwdataFifo.smt2 Nic400DefaultSlave.smt2 Nic400SlavePort.smt2 "$here/"
