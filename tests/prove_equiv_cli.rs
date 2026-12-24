use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const GOLD: &str = "tests/prove_equiv/read_first";
const GATE: &str = "tests/buf_mgr";

fn compare(gold: &Path, gate: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_arch"));
    cmd.args([
        "prove-equiv",
        "--top",
        "BufMgr",
        "--backend",
        "lean",
        "--gold",
    ])
    .arg(gold)
    .arg("--gate")
    .arg(gate);
    cmd
}

fn log(out: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn mutate(source: &str, from: &str, to: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let file = entry.unwrap().path();
        if file.extension().is_some_and(|e| e == "arch") {
            fs::copy(&file, dir.path().join(file.file_name().unwrap())).unwrap();
        }
    }
    let file = dir.path().join("buf_mgr.arch");
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(text.matches(from).count(), 1);
    fs::write(file, text.replace(from, to)).unwrap();
    dir
}

#[test]
fn requires_read_first_reference_and_exact_ports() {
    let out = compare(GATE.as_ref(), GATE.as_ref()).output().unwrap();
    assert!(
        !out.status.success() && log(&out).contains("gold BufMgr requires"),
        "{}",
        log(&out)
    );
    let gate = mutate(
        GATE,
        "port init_done:",
        "port extra: in Bool;\n  port init_done:",
    );
    let out = compare(GOLD.as_ref(), gate.path()).output().unwrap();
    assert!(
        !out.status.success() && log(&out).contains("exact BufMgr port interface"),
        "{}",
        log(&out)
    );
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn sequential_equivalence() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("proof");
    let out = compare(GOLD.as_ref(), GATE.as_ref())
        .arg("--out-dir")
        .arg(&dir)
        .output()
        .unwrap();
    let report = log(&out);
    assert!(
        out.status.success()
            && report.contains("'Equiv.sequential' depends on axioms")
            && report.contains("PROVED sequential equivalence")
            && !report.contains("sorryAx"),
        "{report}"
    );
    let proof = fs::read_to_string(dir.join("Equiv.lean")).unwrap();
    for side in ["gold", "gate"] {
        assert!(proof.contains(&format!("#yosys_import \"{side}.smt2\"")));
        assert!(dir.join(format!("{side}.smt2")).is_file());
    }
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn rejects_broken_transitions() {
    for (side, from, to) in [
        (
            GATE,
            "bypass_data_d1 <= store_data;",
            "bypass_data_d1 <= enqueue_data;",
        ),
        (
            GATE,
            "store_valid <= push;",
            "store_valid <= push and not reuse;",
        ),
        (
            GATE,
            "enqueue_ready = can_push;",
            "enqueue_ready = can_push and not reuse;",
        ),
        // Setup stock is observable even before either queue accepts traffic.
        (
            GOLD,
            "free_count_out = free_count;",
            "free_count_out = setup_done ? free_count : 15'd1;",
        ),
    ] {
        let tmp = mutate(side, from, to);
        let mut cmd = if side == GOLD {
            compare(tmp.path(), GATE.as_ref())
        } else {
            compare(GOLD.as_ref(), tmp.path())
        };
        let out = cmd.output().unwrap();
        let report = log(&out);
        assert!(
            !out.status.success()
                && !report.contains("PROVED sequential equivalence")
                && (report.contains("The prover found a counterexample")
                    || report.contains("The prover found a potentially spurious counterexample")),
            "{to}: {report}"
        );
    }
}
