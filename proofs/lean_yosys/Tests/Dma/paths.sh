#!/bin/sh
# The top-level proof deliberately starts from the checked-in SystemVerilog.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
rtl=$(cd ../../tests/axi_dma && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
case "${1:-}" in
  "") ;;
  --verilator) ;;
  *) echo 'Usage: paths.sh [--verilator]' >&2; exit 2 ;;
esac
lake build
export LEAN_PATH="$tmp:$(lake env printenv LEAN_PATH)"
lean_bin="$(lean --print-prefix)/bin/lean"
cd "$tmp"
cp "$rtl"/*.sv "$here/../Nic400/Expose.lean" "$here/Path.lean" "$here/Trace.lean" "$here/Delivery.lean" .
"$lean_bin" -o Expose.olean Expose.lean

generate() {
  yosys -qs "$here/top.ys"
  "$lean_bin" --run "$here/PathQuery.lean"
}
generate
"$lean_bin" -s262144 -o Path.olean Path.lean
"$lean_bin" -s131072 -o Trace.olean Trace.lean
"$lean_bin" -s131072 Delivery.lean
if [ "${1:-}" = --verilator ]; then
  cp "$here/burst.cpp" .
  verilator --cc --exe --build -j 4 -Wno-fatal --top-module AxiDmaTop *.sv burst.cpp
  ./obj_dir/VAxiDmaTop
fi

# Require a solver counterexample, so an import failure cannot count as
# detecting a fault. Each mutation starts from pristine RTL.
reject() (
  name=$1
  file=$2
  mkdir "$name"
  cd "$name"
  cp "$rtl"/*.sv ../Path.lean .
  sed "$3" "$rtl/$file" > "$file"
  if cmp -s "$rtl/$file" "$file"; then
    echo "Mutation did not apply: $name" >&2
    exit 1
  fi
  generate
  if "$lean_bin" -s262144 Path.lean >reject.log 2>&1 ||
     ! grep -q 'The prover found a counterexample' reject.log; then
    cat reject.log >&2
    exit 1
  fi
  echo "Lean rejected $name"
)
reject corrupt_read Mm2sFifo.sv 's/<= push_data;/<= ~push_data;/'
reject wrong_head S2mmFifo.sv 's/pop_data    = mem\[rd_ptr/pop_data    = mem[wr_ptr/'
reject wait_for_whole_burst FsmS2mm.sv 's/pop_valid || (recv_count >= num_beats_r)/recv_count >= num_beats_r/'
reject early_wlast FsmS2mm.sv 's/axi_wr_w_last = beat_ctr_r == .*/axi_wr_w_last = 1;/'
# Keep the request/response counts balanced while breaking progress.
reject lost_ar FsmMm2s.sv "s/if (axi_rd_ar_ready)/if (axi_rd_ar_ready \& start)/;s/axi_rd_ar_valid = 1'b1;/axi_rd_ar_valid = start;/"
reject stuck_b FsmS2mm.sv "s/if (axi_wr_b_valid) state_next = DONE;/if (axi_wr_b_valid) state_next = WAITB;/;s/axi_wr_b_ready = 1'b1;/axi_wr_b_ready = 1'b0;/"
