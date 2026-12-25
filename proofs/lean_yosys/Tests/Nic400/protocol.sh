#!/bin/sh
# Rebuild the actual modules. No pinned transition probes or SMT fixtures.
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
LEAN_PATH=$(lake env printenv LEAN_PATH)
export LEAN_PATH
lean_bin="$(lean --print-prefix)/bin/lean"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
export LEAN_PATH="$tmp:$LEAN_PATH"
cp "$here/Expose.lean" .
"$lean_bin" -o Expose.olean Expose.lean

verify_modules() (
build_model() {
  top=$1
  set -- "$top.arch"
  if [ "$top" = Nic400DefaultSlave ] || [ "$top" = Nic400SlavePort ]; then
    cp "$root/examples/nic400/BusAxi4.arch" .
    set -- "$@" BusAxi4.arch
  fi
  "$arch_bin" build "$@" -o "$top.sv"
  sv2v "$top.sv" > "$top.v"
  yosys -qp "read_verilog $top.v; hierarchy -top $top; proc; check -assert; prep -flatten -top $top; memory_map; async2sync; opt -full -keepdc; dffunmap; write_smt2 -stbv -wires $top.model"
}
for top in Nic400Read2x2 Nic400DefaultSlave IncrHwdataFifo Nic400SlavePort; do
  cp "$root/examples/nic400/$top.arch" .
  build_model "$top"
done
"$lean_bin" --run "$here/Protocol.lean"
"$lean_bin" --run "$here/WriteQuery.lean"
verify() {
  name=$1
  result=$(z3 -T:30 "$name.smt2")
  if [ "$result" != unsat ]; then
    echo "$name failed Z3 cross-check: $result" >&2
    exit 1
  fi
  if [ "$name" = WritePort ]; then
    cp "$here/WritePort.lean" "$here/WriteHistory.lean" .
    "$lean_bin" -s65536 -o WritePort.olean WritePort.lean
    "$lean_bin" -s65536 WriteHistory.lean
    return
  fi
  if [ "$name" = SameID ]; then
    # Build fresh modules beside this run's RTL query, never a cached model.
    cp "$here/History.lean" "$here/SameID.lean" "$here/Refinement.lean" "$here/Delivery.lean" .
    "$lean_bin" -o History.olean History.lean
    "$lean_bin" -s65536 -o SameID.olean SameID.lean
    "$lean_bin" -s65536 -o Refinement.olean Refinement.lean
    "$lean_bin" -s65536 Delivery.lean
    return
  fi
  cat > "$name.lean" <<LEAN
import YosysLean
set_option maxRecDepth 32768
set_option maxHeartbeats 30000000
namespace $name
#smt_import "$name.smt2"
#smt_prove_unsat 40
#print axioms smtUnsat
end $name
LEAN
  "$lean_bin" -s65536 "$name.lean"
}

echo 'Safety and conditional progress'
for n in Address Progress Responses SameID Reads Writes Queue Order WritePort; do verify "$n"; done
echo 'Reachable scenarios'
for n in Contention Burst Wrap Collision Stalled Reuse DelayedB WriteOverlap; do verify "$n"; done
# Require real counterexamples from both solvers, never parse/build failures.
reject_mutation() (
  name=$1
  top=Nic400Read2x2
  query=SameID
  if [ "${3:-}" = write ]; then
    top=Nic400SlavePort
    query=WritePort
  fi
  mkdir "$name"
  cd "$name"
  sed "$2" "../$top.arch" > "$top.arch"
  if cmp -s "../$top.arch" "$top.arch"; then
    echo "$name mutation did not apply" >&2
    exit 1
  fi
  build_model "$top"
  if [ "$query" = WritePort ]; then
    "$lean_bin" --run "$here/WriteQuery.lean"
  else
    "$lean_bin" --run "$here/Protocol.lean" --same-id-only
  fi
  cp "$here/$query.lean" .
  if "$lean_bin" -s65536 "$query.lean" >reject.log 2>&1 ||
      ! grep -q 'The prover found a counterexample' reject.log ||
      [ "$(z3 -T:30 "$query.smt2")" != sat ]; then
    cat reject.log >&2
    echo "Expected a $name counterexample from Lean and Z3" >&2
    exit 1
  fi
  echo "Lean and Z3 rejected $name"
)
reject_mutation scoreboard 's/busy0 <= (busy0 & ~retire0) | issue0;/busy0 <= issue0;/'
reject_mutation starvation 's/prefer1_m0 <= m0_r_ready ? (not pick1_m0) : pick1_m0;/prefer1_m0 <= pick1_m0;/'
reject_mutation payload 's/m0_r_data  = s1_r_data;/m0_r_data  = ~s1_r_data;/'
reject_mutation wrong_b_owner '/if not (s.b_valid and s.b_id/,/end if/d' write
reject_mutation corrupt_w 's/s.w_data  = ins\[i\].w_data;/s.w_data  = ~ins[i].w_data;/' write
reject_mutation early_release '/resource aw_lock:/a\
  resource w_lock: mutex<round_robin>;
/end lock aw_lock/s/aw_lock/w_lock/
/AXI4 has no WID/a\
      end lock aw_lock\
      lock w_lock
' write
echo 'Verified 9 contracts, read and write histories, fair delivery, payload provenance and 8 reset traces. Caught 6 mutations.'

)
case "$*" in
  "") verify_modules ;;
  --fabric-only) ;;
  *) echo "usage: $0 [--fabric-only]" >&2; exit 2 ;;
esac

# Re-elaborate the composed fabric independently of the module proofs.
mkdir fabric
cd fabric
for top in Nic400Fabric Nic400MasterPort Nic400SlavePort Nic400DefaultSlave BusAxi4; do
  cp "$root/examples/nic400/$top.arch" .
done
"$arch_bin" build Nic400Fabric.arch Nic400MasterPort.arch Nic400SlavePort.arch Nic400DefaultSlave.arch BusAxi4.arch -o fabric.sv
sv2v fabric.sv >fabric.v
yosys -qp 'read_verilog fabric.v; hierarchy -top Nic400Fabric; proc; check -assert; prep -flatten -top Nic400Fabric; memory_map; async2sync; opt -full -keepdc; dffunmap; write_smt2 -stbv -wires fabric.model'
"$lean_bin" --run "$here/FabricQuery.lean"
result=$(z3 -T:120 Fabric.smt2)
if [ "$result" != unsat ]; then
  echo "Fabric failed Z3 cross-check: $result" >&2
  exit 1
fi
cp "$here/Fabric.lean" "$here/FabricTrace.lean" .
export LEAN_PATH="$PWD:$LEAN_PATH"
"$lean_bin" -s786432 -o Fabric.olean Fabric.lean
"$lean_bin" -s131072 FabricTrace.lean
echo 'Verified full Nic400Fabric safety and fair delivery for reads and writes.'

z3 -T:90 FabricCover.smt2 > fabric.cover
if ! awk '$0 != "sat" { exit 1 } END { if (NR != 30) exit 1 }' fabric.cover; then
  echo "Expected 30 reachable fabric paths" >&2
  cat fabric.cover >&2
  exit 1
fi
echo 'Z3 reached all 30 master/destination/direction combinations from reset.'
