#!/usr/bin/env bash
# Run the `arch prove` / `arch prove-equiv` Lean proof tests, including the
# ones `cargo test` leaves `#[ignore]`d, and print a per-test table of time
# and peak memory.
#
# Used by .github/workflows/prove-tests.yml and runnable locally. It needs
# cargo, lake (the toolchain pinned in proofs/lean_yosys/lean-toolchain),
# yosys, yosys-smtbmc and z3 on PATH.
#
#   scripts/run_prove_tests.sh quick   # the tests in QUICK below
#   scripts/run_prove_tests.sh full    # every test except those in SLOW
#   scripts/run_prove_tests.sh all     # every test, SLOW included (not in CI)
#
# What it does that a bare `cargo test -- --include-ignored` does not:
#
# - Fails when a tool is missing, so a job without Lean cannot pass by
#   running nothing.
# - Builds the Lean library once, up front. Every proof run starts with
#   `lake build YosysLean [...]`; with a cold `.lake`, tests racing to build
#   the same modules have failed locally. After the prebuild those calls are
#   no-ops.
# - Builds the two test binaries once and runs each test as its own process,
#   JOBS at a time, with a per-test time limit. One Lean proof uses one core
#   and about 2 GiB, so JOBS bounds memory. Tests in ALONE start several
#   proofs at once themselves and are run one at a time afterwards.
#
# Tests are built with `--release`, like test.yml, so the two share a cargo
# cache.
#
# Environment:
#   JOBS                 tests run at once (default 2)
#   TEST_TIMEOUT         seconds allowed per test (default 1800; 7200 for a
#                        SLOW test). Needs `timeout` from coreutils; without
#                        it tests run unlimited.
#   GITHUB_STEP_SUMMARY  the table is appended to this file when set
set -euo pipefail

tier="${1:-quick}"
jobs="${JOBS:-2}"
limit="${TEST_TIMEOUT:-1800}"

# Format of each list: <test file>:<test name>, one per line.

# The quick tier: for each kind of design `arch prove` supports, one test that
# exports through Yosys, imports into Lean, proves the real design and has
# Lean reject mutated ones. Chosen from measured times on the hosted runner so
# the twelve take about three minutes at JOBS=2.
QUICK="
prove_cli:fifo_rtl_proofs_and_mutation
prove_cli:dual_clock_fifo_proofs_and_mutations
prove_cli:linklist_queue_proofs_and_mutations
prove_cli:arbiter_proofs_and_mutations
prove_cli:pipeline_rtl_proofs_and_mutations
prove_cli:pipeline_wait_delivery_and_mutations
prove_equiv_cli:sequential_equivalence
prove_equiv_cli:transaction_stalls_flushes_and_mutations
prove_equiv_cli:transaction_controller_stateless_filter
prove_equiv_cli:combinational_existing_designs_and_mutations
prove_equiv_cli:combinational_partition_composition_and_certificate_replay
prove_equiv_cli:gating_reference_and_mutations
"

# Tests that take over 20 minutes each on a fast desktop. Measured there, the
# first runs three 6 GiB Lean proofs at once, which a 15 GiB CI runner cannot
# hold, and the second one 12 GiB proof, which has not been tried alone in CI.
# They are left out of `full` and run only by `all`.
SLOW="
prove_equiv_cli:gating_axi_dma_multi
prove_equiv_cli:gating_axi_dma_thread
"

# Tests that start several `arch prove-equiv` runs on threads, each with its
# own Lean process: up to six at once, about 2.5 GiB each. Run one at a time.
ALONE="
prove_equiv_cli:gating_axi_dma_mutations
prove_equiv_cli:gating_nic400_gpv_and_mutations
prove_equiv_cli:gating_axi_dma_multi
"

cd "$(dirname "$0")/.."

case "$tier" in
  quick | full | all) ;;
  *)
    echo "usage: $0 [quick|full|all]" >&2
    exit 2
    ;;
esac

missing=0
for tool in cargo lake yosys yosys-smtbmc z3; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "error: $tool not found on PATH; the proof tests need it" >&2
    missing=1
  fi
done
[ "$missing" -eq 0 ] || exit 1

phase() { # phase <label> <command...>: run and report wall-clock seconds
  local label="$1" start=$SECONDS
  shift
  "$@"
  echo "phase: $label $((SECONDS - start))s"
}

prebuild() {
  (cd proofs/lean_yosys &&
    lake build YosysLean YosysLean.Fifo YosysLean.Pipeline YosysLean.Ghost)
}
phase "lake build" prebuild

out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT

# Build both test binaries once and run them directly afterwards: one
# process per test is what makes the timeout and the memory figure per test
# possible. (Going through `cargo test` per test also used to recompile
# `arch` every time in CI, because the build script watched a git file that
# a fresh checkout lacks; that is fixed in build_version.rs.)
build_tests() {
  cargo test --color never --release --test prove_cli --test prove_equiv_cli \
    --no-run 2>&1 | tee "$out/build.log"
}
phase "cargo build tests" build_tests
exe() { # exe <test file>: path of its test binary
  sed -n "s|.*Executable tests/$1\.rs (\(.*\))\$|\1|p" "$out/build.log" | tail -1
}
for file in prove_cli prove_equiv_cli; do
  [ -x "$(exe "$file")" ] || {
    echo "error: no test binary found for $file" >&2
    exit 1
  }
  echo "$(exe "$file")" >"$out/$file.exe"
done

listed() { # listed <list> <file>:<name>: is the test in the list?
  printf '%s\n' $1 | grep -qxF "$2"
}
for file in prove_cli prove_equiv_cli; do
  "$(exe "$file")" --list --include-ignored |
    sed -n "s/^\(.*\): test\$/$file:\1/p"
done >"$out/every"
# A renamed test must not silently drop out of a tier.
for name in $QUICK $SLOW $ALONE; do
  listed "$(cat "$out/every")" "$name" || {
    echo "error: $name is listed in $0 but is not a test" >&2
    exit 1
  }
done
: >"$out/parallel"
: >"$out/alone"
while read -r name; do
  case "$tier" in
    quick) listed "$QUICK" "$name" || continue ;;
    full) ! listed "$SLOW" "$name" || continue ;;
  esac
  if listed "$ALONE" "$name"; then
    echo "$name" >>"$out/alone"
  else
    echo "$name" >>"$out/parallel"
  fi
done <"$out/every"
count="$(cat "$out/parallel" "$out/alone" | wc -l | tr -d ' ')"
[ "$count" -gt 0 ] || {
  echo "error: no tests selected" >&2
  exit 1
}

# GNU time reports the peak resident memory of the largest process in the
# test's tree (the Lean or Yosys child); macOS time has no `-v`.
if /usr/bin/time -v true >/dev/null 2>&1; then gnu_time=1; else gnu_time=0; fi

if command -v timeout >/dev/null 2>&1; then have_timeout=1; else have_timeout=0; fi

one() { # one <file>:<name>: run a single test, record status, seconds, MiB
  local file="${1%%:*}" name="${1#*:}" start=$SECONDS status=ok mem=- code=0
  local log="$out/$file.$name.log" bin seconds="$limit"
  local -a cmd
  bin="$(cat "$out/$file.exe")"
  ! printf '%s\n' $SLOW | grep -qxF "$1" || seconds="${TEST_TIMEOUT:-7200}"
  cmd=("$bin" --include-ignored --exact "$name")
  [ "$have_timeout" = 0 ] || cmd=(timeout -k 30 "$seconds" "${cmd[@]}")
  [ "$gnu_time" = 0 ] || cmd=(/usr/bin/time -v -o "$log.time" "${cmd[@]}")
  "${cmd[@]}" >"$log" 2>&1 || code=$?
  [ "$gnu_time" = 0 ] ||
    mem="$(awk '/Maximum resident set size/ {print int($NF / 1024)}' "$log.time")"
  # `--exact` with a name that matches nothing still exits 0.
  [ "$code" = 0 ] && grep -q '^test result: .* 1 passed' "$log" || status=FAILED
  [ "$code" != 124 ] || status=TIMEOUT
  printf '%s\t%s\t%s\t%s\t%s\n' "$status" "$((SECONDS - start))" "$mem" "$file" "$name" \
    >"$log.result"
  echo "$status ${file}::${name} $((SECONDS - start))s ${mem}MiB"
}
export -f one
export out gnu_time have_timeout limit SLOW
start=$SECONDS
xargs -P "$jobs" -I{} bash -c 'one "$1"' _ {} <"$out/parallel"
xargs -P 1 -I{} bash -c 'one "$1"' _ {} <"$out/alone"
wall=$((SECONDS - start))

cat "$out"/*.log.result | sort -t$'\t' -k2,2nr >"$out/table"
failed="$(grep -vc '^ok' "$out/table" || true)"
sum="$(awk -F'\t' '{s += $2} END {print s + 0}' "$out/table")"

{
  echo "### Lean proof tests ($tier tier)"
  echo
  echo "$count tests, $failed failed, ${wall}s wall clock at JOBS=$jobs (${sum}s summed)."
  echo
  echo "| result | seconds | peak MiB | test |"
  echo "|---|---:|---:|---|"
  awk -F'\t' '{printf "| %s | %s | %s | `%s::%s` |\n", $1, $2, $3, $4, $5}' "$out/table"
} >"$out/summary"
cat "$out/summary"
[ -z "${GITHUB_STEP_SUMMARY:-}" ] || cat "$out/summary" >>"$GITHUB_STEP_SUMMARY"

if [ "$failed" -ne 0 ]; then
  while IFS=$'\t' read -r status _ _ file name; do
    [ "$status" != ok ] || continue
    echo "::group::$status ${file}::${name}"
    cat "$out/$file.$name.log"
    echo "::endgroup::"
  done <"$out/table"
  exit 1
fi
