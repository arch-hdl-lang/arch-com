// Regression for arch-com#1290. A `linklist` whose `NUM_HEADS` is not a power
// of two has a `req_head_idx` port wide enough to name a head that does not
// exist. A request with such an index used to be accepted: it indexed the
// head registers out of bounds, took a pool slot and left its word where no
// delete could reach it.
//
// Such a request is now out of bounds like a `Vec` index: `arch sim` aborts,
// and the emitted SV carries one `_auto_bound_head.<op>` assertion per
// per-head op, elaborated only when `NUM_HEADS` is not a power of two.
mod common;

use std::process::Command;

const DESIGN: &str = "tests/linklist_head_bounds/LinkMultiQueue3.arch";
const TB: &str = "tests/linklist_head_bounds/tb.cpp";

fn build_sv(source: &str) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let arch = dir.path().join("Q.arch");
    let sv = dir.path().join("Q.sv");
    std::fs::write(&arch, source).expect("write source");
    let out = Command::new(env!("CARGO_BIN_EXE_arch"))
        .arg("build")
        .arg(&arch)
        .arg("-o")
        .arg(&sv)
        .output()
        .expect("run arch build");
    assert!(
        out.status.success(),
        "arch build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    std::fs::read_to_string(&sv).expect("read SV")
}

#[test]
fn arch_sim_aborts_on_a_head_index_that_names_no_head() {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = Command::new(env!("CARGO_BIN_EXE_arch"))
        .arg("sim")
        .arg(DESIGN)
        .arg("--tb")
        .arg(TB)
        .arg("--outdir")
        .arg(dir.path())
        .output()
        .expect("run arch sim");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "the run must end in an abort:\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("inserted on head 2: length=1"),
        "the in-range insert, and the idle cycle with index 3 before it, must run:\n{stdout}\n{stderr}"
    );
    assert!(
        stderr.contains(
            "ARCH-ERROR: LinkMultiQueue3.insert_tail_req_head_idx: index 3 out of bounds [0..3)"
        ),
        "expected the out-of-bounds abort:\n{stdout}\n{stderr}"
    );
    assert!(
        !stdout.contains("NOT STOPPED"),
        "the run went on past the out-of-range request:\n{stdout}"
    );
}

#[test]
fn emitted_sv_assertion_fails_on_a_head_index_that_names_no_head() {
    common::expect_verilator_fatal(
        DESIGN,
        TB,
        "LinkMultiQueue3",
        "BOUNDS VIOLATION: LinkMultiQueue3._auto_bound_head.insert_tail",
    );
}

#[test]
fn every_per_head_op_gets_an_assertion_and_other_ops_get_none() {
    let source = std::fs::read_to_string(DESIGN).expect("read design");
    let sv = build_sv(&source);
    for op in ["insert_tail", "delete_head"] {
        let line = format!(
            "{op}: assert property (@(posedge clk) disable iff (rst) \
             {op}_req_valid |-> ({op}_req_head_idx) < (NUM_HEADS))"
        );
        assert!(sv.contains(&line), "missing `{line}` in:\n{sv}");
    }
    assert_eq!(sv.matches("_auto_bound_head.").count(), 2, "{sv}");
}

#[test]
fn a_power_of_two_num_heads_does_not_fail_the_assertion() {
    // The assertion sits under a test of the parameter, so with four heads
    // the same run, which then names a real head, must finish.
    if Command::new("verilator").arg("--version").output().is_err() {
        eprintln!("skipping: verilator not found");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let source = std::fs::read_to_string(DESIGN)
        .expect("read design")
        .replace("NUM_HEADS: const = 3", "NUM_HEADS: const = 4");
    std::fs::write(dir.path().join("q.sv"), build_sv(&source)).expect("write SV");
    let tb = std::fs::canonicalize(TB).expect("testbench path");
    let built = Command::new("verilator")
        .current_dir(dir.path())
        .args(["--cc", "--exe", "--build", "--assert", "-Wno-fatal"])
        .args(["--top-module", "LinkMultiQueue3", "-Mdir", "obj", "q.sv"])
        .arg(&tb)
        .output()
        .expect("run verilator");
    assert!(
        built.status.success(),
        "verilator failed:\n{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let run = Command::new(dir.path().join("obj/VLinkMultiQueue3"))
        .output()
        .expect("run model");
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        run.status.success() && stdout.contains("NOT STOPPED: length=2"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
