// Regression for arch-com#1291. Outside the queue and stack shapes, two
// linklist ops that changed state at the same clock edge each assigned the
// free-list registers in the emitted SV, so one update was lost: a slot was
// handed out twice, the free count drifted and words went missing. `arch sim`
// ran the controllers one after the other and gave different results.
//
// These op sets now accept one state-changing op at a time. The testbench
// drives random overlapping requests against a reference model, and its
// printed responses must be the same from `arch sim` and from Verilator on
// the emitted SV.
use std::process::Command;

fn arch_sim(design: &[&str], tb: &str) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = Command::new(env!("CARGO_BIN_EXE_arch"))
        .arg("sim")
        .args(design)
        .args(["--tb", tb, "--outdir"])
        .arg(dir.path())
        .output()
        .expect("run arch sim");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success() && stdout.trim_end().ends_with("PASS"),
        "arch sim of {design:?} failed:\n{}\n{}",
        &stdout[stdout.len().saturating_sub(2000)..],
        String::from_utf8_lossy(&out.stderr)
    );
    stdout
}

/// The lines the testbench prints: one per response, then the totals.
fn trace(stdout: &str) -> Vec<&str> {
    const KEEP: [&str; 7] = [
        "sig ",
        "alloc ",
        "insert_",
        "delete_head ",
        "accepted:",
        "PASS",
        "FAIL",
    ];
    stdout
        .lines()
        .filter(|l| KEEP.iter().any(|k| l.trim_start().starts_with(k)))
        .collect()
}

fn verilator(design: &[&str], tb: &str, top: &str) -> Option<String> {
    if Command::new("verilator").arg("--version").output().is_err() {
        eprintln!("skipping the Verilator half: verilator not found");
        return None;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let sv = dir.path().join("dut.sv");
    let built = Command::new(env!("CARGO_BIN_EXE_arch"))
        .arg("build")
        .args(design)
        .arg("-o")
        .arg(&sv)
        .output()
        .expect("run arch build");
    assert!(built.status.success(), "arch build of {design:?} failed");
    let tb = std::fs::canonicalize(tb).expect("testbench path");
    let include = format!("-I{}", tb.parent().expect("tests dir").display());
    let compiled = Command::new("verilator")
        .current_dir(dir.path())
        .args(["--cc", "--exe", "--build", "--assert", "-Wno-fatal"])
        .args([
            "-CFLAGS",
            &include,
            "--top-module",
            top,
            "-Mdir",
            "obj",
            "dut.sv",
        ])
        .arg(&tb)
        .output()
        .expect("run verilator");
    assert!(
        compiled.status.success(),
        "verilator failed on {design:?}:\n{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let run = Command::new(dir.path().join(format!("obj/V{top}")))
        .output()
        .expect("run model");
    let stdout = String::from_utf8_lossy(&run.stdout).into_owned();
    assert!(
        run.status.success() && stdout.trim_end().ends_with("PASS"),
        "Verilator run of {design:?} failed:\n{}",
        &stdout[stdout.len().saturating_sub(2000)..]
    );
    Some(stdout)
}

fn check(design: &[&str], tb: &str, top: &str, lines: usize) {
    let sim = arch_sim(design, tb);
    assert!(trace(&sim).len() > lines, "the run printed too little");
    if let Some(sv) = verilator(design, tb, top) {
        assert!(
            trace(&sim) == trace(&sv),
            "arch sim and Verilator disagree on {design:?}"
        );
    }
}

#[test]
fn overlapping_ops_on_one_chain_match_the_model_and_the_sv() {
    check(
        &["tests/linklist_ops.arch"],
        "tests/linklist_ops_tb.cpp",
        "LinkOps",
        20_000,
    );
}

#[test]
fn overlapping_ops_on_two_heads_match_the_model_and_the_sv() {
    check(
        &["tests/linklist_ops_heads.arch"],
        "tests/linklist_ops_heads_tb.cpp",
        "LinkOpsHeads",
        20_000,
    );
}

/// A doubly linked list with `insert_after`, `next` and `prev`, under random
/// requests on every op. No model: the two backends must agree on every output.
#[test]
fn overlapping_ops_on_a_doubly_linked_list_match_the_sv() {
    check(
        &["examples/linklist_doubly.arch"],
        "tests/linklist_doubly_overlap_tb.cpp",
        "SchedList",
        1_000,
    );
}

/// Three heads: one value of `req_head_idx` names no head, and the ready
/// logic must not read the length registers with it.
#[test]
fn overlapping_ops_on_three_heads_match_the_model_and_the_sv() {
    check(
        &["tests/linklist_ops_heads3.arch"],
        "tests/linklist_ops_heads3_tb.cpp",
        "LinkOpsHeads3",
        20_000,
    );
}

/// The list as an instance: its ready outputs depend on its valid inputs in
/// the same cycle, and the parent has to settle through it in both backends.
#[test]
fn overlapping_ops_on_an_instance_match_the_model_and_the_sv() {
    check(
        &["tests/linklist_ops.arch", "tests/linklist_ops_top.arch"],
        "tests/linklist_ops_top_tb.cpp",
        "LinkOpsTop",
        20_000,
    );
}

/// `delete`, `read_data`, `write_data` and `next` next to the other ops, with
/// the read and write ops declared first. No model: the backends must agree.
#[test]
fn overlapping_ops_with_reads_and_writes_match_the_sv() {
    check(
        &["tests/linklist_ops_all.arch"],
        "tests/linklist_ops_all_tb.cpp",
        "LinkOpsAll",
        1_000,
    );
}

/// Two ops that are both valid in one cycle: only the op declared first is ready.
#[test]
fn the_op_declared_first_holds_the_later_ops_back() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sv = dir.path().join("dut.sv");
    let built = Command::new(env!("CARGO_BIN_EXE_arch"))
        .args(["build", "tests/linklist_ops.arch", "-o"])
        .arg(&sv)
        .output()
        .expect("run arch build");
    assert!(built.status.success());
    let sv = std::fs::read_to_string(&sv).expect("read SV");
    for line in [
        "assign _ll_idle = !(_ctrl_insert_head_busy || _ctrl_insert_tail_busy || _ctrl_delete_head_busy);",
        "assign _ll_rdy_alloc = _ll_idle && !(_fl_cnt == '0);",
        "assign _ll_rdy_free = _ll_idle && !(_ll_go_alloc) && !(_fl_cnt == CNT_W'(DEPTH));",
        "assign _ll_rdy_delete_head = _ll_idle && !(_ll_go_alloc || _ll_go_free || _ll_go_insert_head || _ll_go_insert_tail) && (_len_r != '0);",
        "assign delete_head_req_ready = _ll_rdy_delete_head;",
        "if (_ll_go_free) begin",
    ] {
        assert!(sv.contains(line), "missing `{line}` in:\n{sv}");
    }
    // Each register that every controller used to assign has the accept
    // wire of exactly one op in front of each assignment.
    assert_eq!(sv.matches("_fl_cnt <= _fl_cnt - 1'b1;").count(), 3, "{sv}");
    assert_eq!(sv.matches("_fl_cnt <= _fl_cnt + 1'b1;").count(), 2, "{sv}");
}
