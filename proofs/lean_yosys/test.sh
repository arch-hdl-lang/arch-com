#!/bin/sh
set -eu
cd "$(dirname "$0")"
lake build
if [ "${1:-}" = --full ]; then exec Tests/FPBV/run.sh --full; fi
Tests/cli.sh
lake env lean -s65536 Tests/Nic400/Proofs.lean
Tests/FPBV/run.sh
for test in Checks Canon Counter Fma; do
  lake env lean "Tests/$test.lean"
done
for test in Tests/Queries/*.lean; do
  echo "$test"
  lake env lean -s65536 "$test"
done
case "${1:-}" in
  "") lake env lean Tests/FP32.lean ;;
  --z3)
    lake env lean --run Tests/Nic400/Reach.lean
    lake env lean --run Tests/FPBV/Oracle.lean
    lake env lean --run Tests/Domains.lean
    lake env lean --run Tests/FP32.lean ;;
  *) echo "usage: $0 [--z3|--full]" >&2; exit 2 ;;
esac
