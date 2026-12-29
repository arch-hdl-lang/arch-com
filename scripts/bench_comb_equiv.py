#!/usr/bin/env python3
"""Compare both engines from identical generated SV. Run on macOS or Linux."""
import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import signal
import statistics
import subprocess
import sys
import threading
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


def timed(cmd, cwd, log, budget):
    """Run one whole command in its own process group, killed at the budget.

    wait4 reports the largest resident set among the command and the children
    it waited for, so a CLI row shows the Lean process, not the wrapper."""
    with log.open("wb") as f:
        start = time.perf_counter()
        proc = subprocess.Popen(cmd, cwd=cwd, stdout=f, stderr=subprocess.STDOUT,
                                start_new_session=True)
        expired = []

        def stop():
            expired.append(True)
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        timer = threading.Timer(budget, stop)
        timer.start()
        _, status, usage = os.wait4(proc.pid, 0)
        timer.cancel()
        proc.returncode = os.waitstatus_to_exitcode(status)
        elapsed = time.perf_counter() - start
    rss = usage.ru_maxrss / (2**20 if sys.platform == "darwin" else 1024)
    return {"ms": round(1000 * elapsed, 2), "rss_mib": round(rss, 2),
            "exit": proc.returncode, "timeout": bool(expired)}


# Each engine's own final verdict line. A rejected candidate boundary prints
# neither, so it cannot be mistaken for a design mismatch.
VERDICTS = {
    "sat": ("no model found: SUCCESS!", "model found: FAIL!"),
    "auto": ("PROVED combinational equivalence", "NOT EQUIVALENT: outputs differ"),
    "slices": ("PROVED combinational equivalence", "The prover found a counterexample"),
    "lean": ("PROVED combinational equivalence", "The prover found a counterexample"),
}


def status(engine, sample, log, mutant):
    text = log.read_text(errors="replace")
    equal, different = VERDICTS[engine]
    if sample["timeout"]:
        return "timeout"
    seen = "different" if different in text else "equal" if equal in text and sample["exit"] == 0 else "inconclusive"
    if seen != "inconclusive" and seen != ("different" if mutant else "equal"):
        raise RuntimeError(f"wrong verdict {seen} in {log}")
    return seen


def end_to_end(args, base, data):
    """Time each whole flow from the same ARCH sources, discovery and retries included."""
    binary, bits = args.arch.resolve(), args.partition_bits or 4
    flows = {"auto": ["--partition", "--partition-bits", str(bits), "--auto-cuts"],
             "slices": ["--partition", "--partition-bits", str(bits)], "lean": []}
    data["budget_s"] = args.budget
    print("case,expected,engine,status,median_ms,peak_mib,discovery_ms,candidates,accepted,used,"
          "attempts,certificates,certificate_bytes,generate_ms,replay_ms")
    for case in json.loads((CASES / "auto_cases.json").read_text()):
        if args.only and case["name"] not in args.only:
            continue
        gate = CASES / f"{case['name']}.arch"
        for label, old, new in [(None, None, None)] + case["mutants"]:
            name = case["name"] + (f"-{label}" if label else "")
            source = gate
            if label:
                text = gate.read_text()
                if text.count(old) != 1:
                    raise ValueError(f"mutation site changed in {gate}: {old}")
                source = base / f"{name}.arch"
                source.write_text(text.replace(old, new))
            # SAT reads the RTL and lowering scripts of an untimed plain export.
            # No wire is kept for it and no internal equality is assumed.
            rows = {engine: [] for engine in ["sat", *flows]}
            lowering, miter = sat_script(binary, base, case["gold"], source, name, args.budget)
            for i in range(args.repeat):
                order = ["sat", *flows] if i % 2 == 0 else [*reversed(flows), "sat"]
                for engine in order:
                    work = base / f"{name}-{engine}-{i}"
                    log = base / f"{name}-{engine}-{i}.log"
                    if engine == "sat":
                        work.mkdir()
                        for stem in ["gold.sv", "gate.sv"]:
                            shutil.copy(lowering / stem, work / stem)
                        (work / "sat.ys").write_text(miter)
                        sample = timed(["yosys", "-s", "sat.ys"], work, log, args.budget)
                    else:
                        sample = timed([binary, "prove-equiv", *flows[engine], "--gold", case["gold"],
                                        "--gate", source, "--out-dir", work], ROOT, log, args.budget)
                    sample["status"] = status(engine, sample, log, bool(label))
                    # A failed or stopped run leaves partial files that prove nothing.
                    if engine != "sat" and sample["status"] == "equal":
                        certs = list(work.glob("*.lrat"))
                        sample["certificates"] = len(certs)
                        sample["certificate_bytes"] = sum(c.stat().st_size for c in certs)
                    if engine == "auto" and (work / "auto_cuts.json").is_file():
                        report = json.loads((work / "auto_cuts.json").read_text())
                        times = json.loads((work / "auto_cuts_timing.json").read_text())
                        sample.update(
                            discovery_ms=times["discovery_ms"], replay_ms=times["replay_ms"],
                            generate_ms=sum(a["lean_ms"] for a in times["attempts"]),
                            attempts=len(report["attempts"]), candidates=len(report["candidates"]),
                            accepted=len(report["accepted"]),
                            used=sum(1 for a in report["accepted"] if a["used"]))
                    rows[engine].append(sample)
            data["samples"][name] = rows
            (base / "results.json").write_text(json.dumps(data, indent=2) + "\n")
            for engine, samples in rows.items():
                states = sorted({s["status"] for s in samples})
                last = samples[-1]
                print(name, "different" if label else "equal", engine, "/".join(states),
                      round(statistics.median(s["ms"] for s in samples), 2),
                      round(statistics.median(s["rss_mib"] for s in samples), 2),
                      *("" if last.get(k) is None else last[k] for k in ["discovery_ms", "candidates", "accepted", "used", "attempts",
                                                  "certificates", "certificate_bytes", "generate_ms", "replay_ms"]),
                      sep=",", flush=True)


def sat_script(binary, base, gold, gate, name, budget):
    """The CLI's own RTL and lowering for both designs, up to the SMT export, then a miter."""
    work = base / f"{name}-lowering"
    # An untimed plain run. Only its generated RTL and scripts are used.
    timed([binary, "prove-equiv", "--comb", "--gold", gold, "--gate", gate, "--out-dir", work],
          ROOT, base / f"{name}-lowering.log", budget)
    parts = []
    for stem in ["gold", "gate"]:
        prefix, sep, _ = (work / f"{stem}.ys").read_text().partition("write_smt2 ")
        if not sep:
            raise ValueError("missing SMT export")
        parts.append(prefix + f"rename -top {stem.title()}\n")
    return work, parts[0] + "design -stash gold\n" + parts[1] + """design -copy-from gold Gold
miter -equiv -flatten Gold Gate miter
hierarchy -top miter
sat -prove trigger 0 -show-inputs -show-outputs miter
"""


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
    parser.add_argument("--auto-cuts", action="store_true",
                        help="time whole flows: discovered cuts, slices alone, unpartitioned Lean and Yosys SAT")
    parser.add_argument("--only", action="append", metavar="CASE", help="with --auto-cuts, run only this case")
    parser.add_argument("--budget", type=float, default=120, help="seconds allowed per whole flow with --auto-cuts")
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
    if args.auto_cuts:
        return end_to_end(args, base, data)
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
