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

const FMA6: &str = "tests/formal/pipelined_fma_equiv.arch";
const FMA5: &str = "tests/formal/pipelined_fma_wrong_latency_refutes.arch";
const FP2: &str = "tests/fp_v1/FpPipe.arch";
const FP3: &str = "tests/prove_equiv/FpPipe3.arch";

fn pipelines(gold: &str, gate: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_arch"));
    cmd.args(["prove-equiv", "--gold", gold, "--gate"])
        .arg(gate);
    cmd
}

#[test]
fn fixed_rate_requires_matching_ports_and_clock() {
    let out = pipelines(FMA6, FP2.as_ref()).output().unwrap();
    assert!(
        !out.status.success() && log(&out).contains("input and output names must match"),
        "{}",
        log(&out)
    );
    let tmp = tempfile::tempdir().unwrap();
    let gate = tmp.path().join("falling.arch");
    fs::write(
        &gate,
        fs::read_to_string(FP3)
            .unwrap()
            .replace("clk rising", "clk falling"),
    )
    .unwrap();
    let out = pipelines(FP2, &gate).output().unwrap();
    assert!(
        !out.status.success() && log(&out).contains("rising-edge clk"),
        "{}",
        log(&out)
    );
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn aligns_each_fp32_output() {
    for (gold, gate, expected) in [
        (
            FMA6,
            FMA5,
            &["y: gold k+6 = gate k+6", "z: gold k+6 = gate k+5"][..],
        ),
        (FP2, FP3, &["y_out: gold k+2 = gate k+3"][..]),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("proof");
        let out = pipelines(gold, gate.as_ref())
            .arg("--out-dir")
            .arg(&dir)
            .output()
            .unwrap();
        let report = log(&out);
        assert!(
            out.status.success()
                && report.contains("'Equiv.latency' depends on axioms")
                && !report.contains("sorryAx")
                && !report.contains("_native")
                && expected.iter().all(|s| report.contains(s)),
            "{report}"
        );
        let proof = fs::read_to_string(dir.join("Equiv.lean")).unwrap();
        assert!(
            proof.contains("#yosys_import \"gold.smt2\"")
                && proof.contains("#yosys_import \"gate.smt2\"")
        );
    }
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn rejects_fp32_latency_and_data_mutations() {
    for (gold, gate, from, to) in [
        (FP2, FP3, "y_out = result;", "y_out = Acc.y;"),
        (FP2, FP3, "Mul.p + b_in", "Mul.p + a_in"),
        (FMA6, FMA5, "z@5 <= fma(a, b, c);", "z@5 <= fma(a, b, a);"),
        (
            FMA6,
            FMA5,
            "fma<pipelined, 6>(a, b, c);",
            "fma<pipelined, 6>(a, c, b);",
        ),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("mutation.arch");
        let src = fs::read_to_string(gate).unwrap();
        assert_eq!(src.matches(from).count(), 1);
        fs::write(&file, src.replace(from, to)).unwrap();
        let out = pipelines(gold, &file).output().unwrap();
        let report = log(&out);
        assert!(
            !out.status.success()
                && !report.contains("PROVED")
                && report.contains("cannot align pipeline expressions"),
            "{to}: {report}"
        );
    }
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn staged_fma_matches_five_cycle_reference_and_detects_corruption() {
    // Explicitly compare a six-cycle staged FMA against a five-cycle
    // combinational FMA with output registers on both result ports.
    let tmp = tempfile::tempdir().unwrap();
    let reference = tmp.path().join("reference.arch");
    let source = fs::read_to_string(FMA5)
        .unwrap()
        .replace("pipe_reg<FP32, 6>", "pipe_reg<FP32, 5>")
        .replace("y@6 <= fma<pipelined, 6>", "y@5 <= fma");
    fs::write(&reference, source).unwrap();
    let dir = tmp.path().join("models");
    let out = pipelines(reference.to_str().unwrap(), FMA6.as_ref())
        .args(["--gate-staged-ops", "--out-dir"])
        .arg(&dir)
        .output()
        .unwrap();
    let report = log(&out);
    assert!(
        out.status.success()
            && report.contains("y: gold k+5 = gate k+6")
            && report.contains("z: gold k+5 = gate k+6")
            && !report.contains("sorryAx")
            && !report.contains("_native"),
        "{report}"
    );

    let file = dir.join("gate.sv");
    let rtl = fs::read_to_string(&file).unwrap();
    assert!(rtl.contains("module ArchF32FmaStaged6"));
    // Capture the other operand's exponent in the first register bank.
    let mutant = rtl.replace("r1__t0 <= s1__t0;", "r1__t0 <= s1__t5;");
    assert_ne!(rtl, mutant);
    fs::write(file, mutant).unwrap();
    assert!(Command::new("yosys")
        .current_dir(&dir)
        .args(["-qs", "gate.ys"])
        .status()
        .unwrap()
        .success());
    let out = Command::new("lake")
        .current_dir("proofs/lean_yosys")
        .args(["env", "lean", "-s131072"])
        .arg(dir.join("Equiv.lean"))
        .output()
        .unwrap();
    assert!(
        !out.status.success() && log(&out).contains("cannot align pipeline expressions"),
        "{}",
        log(&out)
    );
}

const STALLED: &str = "tests/pipeline_stalled.arch";
const CONTROL: &str = "tests/pipeline_wait_control.arch";
const CHAIN: &str = "tests/pipeline_wait_chain.arch";

fn transactions(gold: &str, gate: &Path) -> Command {
    let mut cmd = pipelines(gold, gate);
    cmd.arg("--transactions");
    cmd
}

#[test]
fn transaction_interface_is_checked_before_proving() {
    let tmp = tempfile::tempdir().unwrap();
    let gate = tmp.path().join("gate.arch");
    let source = fs::read_to_string(CONTROL).unwrap();
    for (from, to, reason) in [
        ("UInt<16>", "UInt<8>", "transport word widths must match"),
        (
            "valid_r <= in_valid;",
            "valid_r <= permit;",
            "must capture data_in and in_valid",
        ),
        (
            "out_valid = valid_r;",
            "out_valid = not valid_r;",
            "must drive out_valid",
        ),
        (
            "word <= Buffer.word;",
            "word <= Capture.word;",
            "bypassing the intermediate stages",
        ),
    ] {
        fs::write(&gate, source.replace(from, to)).unwrap();
        let out = transactions(STALLED, &gate).output().unwrap();
        assert!(
            !out.status.success() && log(&out).contains(reason),
            "{}",
            log(&out)
        );
    }
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_wait_depth_and_fairness() {
    let tmp = tempfile::tempdir().unwrap();
    let one = tmp.path().join("one.arch");
    fs::write(
        &one,
        fs::read_to_string(CONTROL)
            .unwrap()
            .replace("wait until ack;", ""),
    )
    .unwrap();
    for (gold, gate) in [
        (CHAIN, Path::new(CONTROL)),
        (STALLED, Path::new(CHAIN)),
        (CONTROL, one.as_path()),
    ] {
        let out = transactions(gold, gate).output().unwrap();
        let report = log(&out);
        assert!(
            out.status.success()
                && report.contains("PROVED transaction equivalence")
                && report.contains("Equiv.transaction_ids")
                && report.contains("Equiv.eventual_equivalence")
                && report.contains("Equiv.shared_equivalence")
                && report.contains("Equiv.shared_outcome")
                && report.contains("empty flush policy")
                    == (gold == CHAIN || gate == Path::new(CHAIN))
                && !report.contains("sorryAx"),
            "{gold}: {report}"
        );
    }
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_stalls_flushes_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("proof");
    let out = transactions(STALLED, CONTROL.as_ref())
        .arg("--out-dir")
        .arg(&dir)
        .output()
        .unwrap();
    let report = log(&out);
    assert!(
        out.status.success()
            && report.contains("Equiv.transaction_equivalence")
            && report.contains("Equiv.shared_prefix")
            && report.contains("Equiv.shared_cancellations")
            && report.contains("Equiv.shared_equivalence")
            && report.contains("shared flush policy")
            && !report.contains("sorryAx"),
        "{report}"
    );
    // Keep the ARCH-derived controls and the combined theorem unchanged.
    let gate = dir.join("gate.sv");
    let rtl = fs::read_to_string(&gate).unwrap();
    for (from, to) in [
        (
            "commit_word <= buffer_word;",
            "commit_word <= capture_word;",
        ),
        ("pause || buffer_fsm_busy", "buffer_fsm_busy"),
        ("if (kill_c) begin", "if (kill_a) begin"),
        ("if (kill_b) begin", "if (kill_b && !buffer_fsm_busy) begin"),
        ("if (kill_a) begin", "if (kill_a || kill_c) begin"),
        ("if (ack) begin", "if (permit) begin"),
        (
            "assign out_valid = commit_valid_r;",
            "assign out_valid = buffer_valid_r;",
        ),
    ] {
        assert!(rtl.contains(from));
        fs::write(&gate, rtl.replace(from, to)).unwrap();
        assert!(Command::new("yosys")
            .current_dir(&dir)
            .args(["-qs", "gate.ys"])
            .status()
            .unwrap()
            .success());
        let out = Command::new("lake")
            .current_dir("proofs/lean_yosys")
            .args(["env", "lean", "-s131072"])
            .arg(dir.join("Equiv.lean"))
            .output()
            .unwrap();
        let report = log(&out);
        assert!(
            !out.status.success() && report.contains("The prover found a counterexample"),
            "{to}: {report}"
        );
    }
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_shared_flush_infers_sparse_controls_and_renamed_ports() {
    let tmp = tempfile::tempdir().unwrap();
    let gate = tmp.path().join("sparse.arch");
    // Four stages versus three, with two non-flushable stages after Decode.
    let source = fs::read_to_string(CHAIN)
        .unwrap()
        .replace("data_in", "word_i")
        .replace("data_out", "word_o")
        .replace("in_valid", "push")
        .replace("out_valid", "present")
        .replace(
            "port permit:",
            "port abort_req: in Bool;\n  port retry_req: in Bool;\n  port permit:",
        )
        .replace(
            "end pipeline WaitChain",
            "  flush Decode when abort_req or retry_req;\nend pipeline WaitChain",
        );
    fs::write(&gate, source).unwrap();
    let out = transactions(CONTROL, &gate).output().unwrap();
    let report = log(&out);
    assert!(
        out.status.success()
            && report.contains("shared flush policy")
            && report.contains("Equiv.shared_equivalence")
            && report.contains("Equiv.shared_outcome")
            && !report.contains("sorryAx"),
        "{report}"
    );
}

const GOLD_TOP: &str = "tests/prove_equiv/StalledController.arch";
const GATE_TOP: &str = "tests/prove_equiv/WaitController.arch";

const PERIODIC: &str = "tests/prove_equiv/PeriodicPolicy.arch";

fn controlled(gate: &Path) -> Command {
    let mut cmd = transactions(STALLED, CONTROL.as_ref());
    cmd.args(["--gold-top", GOLD_TOP, "--gate-top"])
        .arg(gate)
        .args(["--policy", PERIODIC]);
    cmd
}

#[test]
fn transaction_controller_requires_an_independent_spec_and_both_tops() {
    let out = transactions(STALLED, CONTROL.as_ref())
        .args(["--gold-top", GOLD_TOP])
        .output()
        .unwrap();
    assert!(
        !out.status.success() && log(&out).contains("--gate-top"),
        "{}",
        log(&out)
    );
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_proof_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("proof");
    let out = controlled(GATE_TOP.as_ref())
        .arg("--out-dir")
        .arg(&dir)
        .output()
        .unwrap();
    let report = log(&out);
    assert!(
        out.status.success()
            && report.contains("PROVED both controllers refine ARCH policy")
            && !report.contains("sorryAx"),
        "{report}"
    );
    for theorem in [
        "GoldTop.implementsPolicy",
        "GateTop.implementsPolicy",
        "Controlled.prefix_equivalence",
        "Controlled.outcome",
        "Controlled.equivalence",
    ] {
        assert!(report.contains(theorem), "{report}");
    }
    for stem in ["gold", "gate", "gold_top", "gate_top"] {
        assert!(dir.join(format!("{stem}.smt2")).is_file());
    }
    // Exercise the same emitted tops through multiple counter wraps.
    if Command::new("iverilog").arg("-V").output().is_ok() {
        fs::write(
            dir.join("trace.sv"),
            include_str!("prove_equiv/controller_trace.sv"),
        )
        .unwrap();
        let out = Command::new("iverilog")
            .current_dir(&dir)
            .args([
                "-g2012",
                "-s",
                "controller_trace",
                "-o",
                "trace.vvp",
                "gold.sv",
                "gate.sv",
                "gold_top.sv",
                "gate_top.sv",
                "trace.sv",
            ])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", log(&out));
        let out = Command::new("vvp")
            .current_dir(&dir)
            .arg("trace.vvp")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", log(&out));
    }
    let source = fs::read_to_string(GATE_TOP).unwrap();
    let gate = tmp.path().join("mutant.arch");
    for (from, to) in [
        (
            "phase: UInt<2> reset rst => 0",
            "phase: UInt<2> reset rst => 1",
        ),
        ("if accept", "if in_valid"),
        ("(phase == 1)", "(phase == 2)"),
        ("kill_b <- false;", "kill_b <- discard;"),
        (
            "shadow_buffer_fsm_state <= launch and not permit;",
            "shadow_buffer_fsm_state <= launch and permit;",
        ),
        ("in_ready = ready_now;", "in_ready = not hold_input;"),
        (
            "out_valid = result_valid and not shadow_commit_fsm_state;",
            "out_valid = result_valid and permit;",
        ),
    ] {
        assert_eq!(source.matches(from).count(), 1);
        fs::write(&gate, source.replace(from, to)).unwrap();
        let out = controlled(&gate).output().unwrap();
        let report = log(&out);
        assert!(
            !out.status.success()
                && !report.contains("PROVED")
                && report.contains("The prover found a counterexample"),
            "{to}: {report}"
        );
    }
}

fn parents() -> Command {
    let mut cmd = pipelines(STALLED, CONTROL.as_ref());
    cmd.args(["--gold-top", GOLD_TOP, "--gate-top", GATE_TOP]);
    cmd
}

#[test]
fn transaction_controller_policy_arguments() {
    let out = parents().arg("--policy").output().unwrap();
    assert!(
        !out.status.success() && log(&out).contains("--policy"),
        "{}",
        log(&out)
    );
    let out = parents()
        .args(["--flush-pattern", "0100"])
        .output()
        .unwrap();
    assert!(
        !out.status.success() && log(&out).contains("unexpected argument '--flush-pattern'"),
        "{}",
        log(&out)
    );
    let out = pipelines(STALLED, CONTROL.as_ref())
        .args(["--policy", PERIODIC])
        .output()
        .unwrap();
    assert!(
        !out.status.success() && log(&out).contains("followed by its controller"),
        "{}",
        log(&out)
    );
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("width.arch");
    fs::write(
        &file,
        fs::read_to_string(PERIODIC)
            .unwrap()
            .replace("UInt<16>", "UInt<8>"),
    )
    .unwrap();
    let out = parents().arg("--policy").arg(file).output().unwrap();
    assert!(
        !out.status.success() && log(&out).contains("data_in: UInt<16>"),
        "{}",
        log(&out)
    );
}

fn check_policy(out: Output) {
    let report = log(&out);
    assert!(
        out.status.success() && !report.contains("sorryAx"),
        "{report}"
    );
    for name in [
        "Reference.faithful",
        "GoldTop.cancellation",
        "GateTop.cancellation",
        "GoldTop.refinesRTL",
        "GateTop.refinesRTL",
        "GoldTop.refines'",
        "GateTop.refines'",
        "Controlled.equivalence",
        "PROVED both controllers refine",
    ] {
        assert!(report.contains(name), "missing {name}: {report}");
    }
}

fn rejects_policy(out: Output) {
    let report = log(&out);
    assert!(
        !out.status.success()
            && !report.contains("PROVED")
            && report.contains("The prover found a counterexample"),
        "{report}"
    );
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_arch_reference() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("proof");
    check_policy(
        parents()
            .args(["--policy", PERIODIC, "--out-dir"])
            .arg(&dir)
            .output()
            .unwrap(),
    );
    // Disconnect the reference next state without changing the extracted
    // functions or either top. Only an actual transition check can see this.
    let model = dir.join("policy.smt2");
    let smt = fs::read_to_string(&model).unwrap();
    assert_eq!(smt.matches(" next_state))").count(), 1);
    fs::write(&model, smt.replace(" next_state))", " state))")).unwrap();
    rejects_policy(
        Command::new("lake")
            .current_dir("proofs/lean_yosys")
            .args(["env", "lean", "-s131072"])
            .arg(dir.join("Equiv.lean"))
            .output()
            .unwrap(),
    );

    // Both sides still agree. The independent specification changed.
    let file = tmp.path().join("changed.arch");
    fs::write(
        &file,
        fs::read_to_string(PERIODIC)
            .unwrap()
            .replace("phase == 1", "phase == 2"),
    )
    .unwrap();
    rejects_policy(parents().arg("--policy").arg(file).output().unwrap());
}

// Turn a periodic parent into a consecutive-duplicate filter, reusing its
// pipeline instance and all the real stall/wait logic.
fn duplicate_parent(pipeline: &str, parent: &str) -> String {
    let top = fs::read_to_string(parent).unwrap();
    let body = top[top.find("module ").unwrap()..]
        .replace(
            "reg phase: UInt<2> reset rst => 0;",
            "reg seen: Bool reset rst => false;\n  reg previous: UInt<16> reset rst => 0;",
        )
        .replace(
            "phase <= phase +% 1;",
            "seen <= true;\n      previous <= data_in;",
        )
        .replace("(phase == 1)", "seen and (previous == data_in)");
    format!("{}\n{body}", fs::read_to_string(pipeline).unwrap())
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_payload_history() {
    let tmp = tempfile::tempdir().unwrap();
    let gold = tmp.path().join("gold.arch");
    let gate = tmp.path().join("gate.arch");
    fs::write(&gold, duplicate_parent(STALLED, GOLD_TOP)).unwrap();
    let encoded = duplicate_parent(CONTROL, GATE_TOP)
        .replace(
            "reg previous: UInt<16> reset rst => 0;",
            "reg stored: UInt<16> reset rst => 0xFFFF;\n  let policy_previous: UInt<16> = ~stored;",
        )
        .replace("previous == data_in", "stored == (~data_in)")
        .replace("previous <= data_in;", "stored <= ~data_in;");
    let run = || {
        pipelines(gold.to_str().unwrap(), &gate)
            .args(["--policy", "tests/prove_equiv/DuplicatePolicy.arch"])
            .output()
            .unwrap()
    };
    fs::write(&gate, &encoded).unwrap();
    check_policy(run());
    // Combined pipeline + parent files select automatic extraction without flags.
    check_policy(pipelines(gold.to_str().unwrap(), &gate).output().unwrap());
    for (from, to) in [
        ("stored <= ~data_in;", "stored <= data_in;"),
        ("= ~stored;", "= stored;"),
        ("stored == (~data_in)", "stored == data_in"),
    ] {
        assert_eq!(encoded.matches(from).count(), 1);
        fs::write(&gate, encoded.replace(from, to)).unwrap();
        rejects_policy(run());
    }
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_stateless_filter() {
    let tmp = tempfile::tempdir().unwrap();
    let write = |file: &str, source: String| {
        let path = tmp.path().join(file);
        fs::write(&path, source.replace("phase == 1", "data_in == 0")).unwrap();
        path
    };
    // Unrelated counter state in the parents is invisible to the policy.
    let gold = write("gold.arch", fs::read_to_string(GOLD_TOP).unwrap());
    let gate = write("gate.arch", fs::read_to_string(GATE_TOP).unwrap());
    check_policy(
        pipelines(STALLED, CONTROL.as_ref())
            .arg("--gold-top")
            .arg(&gold)
            .arg("--gate-top")
            .arg(&gate)
            .output()
            .unwrap(),
    );
    let src = fs::read_to_string(PERIODIC).unwrap();
    let policy = write(
        "filter.arch",
        format!(
            "{}{}",
            &src[..src.find("  reg phase").unwrap()],
            &src[src.find("  comb").unwrap()..]
        ),
    );
    check_policy(
        pipelines(STALLED, CONTROL.as_ref())
            .arg("--gold-top")
            .arg(gold)
            .arg("--gate-top")
            .arg(gate)
            .arg("--policy")
            .arg(policy)
            .output()
            .unwrap(),
    );
}

// A failed obligation is followed by a bounded search from reset for the
// state Lean reported. The verdict depends on which witness the solver picks,
// so accept either one here. `prove::trace` unit-tests each verdict exactly.
#[test]
#[ignore = "requires Yosys with yosys-smtbmc, z3 and the pinned Lean toolchain"]
fn transaction_controller_failure_reports_trace() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = fs::read_to_string(GATE_TOP).unwrap();
    let run = |dir: &str, from: &str, to: &str, extra: &[&str]| {
        assert!(parent.contains(from));
        let gate = tmp.path().join(format!("{dir}.arch"));
        fs::write(&gate, parent.replace(from, to)).unwrap();
        pipelines(STALLED, CONTROL.as_ref())
            .args(["--gold-top", GOLD_TOP, "--gate-top"])
            .arg(&gate)
            .arg("--out-dir")
            .arg(tmp.path().join(dir))
            .args(extra)
            .output()
            .unwrap()
    };
    let verdict = |out: &std::process::Output, theorem: &str| {
        assert!(!out.status.success(), "{}", log(out));
        log(out)
            .lines()
            .find(|l| l.starts_with(&format!("TRACE GateTop.{theorem}:")))
            .unwrap_or_else(|| panic!("no trace verdict:\n{}", log(out)))
            .to_owned()
    };
    // The printed run: reset in cycle 0 only, and one column per cycle.
    let printed = |out: &std::process::Output, theorem: &str, cycles: &[&str], phase: &[&str]| {
        let text = log(out);
        let rows: Vec<Vec<&str>> = text
            .lines()
            .skip_while(|l| !l.starts_with(&format!("TRACE GateTop.{theorem}:")))
            .skip(1)
            .take_while(|l| !l.starts_with("TRACE "))
            .skip_while(|l| !l.contains("The run up to that cycle, one column per cycle"))
            .skip(1)
            .take_while(|l| l.starts_with("    "))
            .map(|l| l.split_whitespace().collect())
            .collect();
        let row = |name: &str| {
            rows.iter()
                .find(|r| r[0] == name)
                .unwrap_or_else(|| panic!("no {name} row:\n{text}"))
                .clone()
        };
        assert_eq!(row("cycle")[1..], *cycles, "{text}");
        let mut reset = vec!["1"];
        reset.resize(cycles.len(), "0");
        assert_eq!(row("rst")[1..], reset, "{text}");
        // Cycle 0 holds arbitrary power-on values.
        assert_eq!(row("phase")[2..], *phase, "{text}");
        // State inside the worker instance is printed by its path.
        assert!(rows.iter().any(|r| r[0].starts_with("worker.")), "{text}");
        assert!(!text.contains("no name in the design"), "{text}");
    };
    let waveform = |line: &str| {
        let path = line.split("waveform ").nth(1).expect(line);
        let vcd = fs::read_to_string(path.trim()).unwrap();
        assert!(vcd.contains("$enddefinitions") && vcd.contains("phase"));
    };

    // The wrong cancellation phase shows at the pins two cycles after reset.
    let out = run("pins", "phase == 1", "phase == 2", &[]);
    let line = verdict(&out, "pins");
    assert!(
        line.contains("the obligation fails 2 cycles after reset"),
        "{line}"
    );
    waveform(&line);
    printed(&out, "pins", &["0", "1", "2"], &["0", "1"]);
    rejects_policy(out);

    // Counting by two is a real defect, but the state Lean reports for the
    // one-step obligation has an odd count, which this design never reaches.
    // The search still finds a run on which the obligation fails.
    let out = run("advance", "phase +% 1", "phase +% 2", &[]);
    let line = verdict(&out, "advance");
    assert!(
        line.contains("the obligation fails 2 cycles after reset"),
        "{line}"
    );
    waveform(&line);
    // The count leaves reset at 0 and steps by two.
    printed(&out, "advance", &["0", "1", "2"], &["0", "2"]);

    // A register that never leaves reset can break the pins only in a state
    // no run reaches. The obligation then holds along every run.
    let dead = (
        "reg phase: UInt<2> reset rst => 0;",
        "reg phase: UInt<2> reset rst => 0;\n  reg dead: Bool reset rst => false;",
    );
    let stuck = parent.replace(dead.0, dead.1);
    let out = {
        let gate = tmp.path().join("dead.arch");
        assert!(stuck.contains("(phase == 1)"));
        fs::write(
            &gate,
            stuck.replace("(phase == 1)", "((phase == 1) or dead)"),
        )
        .unwrap();
        pipelines(STALLED, CONTROL.as_ref())
            .args(["--gold-top", GOLD_TOP, "--gate-top"])
            .arg(&gate)
            .args(["--trace-depth", "6", "--out-dir"])
            .arg(tmp.path().join("dead"))
            .output()
            .unwrap()
    };
    let line = verdict(&out, "pins");
    assert!(
        line.contains("the obligation holds at every cycle from 1 to 6 after reset"),
        "{line}"
    );
    // No run exists, so the state Lean reported is named instead.
    let text = log(&out);
    let state: Vec<&str> = text
        .lines()
        .skip_while(|l| !l.contains("The state Lean reported, by signal name:"))
        .skip(1)
        .take_while(|l| l.starts_with("    "))
        .collect();
    // `pins` is stated over one state, and the stuck flag is part of it.
    assert!(
        state[0].split_whitespace().eq(["value"])
            && state.iter().any(|l| l.split_whitespace().eq(["dead", "1"])),
        "{text}"
    );

    // One cycle is too few for the defect to show.
    let out = run(
        "shallow",
        "phase == 1",
        "phase == 2",
        &["--trace-depth", "1"],
    );
    let line = verdict(&out, "pins");
    assert!(line.contains("holds at every cycle from 1 to 1"), "{line}");
    let out = run("silent", "phase == 1", "phase == 2", &["--no-trace"]);
    assert!(
        !out.status.success() && !log(&out).contains("TRACE"),
        "{}",
        log(&out)
    );
}

// Check an independent specification against exactly the model used for equivalence.
fn check_intent(dir: &Path, spec: &str) -> Output {
    let proof = fs::read_to_string(dir.join("Equiv.lean")).unwrap();
    let file = dir.join("Intent.lean");
    fs::write(&file, proof + spec).unwrap();
    Command::new("lake")
        .current_dir("proofs/lean_yosys")
        .args(["env", "lean", "-s131072"])
        .arg(file)
        .output()
        .unwrap()
}

fn check_periodic_intent(dir: &Path) -> Output {
    check_intent(dir, include_str!("prove_equiv/PeriodicCorrect.lean"))
}

// The duplicate filter depends on payloads, so its specification quantifies
// over arbitrary accepted histories instead of counting them.
#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_duplicate_intent() {
    let tmp = tempfile::tempdir().unwrap();
    let gold = tmp.path().join("gold.arch");
    let gate = tmp.path().join("gate.arch");
    let golden = duplicate_parent(STALLED, GOLD_TOP);
    let gated = duplicate_parent(CONTROL, GATE_TOP);
    let run = |dir: &Path| {
        pipelines(gold.to_str().unwrap(), &gate)
            .arg("--out-dir")
            .arg(dir)
            .output()
            .unwrap()
    };
    let intent = |dir: &Path| check_intent(dir, include_str!("prove_equiv/DuplicateCorrect.lean"));
    fs::write(&gold, &golden).unwrap();
    fs::write(&gate, &gated).unwrap();
    let dir = tmp.path().join("proof");
    check_policy(run(&dir));
    let out = intent(&dir);
    let report = log(&out);
    assert!(
        out.status.success()
            && report.contains("Duplicate.policy_correct")
            && report.contains("Duplicate.gold_correct")
            && report.contains("Duplicate.gate_correct")
            && report.contains("Duplicate.survivors_correct")
            && report.contains("Duplicate.gold_output")
            && report.contains("Duplicate.gate_output")
            && !report.contains("sorryAx"),
        "{report}"
    );

    // Both implementations treat the reset value of `previous` as an accepted
    // zero, so they cancel a first word of zero. Equivalence must pass while
    // the independent theorem must produce a real counterexample.
    let from = "seen and (previous == data_in)";
    let to = "(seen or (data_in == 0)) and (previous == data_in)";
    assert_eq!(golden.matches(from).count(), 1);
    assert_eq!(gated.matches(from).count(), 1);
    fs::write(&gate, gated.replace(from, to)).unwrap();
    rejects_policy(run(&tmp.path().join("one_wrong")));
    fs::write(&gold, golden.replace(from, to)).unwrap();
    let both = tmp.path().join("both_wrong");
    check_policy(run(&both));
    rejects_policy(intent(&both));

    // The output specification must be checked against the actual streams.
    // An unrelated list function is rejected even though the tops are correct.
    let spec = include_str!("prove_equiv/DuplicateCorrect.lean");
    let from = "if prev = some w then keepFirst (some w) ws else";
    assert_eq!(spec.matches(from).count(), 1);
    let out = check_intent(&dir, &spec.replace(from, "if prev = some 0 then ws else"));
    assert!(
        !out.status.success() && log(&out).contains("error"),
        "{}",
        log(&out)
    );
}

// Plain `opt` resolves undefined power-up values: it folds or merges
// registers that have no reset. Every proof script must pass `-keepdc`.
// This runs without Yosys, so it also guards the scripts in CI.
#[test]
fn proof_scripts_keep_undefined_state() {
    fn visit(path: &Path, bad: &mut Vec<String>) {
        if path.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                visit(&entry.unwrap().path(), bad);
            }
        } else if path
            .extension()
            .is_some_and(|e| e == "rs" || e == "ys" || e == "sh")
        {
            let sh = path.extension().is_some_and(|e| e == "sh");
            let text = fs::read_to_string(path).unwrap().replace("\\n", "\n");
            for line in text.lines() {
                // Shell scripts chain Yosys passes on one `yosys -qp "...; opt;
                // ..."` line, so split those on `;`; .rs/.ys put one pass per line.
                let segments = if sh {
                    line.split(';').collect::<Vec<_>>()
                } else {
                    vec![line]
                };
                for seg in segments {
                    let pass = seg
                        .trim()
                        .trim_matches(|c| c == '"' || c == '\'' || c == ',');
                    if pass == "opt" || (pass.starts_with("opt ") && !pass.contains("-keepdc")) {
                        bad.push(format!("{}: {}", path.display(), line.trim()));
                    }
                }
            }
        }
    }
    let mut bad = Vec::new();
    for root in ["src/prove.rs", "src/prove", "proofs/lean_yosys"] {
        visit(Path::new(root), &mut bad);
    }
    assert!(bad.is_empty(), "use `opt -keepdc`: {bad:#?}");
}

// A register without reset powers up with an unknown value. The exported
// model must keep it as free state. Synthesis-style optimization may instead
// pick whichever constant removes the register, and can pick differently in
// each design.
#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_unreset_state_stays_free() {
    let tmp = tempfile::tempdir().unwrap();
    let gold = tmp.path().join("gold.arch");
    let gate = tmp.path().join("gate.arch");
    let reset = "reg seen: Bool reset rst => false;";
    let golden = duplicate_parent(STALLED, GOLD_TOP);
    let gated = duplicate_parent(CONTROL, GATE_TOP);
    assert_eq!(golden.matches(reset).count(), 1);
    assert_eq!(gated.matches(reset).count(), 1);
    let run = |dir: &Path, policy: bool| {
        let mut cmd = pipelines(gold.to_str().unwrap(), &gate);
        if policy {
            cmd.args(["--policy", "tests/prove_equiv/DuplicatePolicy.arch"]);
        }
        cmd.arg("--out-dir").arg(dir).output().unwrap()
    };
    // Extraction supports only registers with a reset, so it stops early.
    let unsupported = |out: Output| {
        let report = log(&out);
        assert!(
            !out.status.success() && !report.contains("PROVED"),
            "{report}"
        );
    };
    // The flag must remain a state bit in the exported transition system.
    let free = |dir: &Path, top: &str, net: &str| {
        let model = fs::read_to_string(dir.join(top)).unwrap();
        let line = model
            .lines()
            .find(|l| l.starts_with("(define-fun") && l.contains(&format!("_n {net}|")))
            .unwrap_or_else(|| panic!("{net} missing from {top}"));
        assert!(
            !line.ends_with("Bool true)") && !line.ends_with("Bool false)"),
            "{net} was folded to a constant: {line}"
        );
    };

    // For either common power-up value these parents disagree on a first
    // word of zero: gold cancels it exactly when the gate keeps it.
    fs::write(&gold, golden.replace(reset, "reg seen: Bool reset none;")).unwrap();
    let inverted = gated
        .replace(
            reset,
            "reg seen_n: Bool reset none;\n  let policy_seen: Bool = not seen_n;",
        )
        .replace("seen <= true;", "seen_n <= false;")
        .replace("seen and (previous", "(not seen_n) and (previous");
    assert!(inverted.contains("seen_n <= false;") && inverted.contains("(not seen_n) and"));
    fs::write(&gate, &inverted).unwrap();
    let dir = tmp.path().join("inverted");
    rejects_policy(run(&dir, true));
    free(&dir, "gold_top.smt2", "seen");
    free(&dir, "gate_top.smt2", "seen_n");
    unsupported(run(&tmp.path().join("inverted_extract"), false));

    // The same unreset flag in both parents still depends on power-up state.
    fs::write(&gate, gated.replace(reset, "reg seen: Bool reset none;")).unwrap();
    let dir = tmp.path().join("shared");
    rejects_policy(run(&dir, true));
    free(&dir, "gold_top.smt2", "seen");
    free(&dir, "gate_top.smt2", "seen");
    unsupported(run(&tmp.path().join("shared_extract"), false));
}

fn power_up(gold: &Path, gate: &Path, dir: &Path) -> Command {
    let mut cmd = pipelines(gold.to_str().unwrap(), gate);
    cmd.arg("--power-up").arg("--out-dir").arg(dir);
    cmd
}

fn power_up_proved(out: Output, edges: &str) {
    let report = log(&out);
    assert!(
        out.status.success() && !report.contains("sorryAx") && !report.contains("NOT PROVED"),
        "{report}"
    );
    for name in [
        "'GoldPower.independent' depends on axioms",
        "'GatePower.independent' depends on axioms",
        &format!("PROVED power-up independence of both controllers via Lean after {edges}"),
    ] {
        assert!(report.contains(name), "missing {name}: {report}");
    }
}

// Every named step must be reported, and no other step may fail.
fn power_up_rejected(out: Output, steps: &[&str]) {
    let report = log(&out);
    assert!(
        !out.status.success()
            && !report.contains("\nPROVED")
            && report.contains("The prover found a counterexample"),
        "{report}"
    );
    let failed: Vec<&str> = report
        .lines()
        .filter_map(|l| l.strip_prefix("NOT PROVED "))
        .filter_map(|l| l.split(':').next())
        .collect();
    assert_eq!(failed, steps, "{report}");
}

// The search after a failed check prints one line per top and finding.
// Every waveform it names must exist.
fn impact(out: &Output, top: &str) -> Vec<String> {
    let prefix = format!("IMPACT {top}: ");
    let lines: Vec<String> = log(out)
        .lines()
        .filter_map(|l| l.strip_prefix(&prefix))
        .map(str::to_owned)
        .collect();
    for line in &lines {
        if let Some((_, vcd)) = line.split_once("waveform ") {
            assert!(Path::new(vcd).is_file(), "missing {vcd}");
        }
    }
    lines
}

// Both tops reach a cycle where the internal kill and then a port differ.
fn impact_differs(out: &Output) {
    for top in ["Gold", "Gate"] {
        let lines = impact(out, top);
        assert!(
            lines.len() == 2
                && lines[0].contains("kill_a of ")
                && lines[0].contains(" differs in cycle ")
                && lines[1].starts_with("at the ports, ")
                && lines[1].contains(" differs in cycle "),
            "{top}: {lines:?}"
        );
    }
}

// Replay a saved power-up proof after weakening or strengthening one clause.
fn replay_power_up(dir: &Path, from: &str, to: &str) -> Output {
    let proof = fs::read_to_string(dir.join("PowerUp.lean")).unwrap();
    assert!(proof.contains(from), "missing {from}");
    let file = dir.join("Mutated.lean");
    fs::write(&file, proof.replace(from, to)).unwrap();
    Command::new("lake")
        .current_dir("proofs/lean_yosys")
        .args(["env", "lean", "-s131072"])
        .arg(file)
        .output()
        .unwrap()
}

const SEEN: &str = "reg seen: Bool reset rst => false;";
const PREVIOUS: &str = "reg previous: UInt<16> reset rst => 0;";
const GUARDED: &str = "reg previous: UInt<16> guard seen reset none;";

#[test]
fn power_up_arguments() {
    let out = parents().args(["--reset-cycles", "2"]).output().unwrap();
    assert!(
        !out.status.success() && log(&out).contains("--power-up"),
        "{}",
        log(&out)
    );
    let out = parents()
        .args(["--power-up-when", "data_out=out_valid"])
        .output()
        .unwrap();
    assert!(
        !out.status.success() && log(&out).contains("--power-up"),
        "{}",
        log(&out)
    );
    let out = parents()
        .args(["--power-up", "--power-up-when", "data_out"])
        .output()
        .unwrap();
    assert!(
        !out.status.success() && log(&out).contains("expected OUT=VALID"),
        "{}",
        log(&out)
    );
    let out = parents()
        .args(["--power-up", "--reset-cycles", "0"])
        .output()
        .unwrap();
    assert!(
        !out.status.success() && log(&out).contains("--reset-cycles"),
        "{}",
        log(&out)
    );
    let out = parents()
        .args(["--power-up", "--policy", PERIODIC])
        .output()
        .unwrap();
    assert!(
        !out.status.success() && log(&out).contains("cannot be used with"),
        "{}",
        log(&out)
    );
    let out = pipelines(STALLED, CONTROL.as_ref())
        .arg("--power-up")
        .output()
        .unwrap();
    assert!(
        !out.status.success() && log(&out).contains("needs both controller tops"),
        "{}",
        log(&out)
    );
}

// Two runs of one top start from unrelated power-up states and read equal
// inputs. After reset their control outputs and valid payloads must agree.
#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_power_up_independence() {
    let tmp = tempfile::tempdir().unwrap();
    let gold = tmp.path().join("gold.arch");
    let gate = tmp.path().join("gate.arch");
    let golden = duplicate_parent(STALLED, GOLD_TOP);
    let gated = duplicate_parent(CONTROL, GATE_TOP);
    for text in [&golden, &gated] {
        assert_eq!(text.matches(SEEN).count(), 1);
        assert_eq!(text.matches(PREVIOUS).count(), 1);
    }
    let mut case = 0;
    let mut run = |golden: &str, gated: &str| {
        fs::write(&gold, golden).unwrap();
        fs::write(&gate, gated).unwrap();
        case += 1;
        let dir = tmp.path().join(case.to_string());
        (power_up(&gold, &gate, &dir).output().unwrap(), dir)
    };

    // The unmodified counter tops and duplicate filters reset every register.
    power_up_proved(
        parents()
            .arg("--power-up")
            .arg("--out-dir")
            .arg(tmp.path().join("periodic"))
            .output()
            .unwrap(),
        "1 reset edge\n",
    );
    power_up_proved(run(&golden, &gated).0, "1 reset edge\n");

    // An unreset flag decides whether a first word of zero is canceled.
    let unreset = "reg seen: Bool reset none;";
    let (out, _) = run(
        &golden.replace(SEEN, unreset),
        &gated.replace(SEEN, unreset),
    );
    // Both tops have a run in which the kill and then a port differ.
    impact_differs(&out);
    power_up_rejected(out, &["GoldPower.settle_seen", "GatePower.settle_seen"]);
    // A longer reset does not help a register that reset never writes.
    fs::write(&gold, golden.replace(SEEN, unreset)).unwrap();
    fs::write(&gate, gated.replace(SEEN, unreset)).unwrap();
    let long = power_up(&gold, &gate, &tmp.path().join("long"))
        .args(["--reset-cycles", "2"])
        .output()
        .unwrap();
    impact_differs(&long);
    // Nothing is compared while reset is still high.
    for line in impact(&long, "Gold") {
        let cycle = line.split(" differs in cycle ").nth(1).unwrap();
        let cycle: u32 = cycle.split(',').next().unwrap().parse().unwrap();
        assert!(cycle >= 2, "{line}");
    }
    power_up_rejected(long, &["GoldPower.settle_seen", "GatePower.settle_seen"]);
    // The search is a diagnostic and can be switched off.
    let quiet = power_up(&gold, &gate, &tmp.path().join("quiet"))
        .arg("--no-trace")
        .output()
        .unwrap();
    assert!(!log(&quiet).contains("IMPACT"), "{}", log(&quiet));
    power_up_rejected(quiet, &["GoldPower.settle_seen", "GatePower.settle_seen"]);

    // The same holds for an inverted flag. Both tops are always reported.
    let inverted = gated
        .replace(SEEN, "reg seen_n: Bool reset none;")
        .replace("seen <= true;", "seen_n <= false;")
        .replace("seen and (previous", "(not seen_n) and (previous");
    assert!(inverted.contains("seen_n <= false;") && inverted.contains("(not seen_n) and"));
    let (out, _) = run(&golden.replace(SEEN, unreset), &inverted);
    power_up_rejected(out, &["GoldPower.settle_seen", "GatePower.settle_seen_n"]);

    // The stored word has no reset but is only read once `seen` is set.
    let (out, dir) = run(
        &golden.replace(PREVIOUS, GUARDED),
        &gated.replace(PREVIOUS, GUARDED),
    );
    power_up_proved(out, "1 reset edge\n");
    // Comparing the guarded register outright fails: the mask is needed.
    let mask = "((«n_seen» a1 = true ∨ «n_seen» b1 = true) → «n_previous» a1 = «n_previous» b1)";
    let strict = replay_power_up(&dir, mask, "(«n_previous» a1 = «n_previous» b1)");
    assert!(
        !strict.status.success() && log(&strict).contains("counterexample"),
        "{}",
        log(&strict)
    );
    // Without the annotation the register must be equal outright.
    let plain = "reg previous: UInt<16> reset none;";
    let (out, _) = run(
        &golden.replace(PREVIOUS, plain),
        &gated.replace(PREVIOUS, plain),
    );
    // The relation is stricter than the property: no output ever differs.
    for top in ["Gold", "Gate"] {
        let lines = impact(&out, top);
        assert!(
            lines.len() == 1 && lines[0].starts_with("no compared output of "),
            "{top}: {lines:?}"
        );
    }
    power_up_rejected(
        out,
        &["GoldPower.settle_previous", "GatePower.settle_previous"],
    );

    // Decoding the stored word through its guard also satisfies the
    // unchanged refinement proof, whose reset theorem needs fixed state.
    let view = format!("{GUARDED}\n  let policy_previous: UInt<16> = seen ? previous : 0;");
    fs::write(&gold, golden.replace(PREVIOUS, &view)).unwrap();
    fs::write(&gate, gated.replace(PREVIOUS, &view)).unwrap();
    check_policy(
        pipelines(gold.to_str().unwrap(), &gate)
            .args(["--policy", "tests/prove_equiv/DuplicatePolicy.arch"])
            .output()
            .unwrap(),
    );
}

// Each clause of the property and each proof step must decide an outcome.
// The reset premise follows the declared level, and an asynchronous reset is
// checked on the clocked model that Yosys builds for it.
#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_power_up_reset_kinds() {
    let tmp = tempfile::tempdir().unwrap();
    let gold = tmp.path().join("gold.arch");
    let gate = tmp.path().join("gate.arch");
    let unreset = "reg seen: Bool reset none;";
    for (case, (kind, held)) in [
        ("Reset<Async>", "true"),
        ("Reset<Sync, Low>", "false"),
        ("Reset<Async, Low>", "false"),
    ]
    .into_iter()
    .enumerate()
    {
        let golden = duplicate_parent(STALLED, GOLD_TOP).replace("Reset<Sync>", kind);
        let gated = duplicate_parent(CONTROL, GATE_TOP).replace("Reset<Sync>", kind);
        assert!(golden.matches(kind).count() == 2 && gated.matches(kind).count() == 2);
        let run = |name: &str, from: &str, to: &str, edges: &str| {
            fs::write(&gold, golden.replace(from, to)).unwrap();
            fs::write(&gate, gated.replace(from, to)).unwrap();
            let dir = tmp.path().join(format!("{name}{case}"));
            let out = power_up(&gold, &gate, &dir)
                .args(["--reset-cycles", edges])
                .output()
                .unwrap();
            (out, dir)
        };

        // The guard is itself a reset register and the stored word is not.
        let (out, dir) = run("guarded", PREVIOUS, GUARDED, "1");
        power_up_proved(out, "1 reset edge\n");
        let proof = fs::read_to_string(dir.join("PowerUp.lean")).unwrap();
        assert!(proof.contains(&format!("reset : ∀ k, k < 1 → n_rst (x k) = {held}")));
        // Registers that Yosys moves for an asynchronous reset keep their names.
        assert!(proof.contains("theorem settle_seen ") && !proof.contains("theorem settle__auto"));
        // Holding `rst` at the other level resets nothing.
        let level = format!("(on0 : n_rst a0 = {held})");
        let other = level.replace(held, if held == "true" { "false" } else { "true" });
        let released = replay_power_up(&dir, &level, &other);
        assert!(
            !released.status.success() && log(&released).contains("counterexample"),
            "{}",
            log(&released)
        );

        let (out, _) = run("seen", SEEN, unreset, "1");
        // The search for an output difference holds `rst` at the same level.
        let (on, off) = if held == "true" {
            ("high", "low")
        } else {
            ("low", "high")
        };
        let report = log(&out);
        for line in [
            "IMPACT Gate: worker.kill_a of WaitController differs in cycle 1".to_owned(),
            format!("Reset is {on} in the first 1 cycle(s), counted from 0, and {off} afterwards."),
        ] {
            assert!(report.contains(&line), "missing {line}: {report}");
        }
        power_up_rejected(out, &["GoldPower.settle_seen", "GatePower.settle_seen"]);
        if kind == "Reset<Async, Low>" {
            power_up_proved(run("clean", "", "", "2").0, "2 reset edges\n");
            let (out, _) = run("plain", PREVIOUS, "reg previous: UInt<16> reset none;", "1");
            power_up_rejected(
                out,
                &["GoldPower.settle_previous", "GatePower.settle_previous"],
            );
        }
    }
}

/// Rename the clock, reset and outputs of a top and leave the pipeline alone.
fn renamed_parent(top: &str) -> String {
    let (pipeline, body) = top.split_at(top.rfind("\nmodule ").unwrap());
    let mut body = body.to_owned();
    for (from, to) in [
        ("port clk:", "port clock_i:"),
        ("seq on clk rising", "seq on clock_i rising"),
        ("clk <- clk;", "clk <- clock_i;"),
        ("port rst:", "port clear:"),
        ("reset rst =>", "reset clear =>"),
        ("rst <- rst;", "rst <- clear;"),
        ("port in_ready: out", "port take: out"),
        ("in_ready = ready_now;", "take = ready_now;"),
        ("port data_out: out", "port word: out"),
        ("data_out -> data_out;", "data_out -> word;"),
        ("port out_valid: out", "port live: out"),
    ] {
        assert!(body.contains(from), "missing {from}");
        body = body.replace(from, to);
    }
    let body = body
        .replace("out_valid -> out_valid;", "out_valid -> live;")
        .replace("out_valid = result_valid", "live = result_valid");
    assert!(!body.contains("out_valid = ") && !body.contains("-> out_valid;"));
    format!("{pipeline}{body}")
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_power_up_port_names() {
    let tmp = tempfile::tempdir().unwrap();
    let gold = tmp.path().join("gold.arch");
    let gate = tmp.path().join("gate.arch");
    let golden = renamed_parent(&duplicate_parent(STALLED, GOLD_TOP));
    let gated = renamed_parent(&duplicate_parent(CONTROL, GATE_TOP));
    // The stored word becomes an output with its own valid.
    let exported = |top: &str| {
        let top = top
            .replace(
                "  reg seen:",
                "  port stored: out UInt<16>;\n  port stored_valid: out Bool;\n  reg seen:",
            )
            .replace(
                "    take = ready_now;\n",
                "    take = ready_now;\n    stored = previous;\n    stored_valid = seen;\n",
            )
            .replace(
                "reg previous: UInt<16> reset clear => 0;",
                "reg previous: UInt<16> guard seen reset none;",
            );
        assert!(top.matches("stored").count() == 4 && top.contains("guard seen"));
        top
    };
    let run = |name: &str, tops: [&str; 2], pairs: &[&str]| {
        fs::write(&gold, tops[0]).unwrap();
        fs::write(&gate, tops[1]).unwrap();
        let dir = tmp.path().join(name);
        let mut cmd = power_up(&gold, &gate, &dir);
        for pair in pairs {
            cmd.args(["--power-up-when", pair]);
        }
        (cmd.output().unwrap(), dir)
    };

    let (out, dir) = run("renamed", [&golden, &gated], &["word=live"]);
    let report = log(&out);
    power_up_proved(out, "1 reset edge\n");
    assert!(
        report.contains(
            "WaitController: from any two power-up states with equal inputs, take, live and \
             the ingress kill agree on every later cycle, and word agrees whenever live is high."
        ),
        "{report}"
    );
    let proof = fs::read_to_string(dir.join("PowerUp.lean")).unwrap();
    assert!(proof.contains("reset : ∀ k, k < 1 → n_clear (x k) = true"));
    assert!(proof.contains("(n_live a = true → n_word a = n_word b)"));
    // Releasing the renamed reset on the first edge resets nothing.
    let released = replay_power_up(
        &dir,
        "(on0 : n_clear a0 = true)",
        "(on0 : n_clear a0 = false)",
    );
    assert!(
        !released.status.success() && log(&released).contains("counterexample"),
        "{}",
        log(&released)
    );

    // Without a pairing the renamed payload is compared on every cycle.
    let (out, dir) = run("every", [&golden, &gated], &[]);
    power_up_proved(out, "1 reset edge\n");
    let proof = fs::read_to_string(dir.join("PowerUp.lean")).unwrap();
    assert!(proof.contains("  n_word a = n_word b ∧\n") && !proof.contains("n_live a = true →"));

    let tops = [exported(&golden), exported(&gated)];
    let tops = [tops[0].as_str(), tops[1].as_str()];
    let (out, _) = run("exported", tops, &["word=live", "stored=stored_valid"]);
    let report = log(&out);
    power_up_proved(out, "1 reset edge\n");
    assert!(
        report.contains("take, live, stored_valid and the ingress kill agree")
            && report.contains("and stored agrees whenever stored_valid is high."),
        "{report}"
    );
    // An extra output is compared on every cycle unless it is paired, and
    // the stored word is free until `seen` is set.
    let (out, _) = run("unpaired", tops, &["word=live"]);
    let report = log(&out);
    assert!(!out.status.success(), "{report}");
    for name in [
        "NOT PROVED GoldPower.observe",
        "NOT PROVED GatePower.observe",
        "IMPACT Gold: stored of StalledController differs in cycle 1",
        "IMPACT Gate: stored of WaitController differs in cycle 1",
    ] {
        assert!(report.contains(name), "missing {name}: {report}");
    }

    for (pairs, reason) in [
        (["absent=live"].as_slice(), "absent is not an output of"),
        (
            &["word=word"],
            "word, the valid of word, is not a Bool output of",
        ),
        (&["word=live", "word=take"], "output word is paired twice"),
        (
            &["word=live", "stored=stored_valid", "stored_valid=live"],
            "stored_valid, the valid of stored, is not compared on every cycle",
        ),
    ] {
        let (out, _) = run(&format!("bad{}", reason.len()), tops, pairs);
        let report = log(&out);
        assert!(!out.status.success() && report.contains(reason), "{report}");
    }
    // A second reset input leaves the held one undetermined.
    let second = gated.replace(
        "  port take: out",
        "  port other: in Reset<Sync>;\n  port take: out",
    );
    let (out, _) = run("second", [&golden, &second], &["word=live"]);
    let report = log(&out);
    assert!(
        !out.status.success()
            && report.contains("expected one reset input in WaitController, found a second, other"),
        "{report}"
    );
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_power_up_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    let gold = tmp.path().join("gold.arch");
    let gate = tmp.path().join("gate.arch");
    let golden = duplicate_parent(STALLED, GOLD_TOP);
    let gated = duplicate_parent(CONTROL, GATE_TOP);
    fs::write(&gate, &gated).unwrap();
    let mut case = 0;
    let mut run = |golden: &str, args: &[&str]| {
        fs::write(&gold, golden).unwrap();
        case += 1;
        let dir = tmp.path().join(case.to_string());
        (
            power_up(&gold, &gate, &dir).args(args).output().unwrap(),
            dir,
        )
    };

    // A guard that does not cover the read: the kill depends on power-up
    // state, and so does the pipeline state on the next edge.
    let unmasked = golden
        .replace(PREVIOUS, GUARDED)
        .replace("seen and (previous == data_in)", "(previous == data_in)");
    assert!(unmasked.contains("accept and (previous == data_in)"));
    let (out, dir) = run(&unmasked, &[]);
    power_up_rejected(
        out,
        &[
            "GoldPower.keep_transport_capture_valid_r",
            "GoldPower.observe",
        ],
    );
    // Without the kill clause only the later pipeline divergence remains.
    let kill = "  «n_transport.kill_a» a = «n_transport.kill_a» b ∧\n";
    assert_eq!(
        log(&replay_power_up(&dir, "", ""))
            .matches("counterexample")
            .count(),
        2
    );
    assert_eq!(
        log(&replay_power_up(&dir, kill, ""))
            .matches("counterexample")
            .count(),
        1
    );

    // A never-written register behind a guard that is never set stays free.
    let junk = |data: &str| {
        let text = golden
            .replace("data_out -> data_out;", "data_out -> pipe_data;")
            .replace("out_valid -> out_valid;", "out_valid -> pipe_valid;")
            .replace(
                SEEN,
                &format!(
                    "{SEEN}
  let never: Bool = false;
  reg junk: UInt<16> guard never reset none;
  wire pipe_data: UInt<16>;
  wire pipe_valid: Bool;
  seq on clk rising
    junk <= junk;
  end seq
  comb
    out_valid = pipe_valid;
    data_out = {data};
  end comb"
                ),
            );
        assert!(text.contains("-> pipe_data;") && text.contains("-> pipe_valid;"));
        text
    };
    let payload = "  (n_out_valid a = true → n_data_out a = n_data_out b) ∧\n";
    // It corrupts valid payloads. Only the data_out clause sees that.
    let (out, dir) = run(&junk("pipe_data ^ junk"), &[]);
    let lines = impact(&out, "Gold");
    assert!(
        lines.len() == 1 && lines[0].starts_with("data_out while out_valid is high of "),
        "{lines:?}"
    );
    assert!(impact(&out, "Gate").is_empty());
    power_up_rejected(out, &["GoldPower.observe"]);
    let blind = replay_power_up(&dir, payload, "");
    assert!(
        blind.status.success() && !log(&blind).contains("sorryAx"),
        "{}",
        log(&blind)
    );
    // It is visible only while out_valid is low, which the property permits.
    let (out, dir) = run(&junk("pipe_valid ? pipe_data : junk"), &[]);
    power_up_proved(out, "1 reset edge\n");
    // Without its guard the relation rejects the register, and the search
    // must still honor the out_valid qualification and stay silent.
    let bare = junk("pipe_valid ? pipe_data : junk").replace(" guard never", "");
    assert!(bare.contains("reg junk: UInt<16> reset none;"));
    let (out, _) = run(&bare, &[]);
    let lines = impact(&out, "Gold");
    assert!(
        lines.len() == 1 && lines[0].starts_with("no compared output of "),
        "{lines:?}"
    );
    power_up_rejected(out, &["GoldPower.settle_junk"]);
    let unqualified = replay_power_up(&dir, payload, "  (n_data_out a = n_data_out b) ∧\n");
    assert!(
        !unqualified.status.success() && log(&unqualified).contains("counterexample"),
        "{}",
        log(&unqualified)
    );

    // `seen` copies a reset register, so it settles on the second edge.
    let delayed = golden
        .replace(
            SEEN,
            "reg seen: Bool reset none;
  reg armed: Bool reset rst => false;
  seq on clk rising
    seen <= armed;
  end seq",
        )
        .replace("seen <= true;", "armed <= true;");
    assert!(delayed.contains("armed <= true;"));
    let (out, _) = run(&delayed, &[]);
    power_up_rejected(out, &["GoldPower.settle_seen"]);
    let (out, _) = run(&delayed, &["--reset-cycles", "2"]);
    power_up_proved(out, "2 reset edges\n");
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_extract_and_check_intent() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("proof");
    let out = parents().arg("--out-dir").arg(&dir).output().unwrap();
    assert!(log(&out).contains("extracted gold policy"), "{}", log(&out));
    check_policy(out);
    let out = check_periodic_intent(&dir);
    let report = log(&out);
    assert!(
        out.status.success()
            && report.contains("Periodic.policy_correct")
            && report.contains("Periodic.gold_correct")
            && report.contains("Periodic.gate_correct")
            && !report.contains("sorryAx"),
        "{report}"
    );

    let gold = tmp.path().join("gold.arch");
    let gate = tmp.path().join("gate.arch");
    let source = fs::read_to_string(GOLD_TOP)
        .unwrap()
        .replace("discard", "cancel_word")
        .replace("accept", "admit")
        .replace("ready_now", "can_take");
    let run = |dir: &Path| {
        pipelines(STALLED, CONTROL.as_ref())
            .arg("--gold-top")
            .arg(&gold)
            .arg("--gate-top")
            .arg(&gate)
            .arg("--out-dir")
            .arg(dir)
            .output()
            .unwrap()
    };
    fs::write(&gold, source.replace("phase == 1", "phase == 2")).unwrap();
    fs::write(&gate, fs::read_to_string(GATE_TOP).unwrap()).unwrap();
    rejects_policy(run(&tmp.path().join("one_wrong")));

    // Both implementations agree on the wrong offset. Equivalence must pass
    // while the independent theorem must produce a real counterexample.
    fs::write(
        &gate,
        fs::read_to_string(GATE_TOP)
            .unwrap()
            .replace("phase == 1", "phase == 2"),
    )
    .unwrap();
    let both = tmp.path().join("both_wrong");
    check_policy(run(&both));
    rejects_policy(check_periodic_intent(&both));

    // This is identical on accepted words but asserts kill during bubbles.
    // Only checking the specialized transfer logic would miss the defect.
    fs::write(
        &gold,
        source.replace("admit and (phase == 1)", "(not admit) or (phase == 1)"),
    )
    .unwrap();
    fs::write(&gate, fs::read_to_string(GATE_TOP).unwrap()).unwrap();
    rejects_policy(run(&tmp.path().join("bubble")));

    // Timing inputs may not become hidden arguments of an extracted policy.
    fs::write(&gold, source.replace("if admit", "if in_valid")).unwrap();
    let out = run(&tmp.path().join("stall"));
    assert!(
        !out.status.success()
            && log(&out).contains("cannot extract a transaction policy")
            && !log(&out).contains("PROVED"),
        "{}",
        log(&out)
    );
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_extract_from_wait_top() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("proof");
    let out = pipelines(CONTROL, STALLED.as_ref())
        .args(["--gold-top", GATE_TOP, "--gate-top", GOLD_TOP, "--out-dir"])
        .arg(&dir)
        .output()
        .unwrap();
    check_policy(out);
    let model = fs::read_to_string(dir.join("policy.smt2")).unwrap();
    let regs: Vec<_> = model
        .lines()
        .filter_map(|s| s.strip_prefix("; yosys-smt2-register "))
        .collect();
    assert_eq!(regs, ["phase 2"]);
}

#[test]
fn combinational_rejects_missing_ports_state_and_ambiguous_roots() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("gate.arch");
    let gold = "tests/prove_equiv/comb/gray.arch";
    let src = fs::read_to_string(gold).unwrap();
    for (mutant, why) in [
        (
            src.replace("gray_out", "different"),
            "combinational port names",
        ),
        (
            format!("{src}\n{}", src.replace("GrayBits", "Other")),
            "one combinational root",
        ),
        (
            src.replace("  comb", "  port clk: in Clock<SysDomain>;\n  comb"),
            "cannot have clocks",
        ),
    ] {
        fs::write(&file, mutant).unwrap();
        let out = pipelines(gold, &file).output().unwrap();
        assert!(
            !out.status.success() && log(&out).contains(why),
            "{}",
            log(&out)
        );
    }
    let out = pipelines(FP3, FP3.as_ref()).arg("--comb").output().unwrap();
    assert!(
        !out.status.success() && log(&out).contains("expected combinational ARCH modules"),
        "{}",
        log(&out)
    );
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn combinational_existing_designs_and_mutations() {
    let cases: Vec<[String; 4]> =
        serde_json::from_str(include_str!("prove_equiv/comb/cases.json")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    for [name, gold, old, new] in cases {
        let gate = Path::new("tests/prove_equiv/comb").join(format!("{name}.arch"));
        let dir = tmp.path().join(&name);
        let out = pipelines(&gold, &gate)
            .arg("--out-dir")
            .arg(&dir)
            .output()
            .unwrap();
        let report = log(&out);
        assert!(
            out.status.success()
                && report.contains("PROVED combinational equivalence")
                && report.contains("Equiv.combinational")
                && !report.contains("sorryAx"),
            "{name}: {report}"
        );
        if name == "add" {
            let proof = fs::read_to_string(dir.join("Equiv.lean")).unwrap();
            assert!(proof.contains("output_carry_out") && proof.contains("output_sum"));
        }
        let source = fs::read_to_string(&gate).unwrap();
        assert_eq!(source.matches(&old).count(), 1);
        let mutant = tmp.path().join("mutant.arch");
        fs::write(&mutant, source.replace(&old, &new)).unwrap();
        let out = pipelines(&gold, &mutant).arg("--comb").output().unwrap();
        let report = log(&out);
        assert!(
            !out.status.success()
                && report.contains("The prover found a counterexample")
                && !report.contains("PROVED"),
            "{name}: {report}"
        );
    }
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn combinational_hierarchy_signed_comparison_and_width_checks() {
    let tmp = tempfile::tempdir().unwrap();
    let gold = tmp.path().join("hier.arch");
    let gate = tmp.path().join("flat.arch");
    fs::write(
        &gold,
        r#"module Less
  port a: in SInt<8>;
  port b: in SInt<8>;
  port lt: out Bool;
  let lt = a < b;
end module Less
module Compare
  port a: in SInt<8>;
  port b: in SInt<8>;
  port lt: out Bool;
  inst u: Less
    a <- a;
    b <- b;
    lt -> lt;
  end inst u
end module Compare
"#,
    )
    .unwrap();
    let flat = r#"module Compare
  port b: in SInt<8>;
  port a: in SInt<8>;
  port lt: out Bool;
  let lt = b > a;
end module Compare
"#;
    let run = || {
        pipelines(gold.to_str().unwrap(), &gate)
            .args(["--comb", "--top", "Compare"])
            .output()
            .unwrap()
    };
    fs::write(&gate, flat).unwrap();
    let out = run();
    assert!(
        out.status.success() && log(&out).contains("PROVED combinational"),
        "{}",
        log(&out)
    );
    for (source, why) in [
        (flat.replace("SInt", "UInt"), "signedness"),
        (flat.replace("<8>", "<7>"), "port width mismatch"),
    ] {
        fs::write(&gate, source).unwrap();
        let out = run();
        assert!(
            !out.status.success() && log(&out).contains(why),
            "{}",
            log(&out)
        );
    }
}

const BCD_GOLD: &str = "tests/cvdp/bcd_adder.arch";
const BCD_GATE: &str = "tests/prove_equiv/comb/bcd.arch";

#[test]
fn combinational_partition_arguments() {
    for args in [
        vec!["--cut", "raw_sum=subtotal"],
        vec!["--auto-cuts"],
        vec!["--partition", "--partition-bits", "0"],
        vec!["--partition", "--transactions"],
        vec!["--partition", "--cut", "a=subtotal"],
        vec!["--partition", "--cut", "raw_sum=*"],
        vec![
            "--partition",
            "--cut",
            "raw_sum=subtotal",
            "--cut",
            "raw_sum=adjust",
        ],
    ] {
        let out = pipelines(BCD_GOLD, BCD_GATE.as_ref())
            .args(&args)
            .output()
            .unwrap();
        assert!(
            !out.status.success() && log(&out).contains("--"),
            "{args:?}: {}",
            log(&out)
        );
    }
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn combinational_partition_composition_and_certificate_replay() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("proof");
    let run = |gate: &Path| {
        let mut cmd = pipelines(BCD_GOLD, gate);
        cmd.args([
            "--partition",
            "--partition-bits",
            "2",
            "--cut",
            "raw_sum=subtotal",
        ]);
        cmd
    };
    let out = run(BCD_GATE.as_ref())
        .arg("--out-dir")
        .arg(&dir)
        .output()
        .unwrap();
    let report = log(&out);
    assert!(
        out.status.success()
            && report.contains("4 partitions (1 matched cuts, 4 LRAT certificates)")
            && !report.contains("sorryAx"),
        "{report}"
    );
    let file = dir.join("Equiv.lean");
    let proof = fs::read_to_string(&file).unwrap();
    assert!(!proof.contains("produce_lrat") && !proof.contains("bv_decide"));
    assert_eq!(proof.matches("bv_check ").count(), 4);
    assert!(!proof
        .split_once("theorem combinational ")
        .unwrap()
        .1
        .contains("link0"));
    let replay = || {
        Command::new("lake")
            .current_dir("proofs/lean_yosys")
            .args(["env", "lean", "-s131072", "-Dsat.solver=/usr/bin/false"])
            .arg(&file)
            .output()
            .unwrap()
    };
    let out = replay();
    assert!(
        out.status.success() && log(&out).contains("Equiv.combinational"),
        "{}",
        log(&out)
    );
    // Every local certificate still verifies, but one slice is used twice.
    fs::write(&file, proof.replace("(cover (part_3 ", "(cover (part_2 ")).unwrap();
    let out = replay();
    assert!(
        !out.status.success() && !log(&out).contains("LRAT certificate"),
        "{}",
        log(&out)
    );
    fs::write(&file, proof).unwrap();
    fs::copy(dir.join("part_1.lrat"), dir.join("part_0.lrat")).unwrap();
    let out = replay();
    assert!(
        !out.status.success() && log(&out).contains("LRAT certificate could not be verified"),
        "{}",
        log(&out)
    );
    fs::remove_file(dir.join("part_0.lrat")).unwrap();
    assert!(!replay().status.success());
    let src = fs::read_to_string(BCD_GATE).unwrap();
    let mutant = tmp.path().join("mutant.arch");
    for (old, new) in [("5'd1", "5'd0"), ("5'd6", "5'd5")] {
        fs::write(&mutant, src.replace(old, new)).unwrap();
        let out = run(&mutant).output().unwrap();
        assert!(
            !out.status.success()
                && log(&out).contains("The prover found a counterexample")
                && !log(&out).contains("PROVED"),
            "{}",
            log(&out)
        );
    }
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn combinational_partition_chained_cuts_and_partial_slice() {
    let path = "tests/prove_equiv/comb/barrel.arch";
    let out = pipelines(path, path.as_ref())
        .args([
            "--partition",
            "--partition-bits",
            "3",
            "--cut",
            "a",
            "--cut",
            "b",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success() && log(&out).contains("5 partitions (2 matched cuts"),
        "{}",
        log(&out)
    );
    // Both RTL files are identical. A bad internal match must still fail.
    let out = pipelines(path, path.as_ref())
        .args(["--partition", "--cut", "a=b"])
        .output()
        .unwrap();
    assert!(
        !out.status.success() && log(&out).contains("The prover found a counterexample"),
        "{}",
        log(&out)
    );
    let out = pipelines(BCD_GOLD, BCD_GATE.as_ref())
        .args(["--partition", "--cut", "raw_sum=adjust"])
        .output()
        .unwrap();
    assert!(
        !out.status.success() && log(&out).contains("cut width mismatch"),
        "{}",
        log(&out)
    );
}

const UNGATED: &str = "tests/prove_equiv/UngatedAcc.arch";
const GATED: &str = "tests/prove_equiv/GatedAcc.arch";
const DMA: &str = "tests/axi_dma";
const DMA_INVARIANT: &str = "tests/prove_equiv/AxiDmaGating.lean";

fn gating(gate: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_arch"));
    cmd.args(["prove-equiv", "--gating", "--gate"]).arg(gate);
    cmd
}

// The theorems whose proofs Lean rejected, from the printed dependencies.
fn gating_failures(report: &str) -> Vec<&str> {
    ["holds", "reset", "step", "observe"]
        .into_iter()
        .filter(|name| {
            let head = format!("'Gating.{name}' depends on axioms: [");
            report
                .split_once(&head)
                .and_then(|(_, rest)| rest.split_once(']'))
                .is_some_and(|(axioms, _)| axioms.contains("sorryAx"))
        })
        .collect()
}

fn gating_counterexample(out: Output, failed: &[&str]) {
    let report = log(&out);
    assert!(
        !out.status.success()
            && !report.contains("PROVED")
            && report.contains("The prover found a counterexample"),
        "{report}"
    );
    assert_eq!(gating_failures(&report), failed, "{report}");
}

#[test]
fn gating_arguments_are_checked_before_proving() {
    let out = gating(UNGATED.as_ref()).output().unwrap();
    assert!(
        !out.status.success() && log(&out).contains("no clkgate in the gated design"),
        "{}",
        log(&out)
    );
    // The invariant is one proposition. It cannot add assumptions.
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("inv.lean");
    for text in [
        "True)\naxiom bad : False\ndef extra : Prop := (True",
        "sorry",
        "",
        "(True",
        "«)» = \"(\"",
    ] {
        fs::write(&file, text).unwrap();
        let out = gating(GATED.as_ref())
            .arg("--invariant")
            .arg(&file)
            .output()
            .unwrap();
        assert!(
            !out.status.success() && log(&out).contains("--invariant must be one Lean proposition"),
            "{text}: {}",
            log(&out)
        );
    }
}

// A clock enable moved into a latch gate, for every clock waveform.
#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn gating_reference_and_mutations() {
    let proves = |gate: &Path| {
        let out = gating(gate).args(["--gold", UNGATED]).output().unwrap();
        let report = log(&out);
        assert!(
            out.status.success()
                && report.contains("PROVED clock gating")
                && report.contains("1 gated register cells")
                && report.contains("Gating.equivalence")
                && !report.contains("sorryAx"),
            "{report}"
        );
    };
    proves(GATED.as_ref());

    let tmp = tempfile::tempdir().unwrap();
    let gate = tmp.path().join("gate.arch");
    let source = fs::read_to_string(GATED).unwrap();
    let enable = "gate_en = en or rst;";
    assert_eq!(source.matches(enable).count(), 1);
    let write = |to: &str| fs::write(&gate, source.replace(enable, to)).unwrap();
    // Adding zero changes nothing, so the clock may also stop then.
    write("gate_en = (en and (d != 0)) or rst;");
    proves(&gate);
    // Reset no longer reaches a register whose clock is stopped.
    write("gate_en = en;");
    gating_counterexample(
        gating(&gate).args(["--gold", UNGATED]).output().unwrap(),
        &["step"],
    );
    // Commands in the invariant file cannot supply the missing fact.
    let file = tmp.path().join("inv.lean");
    fs::write(&file, "True\nvariable (bad : False)\ninclude bad").unwrap();
    let out = gating(&gate)
        .args(["--gold", UNGATED, "--invariant"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        !out.status.success() && !log(&out).contains("PROVED"),
        "{}",
        log(&out)
    );
    // The clock stops on cycles that should accumulate.
    write("gate_en = (en and d[0]) or rst;");
    gating_counterexample(
        gating(&gate).args(["--gold", UNGATED]).output().unwrap(),
        &["step"],
    );
    // Without the latch an enable that changes while the clock is high
    // makes an extra edge.
    assert_eq!(source.matches("kind latch;").count(), 1);
    fs::write(&gate, source.replace("kind latch;", "kind and;")).unwrap();
    gating_counterexample(
        gating(&gate).args(["--gold", UNGATED]).output().unwrap(),
        &["step"],
    );

    // This gate changes behaviour, so removing it is the wrong reference.
    gating_counterexample(gating(GATED.as_ref()).output().unwrap(), &["step"]);

    // A gate driven from a pin is meant to change behaviour. The design also
    // has a register on a clock derived without a clkgate, which is the
    // same in both models.
    gating_counterexample(
        gating("tests/cvdp/APBGlobalHistoryRegister.arch".as_ref())
            .output()
            .unwrap(),
        &["step"],
    );

    // A gate that clocks nothing would make the comparison vacuous.
    fs::write(
        &gate,
        source.replace("seq on gclk rising", "seq on clk rising"),
    )
    .unwrap();
    let out = gating(&gate).output().unwrap();
    assert!(
        !out.status.success() && log(&out).contains("no register is clocked from a clock gate"),
        "{}",
        log(&out)
    );
}

fn dma_with(file: &str, from: &str, to: &str) -> tempfile::TempDir {
    design_with(DMA, file, from, to, 1)
}

// A copy of a design directory with `from` replaced `count` times in one file.
fn design_with(src: &str, file: &str, from: &str, to: &str, count: usize) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "arch") {
            fs::copy(&path, dir.path().join(path.file_name().unwrap())).unwrap();
        }
    }
    let path = dir.path().join(file);
    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches(from).count(), count, "{from}");
    fs::write(path, text.replace(from, to)).unwrap();
    dir
}

fn dma() -> Command {
    let mut cmd = gating(DMA.as_ref());
    cmd.args(["--top", "AxiDmaTop"]);
    cmd
}

// Both channel clocks of the DMA stop while the channel is halted. Removing
// the gates must not change any output.
#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn gating_axi_dma() {
    let out = dma().args(["--invariant", DMA_INVARIANT]).output().unwrap();
    let report = log(&out);
    assert!(
        out.status.success()
            && report
                .contains("PROVED clock gating via Lean for AxiDmaTop: 23 gated register cells")
            && report.contains("Gating.equivalence")
            && report.contains("Gating.reset")
            && !report.contains("sorryAx"),
        "{report}"
    );
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn gating_axi_dma_mutations() {
    let top = "mm2s_clk_en_w = rst | ~mm2s_halted_w | mm2s_fsm_start_w | mm2s_sg_start_w | mm2s_sg_active;";
    let cases: [(&str, &str, &[&str]); 4] = [
        // Reset cannot reach a halted channel, nor establish the invariant.
        ("rst | ~mm2s_halted_w", "~mm2s_halted_w", &["reset", "step"]),
        // A start pulse fires into a stopped clock and is lost.
        (
            "mm2s_fsm_start_w | mm2s_sg_start_w",
            "mm2s_sg_start_w",
            &["step"],
        ),
        (
            "mm2s_fsm_start_w | mm2s_sg_start_w",
            "mm2s_fsm_start_w",
            &["step"],
        ),
        // The clock stops between descriptors of a running chain, and the
        // engine can then be outside Idle with the flag clear.
        (
            "mm2s_sg_start_w | mm2s_sg_active",
            "mm2s_sg_start_w",
            &["holds", "step"],
        ),
    ];
    std::thread::scope(|s| {
        for (from, to, failed) in cases {
            s.spawn(move || {
                assert_eq!(top.matches(from).count(), 1);
                let dir = dma_with("AxiDmaTop.arch", top, &top.replace(from, to));
                let mut cmd = gating(dir.path());
                cmd.args(["--top", "AxiDmaTop", "--invariant", DMA_INVARIANT]);
                gating_counterexample(cmd.output().unwrap(), failed);
            });
        }
        // Without the invariant the step must cover unreachable states.
        s.spawn(|| gating_counterexample(dma().output().unwrap(), &["step"]));
        // An invariant the design does not preserve is rejected. It is also
        // too weak for the step.
        s.spawn(|| {
            let tmp = tempfile::tempdir().unwrap();
            let file = tmp.path().join("inv.lean");
            fs::write(&file, "Gate.«n_mm2s_sg.state_r» s ≠ 1").unwrap();
            gating_counterexample(
                dma().arg("--invariant").arg(&file).output().unwrap(),
                &["holds", "step"],
            );
        });
        // The enable of an AND gate depends on registers the gate clocks.
        s.spawn(|| {
            let dir = dma_with("ClkGateDma.arch", "kind latch;", "kind and;");
            let out = gating(dir.path())
                .args(["--top", "AxiDmaTop"])
                .output()
                .unwrap();
            assert!(
                !out.status.success() && log(&out).contains("cannot be modelled"),
                "{}",
                log(&out)
            );
        });
    });
}

const DMA_MULTI: &str = "tests/axi_dma_multi";
const DMA_MULTI_INVARIANT: &str = "tests/prove_equiv/AxiDmaMultiGating.lean";

// The multi-channel controllers report not halted in every named state, so
// their clocks never stop on a run from reset. The read controller has an
// unused encoding that reports halted, which the invariant excludes. Each run
// takes twenty to thirty minutes.
#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn gating_axi_dma_multi() {
    let multi = |gate: &Path| {
        let mut cmd = gating(gate);
        cmd.args(["--top", "AxiDmaTop"]);
        cmd
    };
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut cmd = multi(DMA_MULTI.as_ref());
            cmd.args(["--invariant", DMA_MULTI_INVARIANT]);
            let out = cmd.output().unwrap();
            let report = log(&out);
            assert!(
                out.status.success()
                    && report.contains(
                        "PROVED clock gating via Lean for AxiDmaTop: 567 gated register cells"
                    )
                    && report.contains("Gating.reset")
                    && !report.contains("sorryAx"),
                "{report}"
            );
        });
        // Without the invariant the step must cover the unused encoding.
        s.spawn(|| gating_counterexample(multi(DMA_MULTI.as_ref()).output().unwrap(), &["step"]));
        // Without reset in the enables, a read controller that powers up in
        // the unused encoding keeps its clock off and reset cannot reach it.
        s.spawn(|| {
            let dir = design_with(
                DMA_MULTI,
                "AxiDmaTop.arch",
                "_clk_en_w = rst | ~",
                "_clk_en_w = ~",
                2,
            );
            let mut cmd = multi(dir.path());
            cmd.args(["--invariant", DMA_MULTI_INVARIANT]);
            gating_counterexample(cmd.output().unwrap(), &["reset"]);
        });
    });
}

// The thread controllers never report halted, so both enables are constant
// and no invariant is needed. The run takes about thirty minutes.
#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn gating_axi_dma_thread() {
    let out = gating("tests/axi_dma_thread".as_ref())
        .args(["--top", "AxiDmaTop"])
        .output()
        .unwrap();
    let report = log(&out);
    assert!(
        out.status.success()
            && report
                .contains("PROVED clock gating via Lean for AxiDmaTop: 597 gated register cells")
            && !report.contains("sorryAx"),
        "{report}"
    );
}

const GPV_INVARIANT: &str = "tests/prove_equiv/Nic400GatedGpv.lean";

fn gated_gpv(from: &str, to: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "Nic400GatedGpv.arch",
        "Nic400GpvIcg.arch",
        "Nic400GpvPaths.arch",
        "Nic400GpvRegs.arch",
        "Nic400CChannelClockGate.arch",
        "BusCChannel.arch",
        "BusAxi4.arch",
    ] {
        fs::copy(
            Path::new("examples/nic400").join(name),
            dir.path().join(name),
        )
        .unwrap();
    }
    let path = dir.path().join("Nic400GatedGpv.arch");
    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches(from).count(), 1, "{from}");
    fs::write(path, text.replace(from, to)).unwrap();
    dir
}

// The C-channel controller puts the whole block to sleep. While it is awake
// the read path and the write path are clocked only when they have work.
#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn gating_nic400_gpv_and_mutations() {
    let run = |dir: &Path, invariant: bool| {
        let mut cmd = gating(dir);
        cmd.args(["--top", "Nic400GatedGpv"]);
        if invariant {
            cmd.args(["--invariant", GPV_INVARIANT]);
        }
        cmd.output().unwrap()
    };
    let read = "rd_en = (clk_en and (s.ar_valid or r_valid_w)) or rst;";
    let write = "wr_en = (clk_en and ((s.aw_valid and s.w_valid) or b_valid_w)) or rst;";
    let cases: [(&str, &str, bool, &[&str]); 7] = [
        // A held read response is never released.
        (
            read,
            "rd_en = (clk_en and s.ar_valid) or rst;",
            true,
            &["step"],
        ),
        // A write is acknowledged without reaching the registers.
        (
            write,
            "wr_en = (clk_en and b_valid_w) or rst;",
            true,
            &["step"],
        ),
        // Reset cannot reach a read path whose clock is stopped. The
        // controller is on the free clock, so reset still establishes
        // the invariant.
        (
            read,
            "rd_en = clk_en and (s.ar_valid or r_valid_w);",
            true,
            &["step"],
        ),
        // The two paths wake on each other's work.
        (
            read,
            "rd_en = (clk_en and ((s.aw_valid and s.w_valid) or b_valid_w)) or rst;",
            true,
            &["step"],
        ),
        // A request reaches the block while it sleeps.
        (
            "s.ar_valid <- s.ar_valid and clk_en;",
            "s.ar_valid <- s.ar_valid;",
            true,
            &["step"],
        ),
        // The controller may sleep with a write response still held, so
        // the invariant is no longer preserved.
        (
            "busy = s.ar_valid or s.aw_valid or s.w_valid or r_valid_w or b_valid_w;",
            "busy = s.ar_valid or s.aw_valid or s.w_valid or r_valid_w;",
            true,
            &["holds"],
        ),
        // Without the invariant the step covers a sleeping block that
        // holds a response.
        (read, read, false, &["step"]),
    ];
    std::thread::scope(|s| {
        s.spawn(|| {
            let dir = gated_gpv(read, read);
            let out = run(dir.path(), true);
            let report = log(&out);
            assert!(
                out.status.success()
                    && report.contains(
                        "PROVED clock gating via Lean for Nic400GatedGpv: 26 gated register cells"
                    )
                    && gating_failures(&report).is_empty()
                    && !report.contains("sorryAx"),
                "{report}"
            );
        });
        for (from, to, invariant, failed) in cases {
            s.spawn(move || {
                let dir = gated_gpv(from, to);
                gating_counterexample(run(dir.path(), invariant), failed);
            });
        }
    });
}

// Discovery proposes boundaries and never supplies a premise. These helpers
// read its report, which holds no times and no paths.
fn auto(gold: &str, gate: &Path, dir: &Path) -> (bool, String, String) {
    let out = pipelines(gold, gate)
        .args(["--partition", "--partition-bits", "2", "--auto-cuts"])
        .arg("--out-dir")
        .arg(dir)
        .output()
        .unwrap();
    let report = fs::read_to_string(dir.join("auto_cuts.json")).unwrap_or_default();
    (out.status.success(), log(&out), report)
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn combinational_auto_cuts_discovery_and_fallback() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = |name: &str| tmp.path().join(name);
    // The boundary the manual test names is found without a mapping.
    let (ok, text, report) = auto(BCD_GOLD, BCD_GATE.as_ref(), &dir("bcd"));
    assert!(
        ok && text.contains("1 candidate boundaries raw_sum=subtotal")
            && text.contains("accepted 1 of 1 candidates (1 used downstream) in 1 attempts")
            && text.contains("4 partitions (1 matched cuts, 4 LRAT certificates)")
            && text.contains("PROVED combinational equivalence")
            && !text.contains("sorryAx"),
        "{text}"
    );
    assert!(report.contains(r#""verdict": "proved""#), "{report}");
    let (_, _, again) = auto(BCD_GOLD, BCD_GATE.as_ref(), &dir("bcd-again"));
    assert_eq!(report, again, "discovery must be deterministic");
    // The public theorem assumes equal inputs only, and replays without a solver.
    let file = dir("bcd").join("Equiv.lean");
    let proof = fs::read_to_string(&file).unwrap();
    assert!(!proof.contains("produce_lrat") && !proof.contains("bv_decide"));
    assert!(!proof
        .split_once("theorem combinational ")
        .unwrap()
        .1
        .contains("link"));
    let out = Command::new("lake")
        .current_dir("proofs/lean_yosys")
        .args(["env", "lean", "-s131072", "-Dsat.solver=/usr/bin/false"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        out.status.success() && log(&out).contains("Equiv.combinational"),
        "{}",
        log(&out)
    );
    // An explicit cut is kept and is not proposed again.
    let out = pipelines(BCD_GOLD, BCD_GATE.as_ref())
        .args(["--partition", "--auto-cuts", "--cut", "raw_sum=subtotal"])
        .output()
        .unwrap();
    assert!(
        out.status.success()
            && log(&out).contains("0 candidate boundaries")
            && log(&out).contains("(1 matched cuts"),
        "{}",
        log(&out)
    );
    // Give each gate wire the name of a different gold wire. Names are only
    // a hint, so the same boundary is found under its misleading name.
    let src = fs::read_to_string(BCD_GATE).unwrap();
    let misnamed = tmp.path().join("misnamed.arch");
    fs::write(
        &misnamed,
        src.replace("subtotal", "corrected")
            .replace("adjusted", "raw_sum"),
    )
    .unwrap();
    let (ok, text, report) = auto(BCD_GOLD, &misnamed, &dir("misnamed"));
    assert!(
        ok && text.contains("1 candidate boundaries raw_sum=corrected")
            && text.contains("accepted 1 of 1"),
        "{text}"
    );
    assert!(
        report.contains("same name, different width or simulation signature"),
        "{report}"
    );
    // A true boundary that loses a correlation downstream. With t replaced by
    // a free value, (t & a) ^ c and u ^ c differ. The proof must fall back.
    let pair = |name: &str, body: &str| {
        let path = tmp.path().join(format!("{name}.arch"));
        fs::write(
            &path,
            format!(
                "module {name}\n  port a: in UInt<4>;\n  port b: in UInt<4>;\n  port c: in UInt<4>;\n  \
                 port out: out UInt<4>;\n{body}end module {name}\n"
            ),
        )
        .unwrap();
        path
    };
    let gold = pair(
        "Narrowed",
        "  let t: UInt<4> = a & b;\n  let out = (t & a) ^ c;\n",
    );
    let gate = pair("Direct", "  let u: UInt<4> = b & a;\n  let out = u ^ c;\n");
    let (ok, text, report) = auto(gold.to_str().unwrap(), &gate, &dir("correlated"));
    assert!(
        ok && text.contains("1 candidate boundaries t=u")
            && text.contains("dropped t=u: a downstream obligation failed")
            && text.contains("accepted 0 of 1 candidates (0 used downstream) in 2 attempts")
            && text.contains("(0 matched cuts"),
        "{text}"
    );
    assert!(
        report.contains("an output obligation failed under abstraction"),
        "{report}"
    );
    // A boundary that is false in one rare case, on a pair that is still
    // equivalent. Simulation proposes it, Lean refutes it, and the rejected
    // candidate must not be reported as a difference.
    let plain = pair("Plain", "  let t: UInt<4> = a & b;\n  let out = t ^ c;\n");
    let patched = pair(
        "Patched",
        "  let rare: Bool = (a == 9) and (b == 13) and (c == 6);\n  \
         let u: UInt<4> = rare ? 4'd0 : (b & a);\n  \
         let out = rare ? ((a & b) ^ c) : (u ^ c);\n",
    );
    let (ok, text, report) = auto(plain.to_str().unwrap(), &patched, &dir("patched"));
    assert!(
        ok && text.contains("1 candidate boundaries t=u")
            && text.contains("dropped t=u: Lean refuted the equality")
            && text.contains("accepted 0 of 1 candidates (0 used downstream) in 2 attempts")
            && text.contains("PROVED combinational equivalence")
            && !text.contains("The prover found a counterexample")
            && !text.contains("NOT EQUIVALENT"),
        "{text}"
    );
    assert!(
        report.contains("a discovered boundary was not proved"),
        "{report}"
    );
    // The same pair with a real difference in one rare case, which the
    // fixed simulation vectors miss. The boundary is still proved, and
    // the difference must be reported on concrete inputs.
    let rare = pair(
        "Direct",
        "  let u: UInt<4> = b & a;\n  let out = ((a == 9) and (b == 13) and (c == 6)) ? 4'd0 : (u ^ c);\n",
    );
    let (ok, text, report) = auto(gold.to_str().unwrap(), &rare, &dir("rare"));
    assert!(
        !ok && text.contains("1 candidate boundaries t=u")
            && text
                .contains("NOT EQUIVALENT: outputs differ on inputs a=4'b1001 b=4'b1101 c=4'b0110")
            && !text.contains("PROVED"),
        "{text}"
    );
    assert!(report.contains(r#""verdict": "different""#), "{report}");
    // No internal wire of this pair matches. Slices alone still prove it.
    let (ok, text, _) = auto(
        "tests/cvdp/binary_to_gray.arch",
        "tests/prove_equiv/comb/gray.arch".as_ref(),
        &dir("gray"),
    );
    assert!(
        ok && text.contains("0 candidate boundaries") && text.contains("(0 matched cuts"),
        "{text}"
    );
    // Both mutants of the manual test, one on each side of the boundary.
    // Simulation sees the difference, proposes nothing, and Lean still decides.
    let mutant = tmp.path().join("mutant.arch");
    for (i, (old, new)) in [("5'd1", "5'd0"), ("5'd6", "5'd5")].iter().enumerate() {
        fs::write(&mutant, src.replace(old, new)).unwrap();
        let (ok, text, report) = auto(BCD_GOLD, &mutant, &dir(&format!("mutant{i}")));
        assert!(
            !ok && text.contains("The prover found a counterexample")
                && text.contains("NOT EQUIVALENT: outputs differ on inputs")
                && !text.contains("PROVED"),
            "{text}"
        );
        assert!(report.contains(r#""simulation_mismatch": {"#), "{report}");
    }
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn combinational_auto_cuts_larger_design_and_mutations() {
    const GOLD: &str = "tests/cvdp/barrel_shifter.arch";
    const GATE: &str = "tests/prove_equiv/comb/barrel16.arch";
    let tmp = tempfile::tempdir().unwrap();
    let dir = |name: &str| tmp.path().join(name);
    // The gate swaps the names of its two shift results. Matching by name
    // would pair wires that differ, so discovery has to ignore the names.
    let (ok, text, report) = auto(GOLD, GATE.as_ref(), &dir("equal"));
    assert!(
        ok && text.contains("accepted 4 of 4 candidates (4 used downstream) in 1 attempts")
            && text.contains("(4 matched cuts")
            && text.contains("PROVED combinational equivalence")
            && !text.contains("sorryAx"),
        "{text}"
    );
    let out = Command::new("lake")
        .current_dir("proofs/lean_yosys")
        .args(["env", "lean", "-s131072", "-Dsat.solver=/usr/bin/false"])
        .arg(dir("equal").join("Equiv.lean"))
        .output()
        .unwrap();
    assert!(
        out.status.success()
            && log(&out).contains("Equiv.combinational")
            && !log(&out).contains("sorryAx"),
        "{}",
        log(&out)
    );
    for pair in [
        "shifted_left=shifted_right",
        "shifted_right=shifted_left",
        "rotated_left=rol",
        "rotated_right=ror",
    ] {
        assert!(text.contains(pair), "{pair}: {text}");
    }
    assert!(
        report.contains("same name, different width or simulation signature"),
        "{report}"
    );
    let src = fs::read_to_string(GATE).unwrap();
    let mutant = tmp.path().join("mutant.arch");
    // (edit, visible to simulation, note expected in the log)
    for (i, (old, new, seen, note)) in [
        // Upstream of a boundary: a wrong shift amount in the first stage.
        ("(data_in << 1)", "(data_in << 2)", true, ""),
        // Downstream of the boundaries: swapped rotate lanes.
        ("? rol : ror", "? ror : rol", true, ""),
        // Upstream, in one input value out of 65536. Simulation misses it,
        // so both rotate boundaries are proposed and Lean must refute them.
        (
            "{data_in, data_in}",
            "{data_in, (data_in == 16'hBEEF) ? 16'd0 : data_in}",
            false,
            "dropped rotated_left=rol: Lean refuted the equality",
        ),
        // Downstream, equally rare. Every boundary is proved and the outputs
        // still differ, so proved boundaries must not hide the mutant.
        (
            "(rotate_left_right == 1) ? turned",
            "((rotate_left_right == 1) and (data_in != 16'hBEEF)) ? turned",
            false,
            "a downstream obligation failed with this boundary abstracted",
        ),
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(src.matches(old).count(), 1, "{old}");
        fs::write(&mutant, src.replace(old, new)).unwrap();
        let (ok, text, report) = auto(GOLD, &mutant, &dir(&format!("mutant{i}")));
        assert!(
            !ok && text.contains("The prover found a counterexample")
                && text.contains("NOT EQUIVALENT: outputs differ on inputs")
                && text.contains(note)
                && !text.contains("PROVED"),
            "{old}: {text}"
        );
        assert_eq!(
            report.contains(r#""simulation_mismatch": {"#),
            *seen,
            "{old}: {report}"
        );
        assert!(report.contains(r#""verdict": "different""#), "{report}");
        if !seen {
            assert!(text.contains("data_in=16'b1011111011101111"), "{text}");
        }
    }
}

const FIFO_QUEUE: &str = "tests/fifo_queue.arch";
const LINK_QUEUE: &str = "tests/linklist_queue.arch";

fn queues(gold: &Path, gate: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_arch"));
    cmd.args(["prove-equiv", "--gold"])
        .arg(gold)
        .arg("--gate")
        .arg(gate);
    cmd
}

#[test]
fn queue_stream_checks_the_pair_before_proving() {
    let fifo = Path::new(FIFO_QUEUE);
    let list = Path::new(LINK_QUEUE);
    for (gold, gate) in [(fifo, fifo), (list, list)] {
        let out = queues(gold, gate).output().unwrap();
        assert!(!out.status.success());
        assert!(
            log(&out).contains("expected one fifo and one linklist queue"),
            "{}",
            log(&out)
        );
    }
    // Several queues on one pool have no single stream to compare with a FIFO.
    let out = queues(fifo, Path::new("tests/linklist_multi_queue.arch"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        log(&out).contains("expected a single-head linklist queue"),
        "{}",
        log(&out)
    );
    // A stack returns its words in another order.
    let out = queues(fifo, Path::new("tests/linklist_stack.arch"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        log(&out).contains("a stack does not deliver a fifo's word order"),
        "{}",
        log(&out)
    );
    let dir = tempfile::tempdir().unwrap();
    let wide = dir.path().join("wide.arch");
    let source = fs::read_to_string(FIFO_QUEUE).unwrap();
    fs::write(&wide, source.replace("UInt<8>", "UInt<16>")).unwrap();
    let out = queues(&wide, list).output().unwrap();
    assert!(!out.status.success());
    assert!(log(&out).contains("word widths differ"), "{}", log(&out));
    // A queue that shares its pool with alloc and free is proved under a
    // condition on its requests, so it is not compared with a FIFO.
    let out = queues(fifo, Path::new("tests/linklist_alloc_queue.arch"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(log(&out).contains("without `op alloc`"), "{}", log(&out));
    let out = queues(fifo, list)
        .args(["--top", "FifoQueue"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        log(&out).contains("--power-up do not apply"),
        "{}",
        log(&out)
    );
}

fn check_queue_proof(dir: &Path) -> Output {
    Command::new("lake")
        .current_dir("proofs/lean_yosys")
        .args(["env", "lean", "-s131072"])
        .arg(dir.join("Equiv.lean"))
        .output()
        .unwrap()
}

fn export_queue(dir: &Path, stem: &str) {
    assert!(Command::new("yosys")
        .current_dir(dir)
        .arg("-qs")
        .arg(format!("{stem}.ys"))
        .status()
        .unwrap()
        .success());
}

// Change one side's RTL, export it again and check the unchanged proof. Both
// models are restored afterwards so that each mutant is judged alone.
fn reject_queue_rtl(dir: &Path, stem: &str, from: &str, to: &str) {
    reject_queue_rtl_at(dir, stem, from, to, "same_stream");
}

// `theorem` names a result that must lose its support.
fn reject_queue_rtl_at(dir: &Path, stem: &str, from: &str, to: &str, theorem: &str) {
    let file = dir.join(format!("{stem}.sv"));
    let rtl = fs::read_to_string(&file).unwrap();
    let mutant = rtl.replace(from, to);
    assert_ne!(rtl, mutant, "{from}");
    fs::write(&file, mutant).unwrap();
    export_queue(dir, stem);
    let out = check_queue_proof(dir);
    fs::write(&file, rtl).unwrap();
    export_queue(dir, stem);
    let text = log(&out);
    assert!(!out.status.success(), "{to} survived");
    assert!(
        text.contains("The prover found a counterexample"),
        "{to}: {text}"
    );
    // Each side's step law is one obligation, so a failure in any part of it
    // leaves the stream theorem without support.
    let stream = text
        .split(&format!("'QueueStream.{theorem}' depends on axioms"))
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .unwrap_or_else(|| panic!("{to}: {text}"));
    assert!(stream.contains("sorryAx"), "{to}: {text}");
}

// Change the statement, not the RTL. The proof text must stop checking.
fn reject_queue_statement(dir: &Path, from: &str, to: &str) {
    let file = dir.join("Equiv.lean");
    let proof = fs::read_to_string(&file).unwrap();
    let mutant = proof.replace(from, to);
    assert_ne!(proof, mutant, "{from}");
    fs::write(&file, mutant).unwrap();
    let out = check_queue_proof(dir);
    fs::write(&file, proof).unwrap();
    assert!(!out.status.success(), "{to} survived");
    assert!(log(&out).contains("error"), "{to}: {}", log(&out));
}

// The FIFO pops in the cycle of its handshake and the linklist answers a
// delete two cycles later, so the two are compared as word streams.
#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn queue_stream_fifo_matches_linklist_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    // Either design may be the gold side.
    for (gold, gate, name) in [
        (LINK_QUEUE, FIFO_QUEUE, "swapped"),
        (FIFO_QUEUE, LINK_QUEUE, "proof"),
    ] {
        let out = queues(Path::new(gold), Path::new(gate))
            .arg("--out-dir")
            .arg(tmp.path().join(name))
            .output()
            .unwrap();
        let text = log(&out);
        assert!(
            out.status.success()
                && text.contains(
                    "PROVED FifoQueue (fifo, depth 4) and LinkQueue (linklist, depth 4) \
                     deliver the same stream of 8-bit words"
                )
                && [
                    "no_early_response",
                    "same_stream",
                    "same_word",
                    "same_contents",
                    "drained",
                    "fifo_catches_up"
                ]
                .iter()
                .all(|t| text.contains(&format!("'QueueStream.{t}' depends on axioms")))
                && !text.contains("sorryAx"),
            "{text}"
        );
    }
    let dir = tmp.path().join("proof");
    let dir = dir.as_path();

    // FIFO: inverted word, word lost by accepting when full, neighbours
    // swapped at the output, word delivered twice.
    reject_queue_rtl(dir, "fifo", "<= push_data;", "<= ~push_data;");
    reject_queue_rtl(
        dir,
        "fifo",
        "assign push_ready  = !full;",
        "assign push_ready  = 1'b1;",
    );
    reject_queue_rtl(
        dir,
        "fifo",
        "= mem[rd_ptr[PTR_W-2:0]];",
        "= mem[rd_ptr[PTR_W-2:0] ^ 1'b1];",
    );
    reject_queue_rtl(dir, "fifo", "rd_ptr <= rd_ptr + 1;", "rd_ptr <= rd_ptr;");

    // Linklist: inverted word, insert lost when a delete finishes in the same
    // cycle, wrong successor. The last one only breaks a status flag: it is
    // rejected by the linklist's own status conjunct, and the stream theorem
    // would hold without that conjunct.
    reject_queue_rtl(
        dir,
        "linklist",
        "<= insert_tail_req_data;",
        "<= ~insert_tail_req_data;",
    );
    reject_queue_rtl(
        dir,
        "linklist",
        "_fl_cnt <= _fl_cnt - CNT_W'(_ll_ins_take) + CNT_W'(_ll_del_give);",
        "if (_ll_del_give) _fl_cnt <= _fl_cnt + 1'b1; else _fl_cnt <= _fl_cnt - CNT_W'(_ll_ins_take);",
    );
    reject_queue_rtl(
        dir,
        "linklist",
        "_head_r <= _next_mem[_ctrl_delete_head_slot];",
        "_head_r <= _next_mem[_head_r + 1'b1];",
    );
    reject_queue_rtl(
        dir,
        "linklist",
        "assign full   = (_fl_cnt == '0);",
        "assign full   = 1'b0;",
    );

    // A response in the cycle after reset would be a delivery nobody counts.
    // Only `no_early_response` sees it: the step law does not cover reset.
    reject_queue_rtl_at(
        dir,
        "linklist",
        "_ctrl_delete_head_resp_v <= 1'b0;\n    end else begin",
        "_ctrl_delete_head_resp_v <= 1'b1;\n    end else begin",
        "no_early_response",
    );

    // Without the hypothesis on accepted words the conclusion does not follow.
    reject_queue_statement(
        dir,
        "(same : Agree (Fifo.pushes x) (Linklist.pushes y))",
        "(same : Agree (Fifo.pushes x) (Fifo.pushes x))",
    );
    // Count an offered FIFO word as accepted, or a valid one as delivered.
    reject_queue_statement(
        dir,
        "def putBeat (s _t : State) := n_push_valid s && n_push_ready s",
        "def putBeat (s _t : State) := n_push_valid s",
    );
    reject_queue_statement(
        dir,
        "def getBeat (s _t : State) := n_pop_valid s && n_pop_ready s",
        "def getBeat (s _t : State) := n_pop_valid s",
    );
    // Read the linklist response inverted, or count a requested insert.
    reject_queue_statement(
        dir,
        "(respData (atCycle x (k+1)))",
        "(~~~ respData (atCycle x (k+1)))",
    );
    reject_queue_statement(
        dir,
        "def putBeat (s : State) := n_insert_tail_req_valid s && n_insert_tail_req_ready s",
        "def putBeat (s : State) := n_insert_tail_req_valid s",
    );
}
