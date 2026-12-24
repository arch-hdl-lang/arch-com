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

fn controlled(gate: &Path, pattern: &str) -> Command {
    let mut cmd = transactions(STALLED, CONTROL.as_ref());
    cmd.args(["--gold-top", GOLD_TOP, "--gate-top"])
        .arg(gate)
        .args(["--flush-pattern", pattern]);
    cmd
}

#[test]
fn transaction_controller_requires_an_independent_spec_and_both_tops() {
    let out = transactions(STALLED, CONTROL.as_ref())
        .args(["--gold-top", GOLD_TOP])
        .output()
        .unwrap();
    assert!(
        !out.status.success()
            && log(&out).contains("--gate-top")
            && log(&out).contains("--flush-pattern"),
        "{}",
        log(&out)
    );
    for pattern in ["01x0", "011", "1"] {
        let out = controlled(GATE_TOP.as_ref(), pattern).output().unwrap();
        assert!(
            !out.status.success() && log(&out).contains("power-of-two"),
            "{}",
            log(&out)
        );
    }
}

#[test]
#[ignore = "requires Yosys and the pinned Lean toolchain"]
fn transaction_controller_proof_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("proof");
    let out = controlled(GATE_TOP.as_ref(), "0100")
        .arg("--out-dir")
        .arg(&dir)
        .output()
        .unwrap();
    let report = log(&out);
    assert!(
        out.status.success()
            && report.contains("PROVED controller implementation")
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
    // Compare against a different policy even though both implementations
    // still agree with each other.
    let out = controlled(GATE_TOP.as_ref(), "0010").output().unwrap();
    assert!(
        !out.status.success() && log(&out).contains("The prover found a counterexample"),
        "{}",
        log(&out)
    );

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
        let out = controlled(&gate, "0100").output().unwrap();
        let report = log(&out);
        assert!(
            !out.status.success()
                && !report.contains("PROVED")
                && report.contains("The prover found a counterexample"),
            "{to}: {report}"
        );
    }
}
