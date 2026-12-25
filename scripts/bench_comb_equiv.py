#!/usr/bin/env python3
"""Compare both engines from identical generated SV. Run on macOS or Linux."""
import argparse
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
CASES = ROOT / "tests/prove_equiv/comb"
PROJECT = ROOT / "proofs/lean_yosys"


def measure(cmd, cwd, log, expected, env=None):
    # wait4 gives this child alone, unlike the running maximum of RUSAGE_CHILDREN.
    with log.open("wb") as f:
        start = time.perf_counter()
        with subprocess.Popen(cmd, cwd=cwd, stdout=f, stderr=subprocess.STDOUT, env=env) as proc:
            _, status, usage = os.wait4(proc.pid, 0)
            proc.returncode = os.waitstatus_to_exitcode(status)
        elapsed = time.perf_counter() - start
    if proc.returncode != expected or proc.returncode < 0:
        raise RuntimeError(f"unexpected exit {proc.returncode} for {cmd}, see {log}")
    rss = usage.ru_maxrss / (2**20 if sys.platform == "darwin" else 1024)
    return {"ms": round(1000 * elapsed, 2), "rss_mib": round(rss, 2)}


def verify(log, marker):
    if marker not in log.read_text():
        raise RuntimeError(f"expected {marker!r} in {log}")


def prepare(binary, base, case, mutant, bits):
    name, gold, old, new = case
    gate = CASES / f"{name}.arch"
    label = name + ("-mut" if mutant else "")
    if mutant:
        src = gate.read_text()
        if src.count(old) != 1:
            raise ValueError(f"mutation site changed in {gate}")
        gate = base / f"{label}.arch"
        gate.write_text(src.replace(old, new))
    work = base / label
    log = base / f"{label}.log"
    cmd = [binary, "prove-equiv", "--gold", gold, "--gate", gate, "--out-dir", work]
    if bits:
        cmd.extend(["--partition", "--partition-bits", str(bits)])
        if name == "bcd":
            cmd.extend(["--cut", "raw_sum=subtotal"])
    measure(cmd, ROOT, log, int(mutant))
    verify(log, "The prover found a counterexample" if mutant else "PROVED combinational equivalence")
    # Use the CLI's own lowering passes in both flows. SAT branches before
    # write_smt2, retaining the flattened modules for the native Yosys miter.
    parts = []
    for stem in ["gold", "gate"]:
        script = (work / f"{stem}.ys").read_text()
        prefix, sep, _ = script.partition("write_smt2 ")
        if not sep:
            raise ValueError("missing SMT export")
        parts.append(prefix + f"rename -top {stem.title()}\n")
    (work / "sat.ys").write_text(parts[0] + "design -stash gold\n" + parts[1] + """design -copy-from gold Gold
miter -equiv -flatten Gold Gate miter
hierarchy -top miter
sat -prove trigger 0 -show-inputs -show-outputs miter
""")
    (work / "export.ys").write_text("script gold.ys\ndesign -reset\nscript gate.ys\n")
    return work


def bench(work, lean, env, mutant, repeat, bits):
    rows = []
    for i in range(repeat):
        row = {}
        for engine in (["sat", "lean"] if i % 2 == 0 else ["lean", "sat"]):
            log = work / f"{engine}.log"
            if engine == "sat":
                row["sat"] = measure(["yosys", "-s", "sat.ys"], work, log, 0)
                verify(log, "model found: FAIL!" if mutant else "no model found: SUCCESS!")
            else:
                row["export"] = measure(["yosys", "-s", "export.ys"], work, work / "export.log", 0)
                row["lean"] = measure([lean, "-s131072", work / ("Generate.lean" if bits else "Equiv.lean")], PROJECT, log,
                                      int(mutant), env)
                verify(log, "The prover found a counterexample" if mutant else "'Equiv.combinational'")
                if not mutant and "sorryAx" in log.read_text():
                    raise RuntimeError(f"incomplete proof in {log}")
                if bits and not mutant:
                    log = work / "replay.log"
                    row["replay"] = measure([lean, "-s131072", "-Dsat.solver=/usr/bin/false",
                                             work / "Equiv.lean"], PROJECT, log, 0, env)
                    verify(log, "'Equiv.combinational'")
                    if "sorryAx" in log.read_text():
                        raise RuntimeError(f"incomplete proof in {log}")
        rows.append(row)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path, help="new results directory")
    parser.add_argument("--arch", type=Path, default=ROOT / "target/debug/arch")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--partition-bits", type=int, help="split outputs and replay LRAT")
    args = parser.parse_args()
    bits = args.partition_bits
    if bits is not None and bits < 1:
        parser.error("--partition-bits must be positive")
    if args.repeat < 1:
        parser.error("--repeat must be positive")
    base = args.out.resolve()
    base.mkdir()
    lean = subprocess.check_output(["lake", "env", "which", "lean"], cwd=PROJECT, text=True).strip()
    paths = subprocess.check_output(["lake", "env", "printenv", "LEAN_PATH"], cwd=PROJECT, text=True)
    env = dict(os.environ, LEAN_PATH=paths.strip())
    data = {"partition_bits": bits, "host": platform.platform(), "machine": platform.machine(),
            "yosys": subprocess.check_output(["yosys", "-V"], text=True).strip(),
            "lean": subprocess.check_output([lean, "--version"], text=True).strip(), "samples": {}}
    # Show the fixed process/import cost without subtracting it from the results.
    control = base / "ImportOnly.lean"
    control.write_text("import YosysLean\n")
    subprocess.run(["lake", "build", "YosysLean"], cwd=PROJECT, check=True,
                   stdout=subprocess.DEVNULL)
    data["import_only"] = [
        measure([lean, "-s131072", control], PROJECT, base / "import.log", 0, env)
        for _ in range(args.repeat)
    ]
    print("case,expected,export_ms,lean_ms,export_plus_lean_ms,sat_ms,lean_path_mib,sat_mib"
          + (",replay_ms,total_ms,certificates" if bits else ""))
    cases = json.loads((CASES / "cases.json").read_text())
    if bits:
        cases.append(["bcd", "tests/cvdp/bcd_adder.arch", "5'd6", "5'd5"])
    for case in cases:
        for mutant in [False, True]:
            work = prepare(args.arch.resolve(), base, case, mutant, bits)
            rows = bench(work, lean, env, mutant, args.repeat, bits)
            data["samples"][work.name] = rows
            (base / "results.json").write_text(json.dumps(data, indent=2) + "\n")
            def median(fn):
                return round(statistics.median(map(fn, rows)), 2)
            extra = []
            if bits:
                extra = ["", "", ""] if mutant else [
                    median(lambda r: r["replay"]["ms"]),
                    median(lambda r: sum(r[k]["ms"] for k in ("export", "lean", "replay"))),
                    len(list(work.glob("*.lrat")))]
            print(work.name, "different" if mutant else "equal",
                  median(lambda r: r["export"]["ms"]), median(lambda r: r["lean"]["ms"]),
                  median(lambda r: r["export"]["ms"] + r["lean"]["ms"]),
                  median(lambda r: r["sat"]["ms"]),
                  median(lambda r: max(v["rss_mib"] for k, v in r.items() if k != "sat")),
                  median(lambda r: r["sat"]["rss_mib"]), *extra, sep=",", flush=True)


if __name__ == "__main__":
    main()
