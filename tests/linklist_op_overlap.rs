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

mod common;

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
    const KEEP: [&str; 9] = [
        "sig ",
        "free ",
        "delete ",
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

/// `read_data`, `write_data` and `next` next to the other ops, with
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

// ── The chain ops: insert_after, delete by handle, the one-cycle forms ──────
//
// Before these were fixed, `insert_after` on the tail left the tail register
// on the old node, `delete` freed its slot without unlinking it, `insert_tail`
// without `track tail` linked every node behind the head, and a one-cycle
// insert or delete_head did not build. The chain testbench keeps each chain
// as a list of handles and checks the links through `next` and `prev`.

/// Singly linked, every op two cycles; `delete` walks from the head.
#[test]
fn chain_ops_on_a_singly_linked_list_match_the_model_and_the_sv() {
    check(
        &["tests/linklist_chain.arch"],
        "tests/linklist_chain_tb.cpp",
        "LinkChain",
        20_000,
    );
}

/// One-cycle insert_head, insert_tail and delete_head, and no `track tail`.
#[test]
fn one_cycle_chain_ops_match_the_model_and_the_sv() {
    check(
        &["tests/linklist_chain_fast.arch"],
        "tests/linklist_chain_fast_tb.cpp",
        "LinkChainFast",
        20_000,
    );
}

/// Doubly linked: `delete` unlinks through `prev`, and `prev` is checked.
#[test]
fn chain_ops_on_a_doubly_linked_list_match_the_model_and_the_sv() {
    check(
        &["tests/linklist_chain_doubly.arch"],
        "tests/linklist_chain_doubly_tb.cpp",
        "LinkChainDoubly",
        20_000,
    );
}

#[test]
fn chain_ops_on_two_heads_match_the_model_and_the_sv() {
    check(
        &["tests/linklist_chain_heads.arch"],
        "tests/linklist_chain_heads_tb.cpp",
        "LinkChainHeads",
        20_000,
    );
}

/// Three doubly linked chains with the one-cycle ops.
#[test]
fn one_cycle_chain_ops_on_three_doubly_linked_heads_match_the_model_and_the_sv() {
    check(
        &["tests/linklist_chain_doubly_heads.arch"],
        "tests/linklist_chain_doubly_heads_tb.cpp",
        "LinkChainDoublyHeads",
        20_000,
    );
}

/// A singly linked `delete` of a node on the chain finishes in both backends.
#[test]
fn delete_of_a_node_on_the_chain_finishes() {
    check(
        &["tests/linklist_chain.arch"],
        "tests/linklist_chain_hit_tb.cpp",
        "LinkChain",
        0,
    );
}

/// A singly linked `delete` of a handle that is not on the chain is reported
/// like an index out of bounds: `arch sim` aborts, the SV assertion fails.
#[test]
fn delete_of_a_handle_that_is_not_on_the_chain_is_an_error() {
    let tb = "tests/linklist_chain_miss/tb.cpp";
    let dir = tempfile::tempdir().expect("tempdir");
    let out = Command::new(env!("CARGO_BIN_EXE_arch"))
        .args(["sim", "tests/linklist_chain.arch", "--tb", tb, "--outdir"])
        .arg(dir.path())
        .output()
        .expect("run arch sim");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.status.success(), "arch sim did not fail:\n{text}");
    assert!(
        text.contains("ARCH-ERROR: LinkChain.delete_req_handle: handle")
            && text.contains("is not on the chain"),
        "{text}"
    );
    assert!(!text.contains("PASS"), "{text}");

    common::expect_verilator_fatal(
        "tests/linklist_chain.arch",
        tb,
        "LinkChain",
        "BOUNDS VIOLATION: LinkChain._auto_bound_delete",
    );
}

/// In hardware, with the assertion off, the same request is answered once
/// and removes nothing.
#[test]
fn delete_of_a_handle_that_is_not_on_the_chain_leaves_the_list_unchanged() {
    if Command::new("verilator").arg("--version").output().is_err() {
        eprintln!("skipping: verilator not found");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let sv = dir.path().join("dut.sv");
    let built = Command::new(env!("CARGO_BIN_EXE_arch"))
        .args(["build", "tests/linklist_chain.arch", "-o"])
        .arg(&sv)
        .output()
        .expect("run arch build");
    assert!(built.status.success());
    let tb = std::fs::canonicalize("tests/linklist_chain_miss/tb.cpp").expect("testbench path");
    let compiled = Command::new("verilator")
        .current_dir(dir.path())
        .args(["--cc", "--exe", "--build", "--no-assert", "-Wno-fatal"])
        .args(["--top-module", "LinkChain", "-Mdir", "obj", "dut.sv"])
        .arg(&tb)
        .output()
        .expect("run verilator");
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let run = Command::new(dir.path().join("obj/VLinkChain"))
        .output()
        .expect("run model");
    let text = String::from_utf8_lossy(&run.stdout);
    assert!(
        text.contains("delete resp_valid pulses 1\nlength 3\nPASS"),
        "{text}"
    );
}

// ── insert_head, insert_tail and delete_head at either latency ─────────────

/// Only one-cycle ops and no `alloc`: nothing is ever in flight.
#[test]
fn one_cycle_ops_alone_match_the_model_and_the_sv() {
    check(
        &["tests/linklist_mix_fast.arch"],
        "tests/linklist_mix_tb.cpp",
        "LinkMixFast",
        10_000,
    );
}

#[test]
fn a_one_cycle_insert_tail_next_to_two_cycle_ops_matches_the_model_and_the_sv() {
    check(
        &["tests/linklist_mix_slow_head.arch"],
        "tests/linklist_mix_slow_head_tb.cpp",
        "LinkMixSlowHead",
        10_000,
    );
}

#[test]
fn mixed_latencies_on_two_heads_match_the_model_and_the_sv() {
    check(
        &["tests/linklist_mix_heads.arch"],
        "tests/linklist_mix_heads_tb.cpp",
        "LinkMixHeads",
        10_000,
    );
}

/// A two-head queue with one-cycle ops is not one of the overlapping shapes.
#[test]
fn a_one_cycle_two_head_queue_matches_the_model_and_the_sv() {
    check(
        &["tests/linklist_mix_queue.arch"],
        "tests/linklist_mix_queue_tb.cpp",
        "LinkMixQueue",
        10_000,
    );
}

// ── Handles that are not on the chain ──────────────────────────────────────
//
// `insert_after` and a doubly linked `delete` cannot tell in hardware whether
// their handle is a node of the chain. Both backends record it for checking.

fn expect_off_chain(design: &str, tb: &str, top: &str, op: &str) {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = Command::new(env!("CARGO_BIN_EXE_arch"))
        .args(["sim", design, "--tb", tb, "--outdir"])
        .arg(dir.path())
        .output()
        .expect("run arch sim");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.status.success(), "arch sim did not fail:\n{text}");
    assert!(
        text.contains(&format!("ARCH-ERROR: {top}.{op}_req_handle: handle"))
            && text.contains("is not on the chain"),
        "{text}"
    );
    // The requests before the bad one are fine, and the run gets to it.
    assert!(text.contains("before") && !text.contains("PASS"), "{text}");
    common::expect_verilator_fatal(
        design,
        tb,
        top,
        &format!("BOUNDS VIOLATION: {top}._auto_bound_{op}"),
    );
}

/// `delete` of a handle held through `alloc`, on a doubly linked list.
#[test]
fn doubly_linked_delete_of_a_handle_that_is_not_on_the_chain_is_an_error() {
    expect_off_chain(
        "tests/linklist_chain_doubly.arch",
        "tests/linklist_chain_off/delete_held.cpp",
        "LinkChainDoubly",
        "delete",
    );
}

/// `insert_after` a handle held through `alloc`, on a singly linked list.
#[test]
fn insert_after_a_handle_that_is_not_on_the_chain_is_an_error() {
    expect_off_chain(
        "tests/linklist_chain.arch",
        "tests/linklist_chain_off/insert_after_held.cpp",
        "LinkChain",
        "insert_after",
    );
}

/// `insert_after` a node of the other chain, on a two-head list.
#[test]
fn insert_after_a_node_of_another_chain_is_an_error() {
    expect_off_chain(
        "tests/linklist_chain_heads.arch",
        "tests/linklist_chain_off/insert_after_other_chain.cpp",
        "LinkChainHeads",
        "insert_after",
    );
}

/// `insert_after` a node that `delete_head` has removed.
#[test]
fn insert_after_a_deleted_node_is_an_error() {
    expect_off_chain(
        "tests/linklist_chain.arch",
        "tests/linklist_chain_off/insert_after_deleted.cpp",
        "LinkChain",
        "insert_after",
    );
}

/// A second `delete` of the same node, on a doubly linked list.
#[test]
fn doubly_linked_delete_of_a_deleted_node_is_an_error() {
    expect_off_chain(
        "tests/linklist_chain_doubly.arch",
        "tests/linklist_chain_off/delete_twice.cpp",
        "LinkChainDoubly",
        "delete",
    );
}

/// `delete` of a node of another chain, on a doubly linked three-head list
/// with one-cycle head and tail ops.
#[test]
fn doubly_linked_delete_of_a_node_of_another_chain_is_an_error() {
    expect_off_chain(
        "tests/linklist_chain_doubly_heads.arch",
        "tests/linklist_chain_off/delete_other_chain.cpp",
        "LinkChainDoublyHeads",
        "delete",
    );
}

/// `insert_after` a node whose slot was returned with `free`.
#[test]
fn insert_after_a_freed_slot_is_an_error() {
    expect_off_chain(
        "tests/linklist_chain.arch",
        "tests/linklist_chain_off/insert_after_freed.cpp",
        "LinkChain",
        "insert_after",
    );
}

/// `insert_after_req_ready` is low while the chain has no node.
#[test]
fn insert_after_waits_on_an_empty_chain() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sv = dir.path().join("dut.sv");
    for (design, want) in [
        (
            "tests/linklist_chain.arch",
            "&& !(_fl_cnt == '0) && (_len_r != '0);",
        ),
        (
            "tests/linklist_chain_heads.arch",
            "&& !(_fl_cnt == '0) && (_length_r[insert_after_req_head_idx] != '0);",
        ),
        (
            "examples/linklist_doubly.arch",
            "&& !(_fl_cnt == '0) && (_len_r != '0);",
        ),
    ] {
        let built = Command::new(env!("CARGO_BIN_EXE_arch"))
            .args(["build", design, "-o"])
            .arg(&sv)
            .output()
            .expect("run arch build");
        assert!(built.status.success());
        let text = std::fs::read_to_string(&sv).expect("read SV");
        let line = text
            .lines()
            .find(|l| l.contains("assign _ll_rdy_insert_after"))
            .unwrap_or_else(|| panic!("no insert_after ready in {design}"));
        assert!(line.ends_with(want), "{design}: {line}");
    }
}

fn check_errors(source: &str) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("l.arch");
    std::fs::write(&path, source).expect("write source");
    let out = Command::new(env!("CARGO_BIN_EXE_arch"))
        .arg("check")
        .arg(&path)
        .output()
        .expect("run arch check");
    // The report wraps long messages; put each back on one line.
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .replace('│', " ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{}{text}", if out.status.success() { "OK " } else { "" })
}

fn list_with(op: &str, latency: u32, ready: bool) -> String {
    let ready = if ready {
        "    port req_ready: out Bool;\n"
    } else {
        ""
    };
    let ports = match op {
        "alloc" => "    port resp_valid: out Bool;\n    port resp_handle: out UInt<2>;\n",
        "free" => "    port req_handle: in UInt<2>;\n",
        "delete_head" => "    port resp_valid: out Bool;\n    port resp_data: out DATA;\n",
        "delete" => "    port req_handle: in UInt<2>;\n    port resp_valid: out Bool;\n",
        "insert_after" => {
            "    port req_handle: in UInt<2>;\n    port req_data: in DATA;\n    port resp_valid: out Bool;\n    port resp_handle: out UInt<2>;\n"
        }
        _ => "    port req_data: in DATA;\n    port resp_valid: out Bool;\n    port resp_handle: out UInt<2>;\n",
    };
    format!(
        "linklist L\n  param DEPTH: const = 4;\n  param DATA: type = UInt<8>;\n  port clk: in Clock<SysDomain>;\n  port rst: in Reset<Sync>;\n  kind singly;\n  op {op}\n    latency: {latency};\n    port req_valid: in Bool;\n{ready}{ports}  end op {op}\nend linklist L\n"
    )
}

/// An op that changes the list can be refused in any cycle, so it must have
/// a `req_ready` port.
#[test]
fn an_op_that_changes_the_list_must_declare_req_ready() {
    for (op, latency) in [
        ("alloc", 1),
        ("free", 1),
        ("insert_head", 2),
        ("insert_tail", 2),
        ("insert_after", 2),
        ("delete_head", 2),
        ("delete", 2),
    ] {
        let out = check_errors(&list_with(op, latency, false));
        assert!(
            out.contains(&format!(
                "op `{op}` must declare `port req_ready: out Bool;`"
            )),
            "{op}: {out}"
        );
        let out = check_errors(&list_with(op, latency, true));
        assert!(out.starts_with("OK"), "{op}: {out}");
    }
}

/// Only the latencies the backends build are accepted.
#[test]
fn a_latency_that_is_not_built_is_an_error() {
    for (op, latency, want) in [
        ("alloc", 2, "1"),
        ("free", 2, "1"),
        ("insert_head", 3, "1 or 2"),
        ("insert_tail", 3, "1 or 2"),
        ("delete_head", 3, "1 or 2"),
        ("insert_after", 1, "2"),
        ("insert_after", 3, "2"),
        ("delete", 1, "2"),
        ("delete", 3, "2"),
        ("insert_head", 0, "1 or 2"),
    ] {
        let out = check_errors(&list_with(op, latency, true));
        assert!(
            out.contains(&format!(
                "op `{op}` has `latency: {latency}`, which is not built; use `latency: {want}`"
            )),
            "{op} {latency}: {out}"
        );
    }
    for (op, latency) in [("insert_head", 1), ("insert_tail", 1), ("delete_head", 1)] {
        let out = check_errors(&list_with(op, latency, true));
        assert!(out.starts_with("OK"), "{op} {latency}: {out}");
    }
}
