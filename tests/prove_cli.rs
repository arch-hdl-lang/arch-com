use std::process::{Command, Output};

fn arch() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_arch"));
    cmd.arg("prove");
    cmd
}

fn report(out: Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn rejects_unsupported_targets_before_starting_tools() {
    for (args, reason) in [
        (
            vec!["tests/pipeline_wait_stage.arch", "--ram", "Missing"],
            "no matching RAM",
        ),
        (
            vec![
                "tests/pipeline_wait_worker.arch",
                "examples/simple_dual_ram.arch",
                "--ram",
                "DualMem",
            ],
            "request/wait/writeback",
        ),
        (
            vec![
                "tests/pipeline_wait_stage.arch",
                "tests/l1d/RamTagArray.arch",
                "--ram",
                "RamTagArray",
            ],
            "54 response bits",
        ),
        (
            vec!["tests/pipeline_init_reset.arch"],
            "one pipeline clock and reset",
        ),
        (
            vec!["examples/simple_pipeline.arch", "--width", "8"],
            "only to FIFOs",
        ),
        (vec!["examples/arbiter_latency2.arch"], "latency 1"),
        (
            vec!["examples/arbiter_custom_hook.arch"],
            "supported arbiter policies",
        ),
        (
            vec!["examples/bus_arbiter.arch", "--width", "8"],
            "only to FIFOs",
        ),
        (
            vec!["examples/bus_arbiter.arch", "tests/axi_dma/S2mmFifo.arch"],
            "select one with --top",
        ),
        (
            vec!["tests/axi_dma/S2mmFifo.arch", "--top", "Mm2sFifo"],
            "no matching FIFO",
        ),
        (
            vec!["tests/axi_dma/Mm2sFifo.arch", "--width", "0"],
            "UInt width",
        ),
        (
            vec!["examples/linklist_basic.arch"],
            "exactly `op insert_tail`",
        ),
        (vec!["examples/linklist_doubly.arch"], "kind singly"),
        (
            vec!["tests/linklist_queue.arch", "--width", "8"],
            "only to FIFOs",
        ),
    ] {
        let out = arch().args(args).output().unwrap();
        assert!(!out.status.success());
        let log = report(out);
        assert!(log.contains(reason), "{log}");
    }
    // A linklist queue is proved for depths 2 to LINKLIST_MAX_DEPTH.
    let tmp = tempfile::tempdir().unwrap();
    // A head index past the last head is left undefined by the emitted RTL,
    // so the number of heads must fill its index.
    for heads in [3, 6, LINKLIST_MAX_HEADS * 2] {
        let file = tmp.path().join(format!("heads{heads}.arch"));
        std::fs::write(&file, linklist_multi_queue(8, 8, heads)).unwrap();
        let out = arch().arg(file).output().unwrap();
        assert!(!out.status.success());
        let log = report(out);
        assert!(
            log.contains(&format!(
                "expected literal NUM_HEADS that is a power of two in 2..={LINKLIST_MAX_HEADS}"
            )),
            "{log}"
        );
    }
    // A stack is one list, with both ops taking two cycles.
    for (name, text, reason) in [
        (
            "heads",
            linklist_multi_queue(8, 8, 2).replace("insert_tail", "insert_head"),
            "`op insert_head` on single-head linklists only",
        ),
        (
            "fast",
            linklist_stack(8, 8).replacen("latency: 2;", "latency: 1;", 1),
            "unsupported ports or latency on op insert_head",
        ),
        (
            "tail",
            include_str!("linklist_queue6.arch").replace("  track tail: true;\n", ""),
            "a linklist queue with `track tail: true`",
        ),
    ] {
        let file = tmp.path().join(format!("{name}.arch"));
        std::fs::write(&file, text).unwrap();
        let out = arch().arg(file).output().unwrap();
        assert!(!out.status.success());
        let log = report(out);
        assert!(log.contains(reason), "{log}");
    }
    for depth in [1, LINKLIST_MAX_DEPTH + 1] {
        let file = tmp.path().join(format!("queue{depth}.arch"));
        let rtl = linklist_queue(include_str!("linklist_queue6.arch"), depth, 8);
        std::fs::write(&file, rtl).unwrap();
        let out = arch().arg(file).output().unwrap();
        assert!(!out.status.success());
        let log = report(out);
        assert!(
            log.contains(&format!(
                "expected literal DEPTH in 2..={LINKLIST_MAX_DEPTH}"
            )),
            "{log}"
        );
    }
    for depth in [1, LINKLIST_POOL_MAX_DEPTH + 1] {
        let file = tmp.path().join(format!("pool{depth}.arch"));
        let rtl = linklist_pool(include_str!("linklist_alloc_queue.arch"), depth, 8);
        std::fs::write(&file, rtl).unwrap();
        let out = arch().arg(file).output().unwrap();
        assert!(!out.status.success());
        let log = report(out);
        assert!(
            log.contains(&format!(
                "expected literal DEPTH in 2..={LINKLIST_POOL_MAX_DEPTH}"
            )),
            "{log}"
        );
    }
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn fifo_rtl_proofs_and_mutation() {
    let tmp = tempfile::tempdir().unwrap();
    for (source, name, width) in [
        ("tests/axi_dma/Mm2sFifo.arch", "Mm2sFifo", 33),
        ("tests/axi_dma/S2mmFifo.arch", "S2mmFifo", 32),
        ("examples/nic400/IncrHwdataFifo.arch", "IncrHwdataFifo", 32),
    ] {
        let mut cmd = arch();
        cmd.arg(source).arg("--out-dir").arg(tmp.path().join(name));
        if width == 33 {
            cmd.args(["--width", "33"]);
        }
        let out = cmd.output().unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(
            ok && log.contains(&format!("PROVED {name} (depth 16, width {width})"))
                && log.contains("Fifo.eventual_delivery")
                && !log.contains("sorryAx"),
            "{log}"
        );
        println!("{log}");
    }
    // Keep the same proof and regenerate the transition relation with inverted writes.
    let dir = tmp.path().join("Mm2sFifo");
    reject_mutation(&dir, "<= push_data;", "<= ~push_data;");
    reject_unreset_flag(&dir, "fifo", "Fifo.lean", "clk", "pop_valid  ", "!empty");
}

// The queue form of linklist lets a tail insert and a head delete overlap in
// every phase. Each mutation removes one piece of that handling.
#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn linklist_queue_proofs_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    // Depths around the fixtures: one-bit handles and payload, and a count
    // that fills its register (3 and 7).
    let mut cases: Vec<(String, String, &str, u32, u32)> = vec![
        ("tests/linklist_queue.arch", "LinkQueue", "LinkQueue", 4, 8),
        (
            "tests/linklist_queue6.arch",
            "LinkQueue6",
            "LinkQueue",
            6,
            8,
        ),
        (
            "tests/cvdp/hw_task_queue.arch",
            "hw_task_queue",
            "hw_task_queue",
            8,
            32,
        ),
    ]
    .into_iter()
    .map(|(source, dir, name, depth, width)| {
        (source.to_string(), dir.to_string(), name, depth, width)
    })
    .collect();
    for (depth, width) in [(2, 1), (3, 8), (7, 8)] {
        cases.push(generated_linklist_queue(tmp.path(), depth, width));
    }
    for (source, dir, name, depth, width) in &cases {
        prove_linklist_queue(tmp.path(), source, dir, name, *depth, *width);
    }
    let out = arch()
        .args(["examples/pkt_queue.arch", "--top", "TaskQueue"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", report(out));

    reject_linklist_mutations(&tmp.path().join("LinkQueue"));
    let dir = tmp.path().join("LinkQueue6");
    reject_linklist_mutations(&dir);
    // The pointers as they were before they wrapped at DEPTH: with six slots
    // they run on to entries 6 and 7, which do not exist.
    let wrap = |p: &str| {
        (
            format!(
                "assign _fl_{p}_nxt = (_fl_{p}[HANDLE_W-1:0] == HANDLE_W'(DEPTH - 1)) ? '0 : _fl_{p} + 1'b1;"
            ),
            format!("assign _fl_{p}_nxt = _fl_{p} + 1'b1;"),
        )
    };
    let (read, read_old) = wrap("rdp");
    let (write, write_old) = wrap("wrp");
    reject_mutation(&dir, &read, &read_old);
    reject_mutation(&dir, &write, &write_old);
    // The two assigns are adjacent in the emitted text.
    reject_mutation(
        &dir,
        &format!("{read}\n  {write}"),
        &format!("{read_old}\n  {write_old}"),
    );
    // Reset fills the free list with distinct handles, two of which (6 and
    // 7) name no slot.
    reject_mutation(
        &dir,
        "_fl_mem[_ll_i] <= HANDLE_W'(_ll_i);",
        "_fl_mem[_ll_i] <= HANDLE_W'(_ll_i + 2);",
    );
}

// The same proof text at a larger depth that is not a power of two, and at
// the largest accepted depth. Kept apart from the mutation test because the
// last one takes minutes and about 5 GB.
#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn linklist_queue_large_depths() {
    let tmp = tempfile::tempdir().unwrap();
    for (depth, width) in [(37, 64), (LINKLIST_MAX_DEPTH, 8)] {
        let (source, dir, name, depth, width) = generated_linklist_queue(tmp.path(), depth, width);
        prove_linklist_queue(tmp.path(), &source, &dir, name, depth, width);
    }
}

// A queue that shares its pool with `alloc` and `free`. A handle taken with
// `alloc` is not a list node: the first group of mutations puts back, one
// piece at a time, the RTL that read the free count for the list's state.
#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn linklist_pool_proofs_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    let four = include_str!("linklist_alloc_queue.arch");
    let mut cases = vec![("tests/linklist_alloc_queue.arch".to_string(), 4, 8)];
    // One-bit handles and payload, counts that fill their register (3 and
    // 7), and a depth that is not a power of two.
    for (depth, width) in [(2, 1), (3, 8), (6, 8), (7, 8), (8, 32)] {
        cases.push(generated_linklist_pool(tmp.path(), four, depth, width));
    }
    for (source, depth, width) in &cases {
        prove_linklist_pool(tmp.path(), source, *depth, *width);
    }
    let dir = tmp.path().join("Pool4");
    let pool = "(_fl_cnt == CNT_W'(DEPTH))";
    // The list's state read from the free count, which also counts held handles.
    reject_mutation(
        &dir,
        "assign empty  = (_len_r == '0);",
        &format!("assign empty  = {pool};"),
    );
    reject_mutation(
        &dir,
        "assign length = _len_r;",
        "assign length = CNT_W'(DEPTH) - _fl_cnt;",
    );
    // A delete accepted on an empty list returns a held slot to the free list.
    let earlier = "!(_ll_go_alloc || _ll_go_free || _ll_go_insert_tail)";
    reject_mutation(
        &dir,
        &format!("assign _ll_rdy_delete_head = _ll_idle && {earlier} && (_len_r != '0);"),
        &format!("assign _ll_rdy_delete_head = _ll_idle && {earlier} && !{pool};"),
    );
    // With a handle held, the first insert is not taken for the first node,
    // so the head register is not written and the delete returns another slot.
    reject_mutation(
        &dir,
        "_ctrl_insert_tail_was_empty <= (_len_r == '0);",
        &format!("_ctrl_insert_tail_was_empty <= {pool};"),
    );
    // The pool side of the contract.
    reject_mutation(
        &dir,
        "assign full   = (_fl_cnt == '0);",
        "assign full   = (_len_r == CNT_W'(DEPTH));",
    );
    reject_mutation(
        &dir,
        "_ctrl_alloc_resp_handle <= _fl_mem[_fl_rdp[HANDLE_W-1:0]];",
        "_ctrl_alloc_resp_handle <= _head_r;",
    );
    reject_mutation(
        &dir,
        "_fl_mem[_fl_wrp[HANDLE_W-1:0]] <= free_req_handle;",
        "_fl_mem[_fl_wrp[HANDLE_W-1:0]] <= _head_r;",
    );
    reject_mutation(
        &dir,
        "<= insert_tail_req_data;",
        "<= ~insert_tail_req_data;",
    );
    reject_mutation(
        &dir,
        "_head_r <= _next_mem[_ctrl_delete_head_slot];",
        "_head_r <= _next_mem[_head_r + 1'b1];",
    );
    // One op at a time is the RTL's doing, proved as `Linklist.quiet`. Take
    // one term out of the ready logic and two controllers write the free
    // list, or an insert and a delete meet on a one-word list.
    for (term, without) in [
        // alloc and free in one cycle
        (
            "assign _ll_rdy_free = _ll_idle && !(_ll_go_alloc) &&",
            "assign _ll_rdy_free = _ll_idle &&",
        ),
        // alloc and an accepted insert in one cycle
        (
            "assign _ll_rdy_insert_tail = _ll_idle && !(_ll_go_alloc || _ll_go_free) &&",
            "assign _ll_rdy_insert_tail = _ll_idle && !(_ll_go_free) &&",
        ),
        // free and an accepted insert in one cycle
        (
            "assign _ll_rdy_insert_tail = _ll_idle && !(_ll_go_alloc || _ll_go_free) &&",
            "assign _ll_rdy_insert_tail = _ll_idle && !(_ll_go_alloc) &&",
        ),
        // an insert and a delete accepted together
        (
            "assign _ll_rdy_delete_head = _ll_idle && !(_ll_go_alloc || _ll_go_free || _ll_go_insert_tail) &&",
            "assign _ll_rdy_delete_head = _ll_idle && !(_ll_go_alloc || _ll_go_free) &&",
        ),
        // an op accepted while a delete finishes
        (
            "assign _ll_idle = !(_ctrl_insert_tail_busy || _ctrl_delete_head_busy);",
            "assign _ll_idle = !(_ctrl_insert_tail_busy);",
        ),
        // an op accepted while an insert links its node
        (
            "assign _ll_idle = !(_ctrl_insert_tail_busy || _ctrl_delete_head_busy);",
            "assign _ll_idle = !(_ctrl_delete_head_busy);",
        ),
    ] {
        reject_mutation(&dir, term, without);
    }
    // A free with no handle held. The step statement sees the held handles
    // only as a count; that the freed handle is one of them is used by the
    // list induction, which has no counterexample to print.
    reject_weaker_env(
        &dir,
        "theorem transfer ",
        "theorem flags ",
        "(some : freeBeat s = true → n ≠ 0)",
        "(some : True)",
    );
}

// The largest accepted depth and a wide payload at a depth that is not a
// power of two. Kept apart from the mutation test because the last one takes
// minutes and several GB.
#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn linklist_pool_large_depths() {
    let tmp = tempfile::tempdir().unwrap();
    let four = include_str!("linklist_alloc_queue.arch");
    for (depth, width) in [(37, 64), (LINKLIST_POOL_MAX_DEPTH, 8)] {
        let (source, depth, width) = generated_linklist_pool(tmp.path(), four, depth, width);
        prove_linklist_pool(tmp.path(), &source, depth, width);
    }
}

fn generated_linklist_pool(
    tmp: &std::path::Path,
    four: &str,
    depth: u32,
    width: u32,
) -> (String, u32, u32) {
    let file = tmp.join(format!("pool{depth}.arch"));
    std::fs::write(&file, linklist_pool(four, depth, width)).unwrap();
    (file.to_str().unwrap().to_string(), depth, width)
}

fn prove_linklist_pool(tmp: &std::path::Path, source: &str, depth: u32, width: u32) {
    let out = arch()
        .args([source, "--out-dir"])
        .arg(tmp.join(format!("Pool{depth}")))
        .output()
        .unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        ok && log.contains(&format!("PROVED AllocQueue (depth {depth}, width {width})"))
            && log.contains("for requests that meet Linklist.Env")
            && log.contains("Linklist.ordered_payloads")
            && log.contains("Linklist.conservation")
            && log.contains("Linklist.status")
            && log.contains("Linklist.held_handles")
            && log.contains("Linklist.responses")
            && log.contains("Linklist.allocation")
            && !log.contains("sorryAx"),
        "{log}"
    );
}

// Weaken one part of what the proof asks of the requests, between two marks
// in the proof text, and check the proof again on the unchanged RTL. Every
// part must be needed: the solver must find a counterexample.
fn reject_weaker_env(dir: &std::path::Path, from: &str, to: &str, clause: &str, weaker: &str) {
    let file = dir.join("Linklist.lean");
    let proof = std::fs::read_to_string(&file).unwrap();
    let start = proof.find(from).unwrap();
    let end = start + proof[start..].find(to).unwrap();
    assert_eq!(proof[start..end].matches(clause).count(), 1, "{clause}");
    let changed = format!(
        "{}{}{}",
        &proof[..start],
        proof[start..end].replace(clause, weaker),
        &proof[end..]
    );
    std::fs::write(&file, changed).unwrap();
    let out = Command::new("lake")
        .current_dir("proofs/lean_yosys")
        .args(["env", "lean", "-s131072"])
        .arg(&file)
        .output()
        .unwrap();
    std::fs::write(file, proof).unwrap();
    assert!(!out.status.success(), "{clause}");
    let log = report(out);
    assert!(
        log.contains("The prover found a counterexample"),
        "{clause}: {log}"
    );
}

// Several queues on one pool. Each mutation removes one piece of the overlap
// handling, sends a request to the wrong queue, or breaks the list itself.
#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn linklist_multi_queue_proofs_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    prove_linklist_multi_queue(
        tmp.path(),
        "tests/linklist_multi_queue.arch",
        "Fixture",
        (8, 8, 2),
    );
    // One-bit handles and payload, counts that fill their register (3 and 7),
    // a depth that is not a power of two, and two-bit and three-bit head indices.
    for shape in [(2, 1, 2), (3, 8, 2), (4, 8, 2), (6, 8, 4), (7, 8, 8)] {
        let (depth, width, heads) = shape;
        let file = tmp.path().join(format!("multi{depth}_{heads}.arch"));
        std::fs::write(&file, linklist_multi_queue(depth, width, heads)).unwrap();
        prove_linklist_multi_queue(
            tmp.path(),
            file.to_str().unwrap(),
            &format!("Multi{depth}_{heads}"),
            shape,
        );
    }
    reject_linklist_multi_mutations(&tmp.path().join("Multi4_2"));
    let dir = tmp.path().join("Multi6_4");
    reject_linklist_multi_mutations(&dir);
    // Reset fills the free list with distinct handles, two of which (6 and
    // 7) name no slot.
    reject_mutation(
        &dir,
        "_fl_mem[_ll_i] <= HANDLE_W'(_ll_i);",
        "_fl_mem[_ll_i] <= HANDLE_W'(_ll_i + 2);",
    );
}

// The same proof text at a larger depth that is not a power of two, and at
// the largest accepted depth. Kept apart because the last one takes minutes.
#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn linklist_multi_queue_large_depths() {
    let tmp = tempfile::tempdir().unwrap();
    for shape in [(37, 64, 4), (LINKLIST_MAX_DEPTH, 8, 2)] {
        let (depth, width, heads) = shape;
        let file = tmp.path().join(format!("multi{depth}_{heads}.arch"));
        std::fs::write(&file, linklist_multi_queue(depth, width, heads)).unwrap();
        prove_linklist_multi_queue(
            tmp.path(),
            file.to_str().unwrap(),
            &format!("Multi{depth}_{heads}"),
            shape,
        );
    }
}

// A stack: `insert_head` and `delete_head`. The order of overlapping ops is
// visible in the words returned, so each mutation that moves a request to the
// other side of an overlapping one must fail, as must the list damage.
#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn linklist_stack_proofs_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    prove_linklist_stack(tmp.path(), "tests/linklist_stack.arch", "Fixture", 8, 8);
    // With a tail register, which a stack writes and never reads.
    let tail = tmp.path().join("tail.arch");
    let text = linklist_stack(5, 8).replace("kind singly;", "kind singly;\n  track tail: true;");
    assert!(text.contains("track tail: true;"));
    std::fs::write(&tail, text).unwrap();
    prove_linklist_stack(tmp.path(), tail.to_str().unwrap(), "Tail", 5, 8);
    // One-bit handles and payload, counts that fill their register (3 and 7)
    // and a depth that is not a power of two.
    for (depth, width) in [(2, 1), (3, 8), (4, 8), (6, 8), (7, 8)] {
        let file = tmp.path().join(format!("stack{depth}.arch"));
        std::fs::write(&file, linklist_stack(depth, width)).unwrap();
        prove_linklist_stack(
            tmp.path(),
            file.to_str().unwrap(),
            &format!("Stack{depth}"),
            depth,
            width,
        );
    }
    reject_linklist_stack_mutations(&tmp.path().join("Stack4"));
    let dir = tmp.path().join("Stack6");
    reject_linklist_stack_mutations(&dir);
    // Reset fills the free list with distinct handles, two of which (6 and
    // 7) name no slot.
    reject_mutation(
        &dir,
        "_fl_mem[_ll_i] <= HANDLE_W'(_ll_i);",
        "_fl_mem[_ll_i] <= HANDLE_W'(_ll_i + 2);",
    );
}

// The same proof text at a larger depth that is not a power of two, and at
// the largest accepted depth. Kept apart because the last one takes minutes.
#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn linklist_stack_large_depths() {
    let tmp = tempfile::tempdir().unwrap();
    for (depth, width) in [(37, 64), (LINKLIST_MAX_DEPTH, 8)] {
        let file = tmp.path().join(format!("stack{depth}.arch"));
        std::fs::write(&file, linklist_stack(depth, width)).unwrap();
        prove_linklist_stack(
            tmp.path(),
            file.to_str().unwrap(),
            &format!("Stack{depth}"),
            depth,
            width,
        );
    }
}

fn prove_linklist_stack(tmp: &std::path::Path, source: &str, dir: &str, depth: u32, width: u32) {
    let out = arch()
        .args([source, "--out-dir"])
        .arg(tmp.join(dir))
        .output()
        .unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        ok && log.contains(&format!("PROVED LinkStack (depth {depth}, width {width})"))
            && log.contains("last in, first out")
            && log.contains("Linklist.last_in_first_out")
            && log.contains("Linklist.conservation")
            && log.contains("Linklist.status")
            && log.contains("Linklist.responses")
            && !log.contains("sorryAx"),
        "{log}"
    );
}

// The stack fixture with another depth and payload width.
fn linklist_stack(depth: u32, width: u32) -> String {
    let fixture = include_str!("linklist_stack.arch");
    let handle = depth.next_power_of_two().ilog2().max(1);
    let count = (depth + 1).next_power_of_two().ilog2();
    let text = fixture
        .replace("DEPTH: const = 8", &format!("DEPTH: const = {depth}"))
        .replace("UInt<8>", &format!("UInt<{width}>"))
        .replace(
            "resp_handle: out UInt<3>",
            &format!("resp_handle: out UInt<{handle}>"),
        )
        .replace("length: out UInt<4>", &format!("length: out UInt<{count}>"));
    assert!(text.contains(&format!("DEPTH: const = {depth};")));
    assert!(text.contains(&format!("resp_handle: out UInt<{handle}>;")));
    text
}

fn reject_linklist_stack_mutations(dir: &std::path::Path) {
    let count = "_fl_cnt <= _fl_cnt - CNT_W'(_ll_ins_take) + CNT_W'(_ll_del_give);";
    let link = "<= _ll_del_give ? _next_mem[_ctrl_delete_head_slot] : _head_r;";
    let head = "if (_ctrl_insert_head_busy) _head_r <= _ctrl_insert_head_resp_handle;\n      \
                else if (_ll_del_give) _head_r <= _next_mem[_ctrl_delete_head_slot];";
    let mutations = [
        // The three pieces of the overlap handling, each as it was before
        // the fix. A delete accepted while a node links reads the old head.
        (
            "assign _ll_head = _ctrl_insert_head_busy ? _ctrl_insert_head_resp_handle : _head_r;",
            "assign _ll_head = _head_r;",
        ),
        // A node linking while a delete finishes points at the freed node.
        (link, "<= _head_r;"),
        // The finishing delete's head write wins over the linking insert's.
        (
            head,
            "if (_ll_del_give) _head_r <= _next_mem[_ctrl_delete_head_slot];\n      \
             else if (_ctrl_insert_head_busy) _head_r <= _ctrl_insert_head_resp_handle;",
        ),
        // The free count: one side's change is lost.
        (
            count,
            "_fl_cnt <= _ll_ins_take ? _fl_cnt - 1'b1 : _fl_cnt + CNT_W'(_ll_del_give);",
        ),
        (count, "_fl_cnt <= _fl_cnt - CNT_W'(_ll_ins_take);"),
        (count, "_fl_cnt <= _fl_cnt + CNT_W'(_ll_del_give);"),
        // The list itself.
        (link, "<= _next_mem[_ctrl_delete_head_slot];"),
        (
            head,
            "if (_ll_del_give) _head_r <= _next_mem[_ctrl_delete_head_slot];",
        ),
        (
            "else if (_ll_del_give) _head_r <= _next_mem[_ctrl_delete_head_slot];",
            "else if (_ll_del_give) _head_r <= _next_mem[_next_mem[_ctrl_delete_head_slot]];",
        ),
        // The response word and the held slot come from the stale head.
        (
            "_ctrl_delete_head_resp_data <= _data_mem[_ll_head];",
            "_ctrl_delete_head_resp_data <= _data_mem[_head_r];",
        ),
        (
            "_ctrl_delete_head_slot      <= _ll_head;",
            "_ctrl_delete_head_slot      <= _head_r;",
        ),
        (
            "_data_mem[_fl_mem[_fl_rdp[HANDLE_W-1:0]]] <= insert_head_req_data;",
            "_data_mem[_head_r] <= insert_head_req_data;",
        ),
        // The free list.
        ("        _fl_rdp <= _fl_rdp_nxt;\n", ""),
        ("        _fl_wrp <= _fl_wrp_nxt;\n", ""),
        // Handshake and status.
        (
            "assign delete_head_req_ready = !_ctrl_delete_head_busy && !(_fl_cnt == CNT_W'(DEPTH));",
            "assign delete_head_req_ready = !(_fl_cnt == CNT_W'(DEPTH));",
        ),
        (
            "assign insert_head_req_ready = !_ctrl_insert_head_busy && !(_fl_cnt == '0);",
            "assign insert_head_req_ready = !_ctrl_insert_head_busy;",
        ),
        (
            "if (!_ctrl_delete_head_busy && delete_head_req_valid && !(_fl_cnt == CNT_W'(DEPTH))) begin",
            "if (!_ctrl_delete_head_busy && delete_head_req_valid) begin",
        ),
        (
            "_ctrl_delete_head_resp_v <= 1'b1;",
            "_ctrl_delete_head_resp_v <= 1'b0;",
        ),
        (
            "assign empty  = (_fl_cnt == CNT_W'(DEPTH));",
            "assign empty  = (_fl_cnt == CNT_W'(DEPTH - 1));",
        ),
        // Reset.
        (
            "      _fl_cnt <= CNT_W'(DEPTH);\n      _head_r",
            "      _fl_cnt <= CNT_W'(DEPTH - 1);\n      _head_r",
        ),
        (
            "_fl_mem[_ll_i] <= HANDLE_W'(_ll_i);",
            "_fl_mem[_ll_i] <= '0;",
        ),
    ];
    for (original, replacement) in &mutations {
        reject_mutation(dir, original, replacement);
    }
}

fn prove_linklist_multi_queue(
    tmp: &std::path::Path,
    source: &str,
    dir: &str,
    (depth, width, heads): (u32, u32, u32),
) {
    let out = arch()
        .args([source, "--out-dir"])
        .arg(tmp.join(dir))
        .output()
        .unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        ok && log.contains(&format!(
            "PROVED LinkMultiQueue (depth {depth}, width {width}, {heads} heads)"
        )) && log.contains("Linklist.ordered_payloads")
            && log.contains("Linklist.conservation")
            && log.contains("Linklist.status")
            && log.contains("Linklist.responses")
            && !log.contains("sorryAx"),
        "{log}"
    );
}

const LINKLIST_MAX_HEADS: u32 = 8;

// The two-head fixture with another depth, payload width and number of heads.
fn linklist_multi_queue(depth: u32, width: u32, heads: u32) -> String {
    let fixture = include_str!("linklist_multi_queue.arch");
    let handle = depth.next_power_of_two().ilog2().max(1);
    let count = (depth + 1).next_power_of_two().ilog2();
    let index = heads.next_power_of_two().ilog2();
    let text = fixture
        .replace("DEPTH: const = 8", &format!("DEPTH: const = {depth}"))
        .replace(
            "NUM_HEADS: const = 2",
            &format!("NUM_HEADS: const = {heads}"),
        )
        .replace("UInt<8>", &format!("UInt<{width}>"))
        .replace(
            "req_head_idx: in UInt<1>",
            &format!("req_head_idx: in UInt<{index}>"),
        )
        .replace(
            "resp_handle:  out UInt<3>",
            &format!("resp_handle:  out UInt<{handle}>"),
        )
        .replace("length: out UInt<4>", &format!("length: out UInt<{count}>"));
    assert!(text.contains(&format!("DEPTH: const = {depth};")));
    text
}

fn reject_linklist_multi_mutations(dir: &std::path::Path) {
    let (ins, del) = ("_ctrl_insert_tail_head_idx", "_ctrl_delete_head_head_idx");
    let mutations = [
        // The free count as it was before the fix: a finishing delete
        // overwrites the decrement of an insert accepted in the same cycle.
        (
            "_fl_cnt <= _fl_cnt - CNT_W'(_ll_ins_take) + CNT_W'(_ll_del_give);".to_string(),
            "if (_ll_del_give) _fl_cnt <= _fl_cnt + 1'b1; else _fl_cnt <= _fl_cnt - CNT_W'(_ll_ins_take);".to_string(),
        ),
        // The length of one head as it was: the finishing delete's write
        // wins over the linking insert's, in either position.
        (
            format!("if (_ctrl_insert_tail_busy && !_ll_same) _length_r[{ins}]"),
            format!("if (_ctrl_insert_tail_busy) _length_r[{ins}]"),
        ),
        (
            format!("if (_ll_del_give && !_ll_same) _length_r[{del}]"),
            format!("if (_ll_del_give) _length_r[{del}]"),
        ),
        // The busy delete removes the only linked node, so the insert is first.
        (
            format!(" || (_ll_same && _length_r[{ins}] == CNT_W'(1));"),
            ";".to_string(),
        ),
        // The first node must set the head even when a delete finishes too.
        (
            "if (_ctrl_insert_tail_busy && _ll_ins_first) _head_r".to_string(),
            "if (_ctrl_insert_tail_busy && _ll_ins_first && !_ll_same) _head_r".to_string(),
        ),
        // Requests served on a queue they did not name.
        (
            format!("{ins}  <= insert_tail_req_head_idx;"),
            format!("{ins}  <= ~insert_tail_req_head_idx;"),
        ),
        (
            "_ctrl_delete_head_slot      <= _head_r[delete_head_req_head_idx];".to_string(),
            "_ctrl_delete_head_slot      <= _head_r[~delete_head_req_head_idx];".to_string(),
        ),
        (
            "_ctrl_delete_head_resp_data <= _data_mem[_head_r[delete_head_req_head_idx]];"
                .to_string(),
            "_ctrl_delete_head_resp_data <= _data_mem[_head_r[~delete_head_req_head_idx]];"
                .to_string(),
        ),
        // A delete is ready when any queue holds a word, as on a single queue.
        (
            "assign delete_head_req_ready = !_ctrl_delete_head_busy && (_length_r[delete_head_req_head_idx] != '0);".to_string(),
            "assign delete_head_req_ready = !_ctrl_delete_head_busy && !(_fl_cnt == CNT_W'(DEPTH));".to_string(),
        ),
        (
            "if (!_ctrl_delete_head_busy && delete_head_req_valid && (_length_r[delete_head_req_head_idx] != '0)) begin".to_string(),
            "if (!_ctrl_delete_head_busy && delete_head_req_valid && !(_fl_cnt == CNT_W'(DEPTH))) begin".to_string(),
        ),
        // The tail of the queue stays put, or the tail of another queue moves.
        (
            format!("_tail_r[{ins}] <= _ctrl_insert_tail_resp_handle;"),
            format!("_tail_r[{ins}] <= _tail_r[{ins}];"),
        ),
        (
            format!("_tail_r[{ins}] <= _ctrl_insert_tail_resp_handle;"),
            format!("_tail_r[~{ins}] <= _ctrl_insert_tail_resp_handle;"),
        ),
        (
            "<= insert_tail_req_data;".to_string(),
            "<= ~insert_tail_req_data;".to_string(),
        ),
        // Return a slot that is still linked.
        (
            "_fl_mem[_fl_wrp[HANDLE_W-1:0]] <= _ctrl_delete_head_slot;".to_string(),
            format!("_fl_mem[_fl_wrp[HANDLE_W-1:0]] <= _tail_r[{del}];"),
        ),
        // Follow the wrong link, or advance the head of another queue.
        (
            format!("_head_r[{del}] <= _next_mem[_ctrl_delete_head_slot];"),
            format!("_head_r[{del}] <= _next_mem[_head_r[{del}] + 1'b1];"),
        ),
        (
            format!("_head_r[{del}] <= _next_mem[_ctrl_delete_head_slot];"),
            format!("_head_r[~{del}] <= _next_mem[_ctrl_delete_head_slot];"),
        ),
        // Write the link of a new node into a slot that is not the tail.
        (
            format!("_next_mem[_tail_r[{ins}]] <= _ctrl_insert_tail_resp_handle;"),
            format!("_next_mem[_tail_r[{ins}] ^ 1'b1] <= _ctrl_insert_tail_resp_handle;"),
        ),
        // Reset puts slot 0 on the free list once per entry, or leaves a
        // queue with a length and no nodes.
        (
            "_fl_mem[_ll_i] <= HANDLE_W'(_ll_i);".to_string(),
            "_fl_mem[_ll_i] <= '0;".to_string(),
        ),
        (
            "_length_r[_ll_i] <= '0;".to_string(),
            "_length_r[_ll_i] <= CNT_W'(1);".to_string(),
        ),
        (
            "assign full   = (_fl_cnt == '0);".to_string(),
            "assign full   = 1'b0;".to_string(),
        ),
    ];
    for (original, replacement) in &mutations {
        reject_mutation(dir, original, replacement);
    }
}

fn generated_linklist_queue(
    tmp: &std::path::Path,
    depth: u32,
    width: u32,
) -> (String, String, &'static str, u32, u32) {
    let file = tmp.join(format!("queue{depth}.arch"));
    let six = include_str!("linklist_queue6.arch");
    std::fs::write(&file, linklist_queue(six, depth, width)).unwrap();
    (
        file.to_str().unwrap().to_string(),
        format!("Generated{depth}"),
        "LinkQueue",
        depth,
        width,
    )
}

fn prove_linklist_queue(
    tmp: &std::path::Path,
    source: &str,
    dir: &str,
    name: &str,
    depth: u32,
    width: u32,
) {
    let out = arch()
        .args([source, "--out-dir"])
        .arg(tmp.join(dir))
        .output()
        .unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        ok && log.contains(&format!("PROVED {name} (depth {depth}, width {width})"))
            && log.contains("Linklist.ordered_payloads")
            && log.contains("Linklist.conservation")
            && log.contains("Linklist.status")
            && log.contains("Linklist.responses")
            && !log.contains("sorryAx"),
        "{log}"
    );
}

const LINKLIST_MAX_DEPTH: u32 = 128;

const LINKLIST_POOL_MAX_DEPTH: u32 = 128;

// The depth-four pool fixture with another depth and payload width.
fn linklist_pool(four: &str, depth: u32, width: u32) -> String {
    let handle = depth.next_power_of_two().ilog2();
    let count = (depth + 1).next_power_of_two().ilog2();
    let text = four
        .replace("DEPTH: const = 4", &format!("DEPTH: const = {depth}"))
        .replace("UInt<8>", &format!("UInt<{width}>"))
        .replace("UInt<2>", &format!("UInt<{handle}>"))
        .replace("length: out UInt<3>", &format!("length: out UInt<{count}>"));
    assert_ne!(text, four);
    text
}

// The depth-six fixture with another depth and payload width.
fn linklist_queue(six: &str, depth: u32, width: u32) -> String {
    let handle = depth.next_power_of_two().ilog2();
    let count = (depth + 1).next_power_of_two().ilog2();
    let text = six
        .replace("DEPTH: const = 6", &format!("DEPTH: const = {depth}"))
        .replace("UInt<8>", &format!("UInt<{width}>"))
        .replace(
            "resp_handle: out UInt<3>",
            &format!("resp_handle: out UInt<{handle}>"),
        )
        .replace("length: out UInt<3>", &format!("length: out UInt<{count}>"));
    assert_ne!(text, six);
    text
}

fn reject_linklist_mutations(dir: &std::path::Path) {
    // The free count as it was before the fix: a finishing delete overwrites
    // the decrement of an insert accepted in the same cycle.
    reject_mutation(
        dir,
        "_fl_cnt <= _fl_cnt - CNT_W'(_ll_ins_take) + CNT_W'(_ll_del_give);",
        "if (_ll_del_give) _fl_cnt <= _fl_cnt + 1'b1; else _fl_cnt <= _fl_cnt - CNT_W'(_ll_ins_take);",
    );
    // A delete accepted while the first node is being linked reads a stale head.
    reject_mutation(
        dir,
        "? _ctrl_insert_tail_resp_handle : _head_r;",
        "? _head_r : _head_r;",
    );
    // The busy delete removes the only linked node, so the insert is first.
    reject_mutation(
        dir,
        "|| (_ll_del_give && _fl_cnt == CNT_W'(DEPTH - 2));",
        ";",
    );
    reject_mutation(
        dir,
        "_tail_r <= _ctrl_insert_tail_resp_handle;",
        "_tail_r <= _tail_r;",
    );
    reject_mutation(dir, "<= insert_tail_req_data;", "<= ~insert_tail_req_data;");
    // Return a slot that is still linked.
    reject_mutation(
        dir,
        "_fl_mem[_fl_wrp[HANDLE_W-1:0]] <= _ctrl_delete_head_slot;",
        "_fl_mem[_fl_wrp[HANDLE_W-1:0]] <= _tail_r;",
    );
    reject_mutation(
        dir,
        "_head_r <= _next_mem[_ctrl_delete_head_slot];",
        "_head_r <= _next_mem[_head_r + 1'b1];",
    );
    // Write the link of a new node into a slot that is not the tail.
    reject_mutation(
        dir,
        "_next_mem[_tail_r] <= _ctrl_insert_tail_resp_handle;",
        "_next_mem[_tail_r ^ 1'b1] <= _ctrl_insert_tail_resp_handle;",
    );
    // Reset puts slot 0 on the free list once per entry.
    reject_mutation(
        dir,
        "_fl_mem[_ll_i] <= HANDLE_W'(_ll_i);",
        "_fl_mem[_ll_i] <= '0;",
    );
    reject_mutation(
        dir,
        "assign full   = (_fl_cnt == '0);",
        "assign full   = 1'b0;",
    );
    reject_unreset_flag(
        dir,
        "linklist",
        "Linklist.lean",
        "clk",
        "delete_head_resp_valid",
        "_ctrl_delete_head_resp_v",
    );
}

fn reject_mutation(dir: &std::path::Path, original: &str, replacement: &str) {
    let (stem, proof) = if dir.join("Linklist.lean").exists() {
        ("linklist", "Linklist.lean")
    } else if dir.join("Arbiter.lean").exists() {
        ("arbiter", "Arbiter.lean")
    } else if dir.join("Pipeline.lean").exists() {
        ("pipeline", "Pipeline.lean")
    } else {
        ("fifo", "Fifo.lean")
    };
    reject_rtl_mutation(dir, stem, proof, original, replacement);
}

// Gate an output with a flag that has no reset and is only ever set. Plain
// Yosys `opt` treats its power-up value as a don't-care and replaces the flag
// with constant one, which hides the gate. The flag must stay a state bit in
// the exported model and the proof must fail.
fn reject_unreset_flag(
    dir: &std::path::Path,
    stem: &str,
    proof: &str,
    clock: &str,
    output: &str,
    source: &str,
) {
    let original = format!("  assign {output} = {source};");
    let flagged = format!(
        "  logic armed;\n  always_ff @(posedge {clock}) if (!rst && {source}) armed <= 1'b1;\n  \
         assign {output} = {source} && armed;"
    );
    reject_rtl_mutation(dir, stem, proof, &original, &flagged);
    assert_flag_is_state(dir, stem);
}

// reject_rtl_mutation leaves the mutant's transition system on disk.
fn assert_flag_is_state(dir: &std::path::Path, stem: &str) {
    let model = std::fs::read_to_string(dir.join(format!("{stem}.smt2"))).unwrap();
    let line = model
        .lines()
        .find(|l| l.starts_with("(define-fun") && l.contains("_n armed|"))
        .expect("armed missing from the exported model");
    assert!(
        !line.ends_with("Bool true)") && !line.ends_with("Bool false)"),
        "armed was folded to a constant: {line}"
    );
}

fn reject_rtl_mutation(
    dir: &std::path::Path,
    stem: &str,
    proof: &str,
    original: &str,
    replacement: &str,
) {
    let file = dir.join(format!("{stem}.sv"));
    let rtl = std::fs::read_to_string(&file).unwrap();
    let mutant = rtl.replace(original, replacement);
    assert_ne!(rtl, mutant);
    std::fs::write(&file, mutant).unwrap();
    assert!(Command::new("yosys")
        .current_dir(dir)
        .arg("-qs")
        .arg(format!("{stem}.ys"))
        .status()
        .unwrap()
        .success());
    let out = Command::new("lake")
        .current_dir("proofs/lean_yosys")
        .args(["env", "lean", "-s131072"])
        .arg(dir.join(proof))
        .output()
        .unwrap();
    std::fs::write(file, rtl).unwrap();
    assert!(!out.status.success());
    let log = report(out);
    assert!(
        log.contains("The prover found a counterexample")
            || (proof == "BufMgr.lean"
                && log.contains("The prover found a potentially spurious counterexample")),
        "{replacement}: {log}"
    );
}

#[test]
fn rejects_two_clocks_in_one_domain() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("bad.arch");
    let rtl = include_str!("../examples/nic400/Nic400ArCdcFifo.arch");
    std::fs::write(&file, rtl.replace("Clock<SClkDom>", "Clock<MClkDom>")).unwrap();
    let out = arch().arg(file).output().unwrap();
    assert!(!out.status.success());
    let log = report(out);
    assert!(log.contains("distinct domains"), "{log}");
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn dual_clock_fifo_proofs_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, depth, width) in [
        ("Nic400ArCdcFifo", 8, 64),
        ("Nic400RCdcFifo", 8, 38),
        ("Nic400GpvArCdcFifo", 8, 45),
        ("Nic400GpvAwCdcFifo", 8, 45),
        ("Nic400GpvBCdcFifo", 8, 6),
        ("Nic400GpvRCdcFifo", 8, 39),
        ("Nic400GpvWCdcFifo", 8, 37),
        ("AsyncBridge", 32, 8),
    ] {
        let source = if name == "AsyncBridge" {
            "examples/async_fifo.arch".to_owned()
        } else {
            format!("examples/nic400/{name}.arch")
        };
        let out = arch()
            .arg(source)
            .arg("--out-dir")
            .arg(tmp.path().join(name))
            .output()
            .unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(
            ok && log.contains(&format!("PROVED {name} (depth {depth}, width {width})"))
                && log.contains("Fifo.crossing")
                && log.contains("Fifo.eventual_delivery")
                && !log.contains("sorryAx"),
            "{log}"
        );
        println!("{log}");
    }
    let dir = tmp.path().join("Nic400GpvBCdcFifo");
    reject_mutation(
        &dir,
        "wr_ptr_gray_sync <= wr_ptr_gray_s1;",
        "wr_ptr_gray_sync <= wr_ptr_gray;",
    );
    reject_mutation(&dir, "posedge rd_clk", "posedge wr_clk");
    reject_mutation(&dir, "<= push_data;", "<= ~push_data;");
    // This path lowers through clk2fflogic and never ran `opt`.
    reject_unreset_flag(&dir, "fifo", "Fifo.lean", "rd_clk", "pop_valid", "!empty_r");
}

fn prove_arbiter(root: &std::path::Path, sources: &[&str], name: &str, rotates: bool, lock: bool) {
    let out = arch()
        .args(sources)
        .args(["--top", name, "--out-dir"])
        .arg(root.join(name))
        .output()
        .unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        ok && log.contains(&format!("PROVED {name} via Lean"))
            && log.contains("Arbiter.exclusive")
            && log.contains("Arbiter.priority_correct")
            && log.contains("Arbiter.fairness") == rotates
            && log.contains("Arbiter.cycle_bound") == (rotates && !lock)
            && log.contains("Arbiter.lock_step") == lock
            && !log.contains("sorryAx"),
        "{log}"
    );
    println!("{log}");
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn arbiter_proofs_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for (source, name, rotates) in [
        (
            "tests/native_arbiter_indexed_handshake/Probe.arch",
            "NativeIndexedHandshakeArb",
            false,
        ),
        ("examples/bus_arbiter.arch", "BusArbiter", true),
        ("examples/dma_engine.arch", "MemArbiter", true),
        (
            "examples/nic400/Nic400ArbiterPolicy.arch",
            "Nic400QosArbiter",
            true,
        ),
    ] {
        prove_arbiter(root, &[source], name, rotates, false);
    }
    let qos = root.join("Nic400QosArbiter");
    reject_mutation(&qos, "req_ready = grant_onehot;", "req_ready = req_valid;");
    reject_mutation(&qos, "m01 > m23 ? m01 : m23", "m01 < m23 ? m01 : m23");
    reject_mutation(
        &qos,
        "last_grant_r <= grant_onehot;",
        "last_grant_r <= ~grant_onehot;",
    );
    reject_mutation(
        &root.join("NativeIndexedHandshakeArb"),
        "pri_i = 0; pri_i < 4; pri_i++",
        "pri_i = 3; pri_i >= 0; pri_i--",
    );
    reject_mutation(
        &root.join("BusArbiter"),
        "grant_requester + 1'b1",
        "grant_requester + 1'b0",
    );
    // Arbiter outputs are driven from always_comb, so declare the flag first
    // and let the helper swap the grant assignment.
    let bus = root.join("BusArbiter");
    let rtl = std::fs::read_to_string(bus.join("arbiter.sv")).unwrap();
    let declared = rtl.replacen(
        "  always_ff @(posedge clk) begin",
        "  logic armed;\n  always_ff @(posedge clk) if (!rst && |request_valid) armed <= 1'b1;\n  \
         always_ff @(posedge clk) begin",
        1,
    );
    assert_ne!(rtl, declared);
    std::fs::write(bus.join("arbiter.sv"), declared).unwrap();
    reject_mutation(
        &bus,
        "        grant_valid = 1'b1;",
        "        grant_valid = armed;",
    );
    std::fs::write(bus.join("arbiter.sv"), rtl).unwrap();
    assert_flag_is_state(&bus, "arbiter");
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn nic400_generated_lock_arbiters() {
    let tmp = tempfile::tempdir().unwrap();
    for (parent, locks, rotates) in [
        (
            "Nic400MasterPort",
            &["ar_ch", "aw_ch", "r_ch", "b_ch"][..],
            false,
        ),
        (
            "Nic400SlavePort",
            &["ar_lock", "aw_lock", "r_demux_lock", "b_demux_lock"],
            true,
        ),
        ("Nic400Read2x2", &["s0_ar_ch", "s1_ar_ch"], true),
        ("Nic400AhbBridge", &["h_resp_lock"], false),
        ("Nic400AhbSlaveBridge", &["h_lock"], false),
        ("Nic400ApbBridge", &["apb_lock"], false),
        (
            "Nic400WidthAdapter",
            &["ar_lock", "aw_lock", "r_lock", "w_lock", "b_lock"],
            false,
        ),
    ] {
        for lock in locks {
            let name = format!("_arb_{parent}_{lock}");
            prove_arbiter(
                tmp.path(),
                &[
                    "examples/nic400/BusAxi4.arch",
                    "examples/nic400/BusAhbLite.arch",
                    "stdlib/BusApb.arch",
                    "examples/nic400/IncrHwdataFifo.arch",
                    &format!("examples/nic400/{parent}.arch"),
                ],
                &name,
                rotates,
                true,
            );
        }
    }
    reject_mutation(
        &tmp.path().join("_arb_Nic400SlavePort_ar_lock"),
        "&& !request_release[hold_owner_r]",
        "&& request_release[hold_owner_r]",
    );
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn pipeline_rtl_proofs_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    for (source, name) in [
        ("examples/simple_pipeline.arch", "SimplePipe"),
        ("examples/cpu_pipeline.arch", "CpuPipe"),
        (
            "tests/cvdp/pipelined_adder_32bit.arch",
            "pipelined_adder_32bit",
        ),
        ("tests/pipeline_stalled.arch", "StalledPipe"),
    ] {
        // A pipeline that computes ships its payload definitions beside it.
        let defs = source.replace(".arch", ".defs.lean");
        let mut run = arch();
        run.args([source, "--out-dir"]).arg(tmp.path().join(name));
        if std::path::Path::new(&defs).exists() {
            run.args(["--defs", &defs]);
        }
        let out = run.output().unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(
            ok && log.contains(&format!("PROVED {name} "))
                && log.contains("Pipe.conservation")
                && log.contains("Pipe.ordered_payloads")
                && log.contains("Pipe.lossless")
                && log.contains("Pipe.eventual_delivery")
                && log.contains("Pipe.ghost_order")
                && log.contains("Pipe.ghost_conservation")
                && log.contains("Pipe.ghost_erasure")
                && log.contains("Pipe.exactly_once")
                && !log.contains("sorryAx"),
            "{log}"
        );
        println!("{log}");
    }
    let stalled = tmp.path().join("StalledPipe");
    // Replay the original certificate against a duplicate, a misdirected
    // flush, a bypass of the oldest pending word, and bad result bits.
    reject_mutation(
        &stalled,
        "capture_stall ? 1'b0 : capture_valid_r",
        "capture_valid_r",
    );
    reject_mutation(&stalled, "if (kill_b) begin", "if (kill_a) begin");
    reject_mutation(
        &stalled,
        "commit_word <= buffer_word;",
        "commit_word <= capture_word;",
    );
    reject_mutation(
        &tmp.path().join("CpuPipe"),
        "writeback_rd <= execute_rd;",
        "writeback_rd <= ~execute_rd;",
    );
    reject_mutation(
        &tmp.path().join("CpuPipe"),
        "decode_rs1_fwd = execute_alu_result;",
        "decode_rs1_fwd = decode_rs1_val;",
    );
    reject_mutation(
        &tmp.path().join("pipelined_adder_32bit"),
        "assign Co = add3_c3;",
        "assign Co = ~add3_c3;",
    );
    reject_unreset_flag(
        &stalled,
        "pipeline",
        "Pipeline.lean",
        "clk",
        "out_valid",
        "commit_valid_r",
    );
}

const ADDER: &str = "tests/cvdp/pipelined_adder_32bit.arch";
const ADDER_DEFS: &str = "tests/cvdp/pipelined_adder_32bit.defs.lean";

// These fail before Yosys or Lean run.
#[test]
fn defs_file_is_checked_before_proving() {
    let tmp = tempfile::tempdir().unwrap();
    let good = std::fs::read_to_string(ADDER_DEFS).unwrap();
    let file = tmp.path().join("defs.lean");
    for (text, reason) in [
        (
            format!("{good}axiom cheat : False\n"),
            "may hold only def and abbrev, found `axiom cheat : False`",
        ),
        (
            good.replace(
                "def datapath (s _t : State) :=",
                "def datapath (s _t : State) := sorry --",
            ),
            "found `sorry`",
        ),
        (
            format!("{good}theorem clear : True := trivial\n"),
            "may hold only def and abbrev",
        ),
        (
            format!("{good}set_option maxRecDepth 2\n"),
            "may hold only def and abbrev",
        ),
        (good.replace("def data2 ", "def other "), "missing data2"),
        (String::new(), "found nothing"),
    ] {
        std::fs::write(&file, text).unwrap();
        let out = arch().arg(ADDER).arg("--defs").arg(&file).output().unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(!ok && log.contains(reason), "{reason}: {log}");
    }
    // No design is recognised by name: a computing pipeline needs the file.
    for source in [ADDER, "examples/cpu_pipeline.arch"] {
        let out = arch().arg(source).output().unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(!ok && log.contains("--defs describing the"), "{log}");
    }
    // Only a pipeline without wait stages takes the file.
    for source in [
        "tests/linklist_queue.arch",
        "tests/pipeline_wait_stage.arch",
    ] {
        let out = arch()
            .args([source, "--defs", ADDER_DEFS])
            .output()
            .unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(!ok && log.contains("--defs"), "{log}");
    }
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn defs_that_misdescribe_the_pipeline_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("defs.lean");
    let cpu = "examples/cpu_pipeline.arch";
    let cpu_defs = "examples/cpu_pipeline.defs.lean";
    let stall = "def stall1 (s : State) := hazard s";
    for (source, defs, from, to) in [
        // The offered sum is off by one.
        (
            ADDER,
            ADDER_DEFS,
            "(n_A s).setWidth 33 + (n_B s).setWidth 33⟩",
            "(n_A s).setWidth 33 + (n_B s).setWidth 33 + 1⟩",
        ),
        // The source is claimed never valid.
        (ADDER, ADDER_DEFS, "⟨n_start s,", "⟨false,"),
        // The last stage drops the carry.
        (
            ADDER,
            ADDER_DEFS,
            "def data3 (s : State) := BitVec.ofBool (n_Co s) ++ n_S s",
            "def data3 (s : State) := BitVec.ofBool false ++ n_S s",
        ),
        // A stage's stall condition is claimed never, then always, to hold.
        (cpu, cpu_defs, stall, "def stall1 (s : State) := false"),
        (cpu, cpu_defs, stall, "def stall1 (s : State) := true"),
    ] {
        let good = std::fs::read_to_string(defs).unwrap();
        assert!(good.contains(from), "stale mutation: {from}");
        std::fs::write(&file, good.replace(from, to)).unwrap();
        let out = arch()
            .arg(source)
            .arg("--defs")
            .arg(&file)
            .output()
            .unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(!ok && !log.contains("PROVED"), "accepted {to}: {log}");
    }
}

#[test]
fn rejects_unmodeled_wait_controls() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("wait.arch");
    let design = include_str!("pipeline_wait_stage.arch");
    for (source, reason) in [
        (
            design.replace(
                "end pipeline WaitPipe",
                "flush Fetch when mem_valid;\nend pipeline WaitPipe",
            ),
            "additional stalls or flushes",
        ),
        (
            design.replace("wait until mem_valid;", "wait until addr_in == 0;"),
            "pipeline control requires Bool inputs",
        ),
    ] {
        std::fs::write(&file, source).unwrap();
        let out = arch().arg(&file).output().unwrap();
        assert!(!out.status.success());
        let log = report(out);
        assert!(log.contains(reason), "{log}");
    }
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn pipeline_wait_delivery_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    // Exercise structural inference with independent widths, renamed stages,
    // a compound guard and an externally visible output-valid pin.
    let variant = tmp.path().join("Lookup.arch");
    let design = include_str!("pipeline_wait_stage.arch")
        .replace("WaitPipe", "Lookup")
        .replace("Fetch", "Capture")
        .replace("DataAccess", "LookupStage")
        .replace("Writeback", "Publish")
        .replace("addr_in: in UInt<32>", "addr_in: in UInt<12>")
        .replace("request_addr: out UInt<32>", "request_addr: out UInt<12>")
        .replace("addr: UInt<32>", "addr: UInt<12>")
        .replace(
            "port mem_valid:",
            "port pause: in Bool;\n  port done: out Bool;\n  port mem_valid:",
        )
        .replace(
            "wait until mem_valid;",
            "wait until mem_valid and not pause;",
        )
        .replace(
            "data_out = result;",
            "data_out = result;\n      done = valid_r;",
        );
    std::fs::write(&variant, design).unwrap();
    for (source, name) in [
        (variant.to_str().unwrap(), "Lookup"),
        ("tests/pipeline_wait_stage.arch", "WaitPipe"),
        ("tests/pipeline_log_wait.arch", "PipeLogWait"),
    ] {
        let out = arch()
            .args([source, "--out-dir"])
            .arg(tmp.path().join(name))
            .output()
            .unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(
            ok && log.contains(&format!("PROVED {name} "))
                && log.contains("Pipe.payload_provenance")
                && log.contains("Pipe.delayed_reply")
                && log.contains("Pipe.end_to_end")
                && log.contains("Pipe.response_contract")
                && log.contains("Pipe.dispatch_order")
                && log.contains("Pipe.conservation")
                && log.contains("Pipe.ordered_payloads")
                && log.contains("Pipe.eventual_delivery")
                && log.contains("Pipe.ghost_order")
                && log.contains("Pipe.ghost_conservation")
                && log.contains("Pipe.ghost_erasure")
                && log.contains("Pipe.exactly_once")
                && log.contains("Pipe.starvation")
                && !log.contains("sorryAx"),
            "{log}"
        );
        println!("{log}");
    }
    reject_mutation(
        &tmp.path().join("Lookup"),
        "assign done = publish_valid_r;",
        "assign done = !publish_valid_r;",
    );
    let dir = tmp.path().join("WaitPipe");
    // A live reply at writeback can belong to a younger request.
    reject_mutation(
        &dir,
        "writeback_result <= dataaccess_data;",
        "writeback_result <= mem_data;",
    );
    // A stuck FSM must fail the RTL step proof even under a fair environment.
    reject_mutation(
        &dir,
        "dataaccess_fsm_state <= '0;\n            dataaccess_valid_r",
        "dataaccess_fsm_state <= 1'd1;\n            dataaccess_valid_r",
    );
    reject_mutation(
        &dir,
        "dataaccess_valid_r <= fetch_valid_r;",
        "dataaccess_valid_r <= 1'b0;",
    );
    reject_mutation(
        &dir,
        "dataaccess_data <= mem_data;",
        "dataaccess_data <= ~mem_data;",
    );
    reject_mutation(
        &dir,
        "writeback_valid_r <= dataaccess_stall ? 1'b0 : dataaccess_valid_r;",
        "writeback_valid_r <= dataaccess_stall ? 1'b1 : dataaccess_valid_r;",
    );
    reject_mutation(&dir, "fetch_addr <= addr_in;", "fetch_addr <= ~addr_in;");
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn pipeline_multi_wait_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    for (source, name) in [
        ("tests/pipeline_wait_worker.arch", "WaitPipe"),
        (
            "tests/pipeline_wait_back_to_back.arch",
            "WaitPipeBackToBack",
        ),
        ("tests/pipeline_multi_wait.arch", "MultiWait"),
    ] {
        let out = arch()
            .args([source, "--out-dir"])
            .arg(tmp.path().join(name))
            .output()
            .unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(
            ok && log.contains(&format!("PROVED {name} "))
                && log.contains("Pipe.phase_step")
                && log.contains("Pipe.conservation")
                && log.contains("Pipe.eventual_delivery")
                && log.contains("Pipe.ghost_order")
                && log.contains("Pipe.ghost_conservation")
                && log.contains("Pipe.ghost_erasure")
                && log.contains("Pipe.exactly_once")
                && log.contains("Pipe.starvation")
                && !log.contains("sorryAx"),
            "{log}"
        );
        if name == "MultiWait" {
            assert!(
                log.contains("Pipe.dispatch_order")
                    && log.contains("Pipe.ordered_payloads")
                    && log.contains("Pipe.payload_provenance")
                    && log.contains("Pipe.delayed_reply")
                    && log.contains("Pipe.end_to_end")
                    && log.contains("Pipe.response_contract"),
                "{log}"
            );
        }
        println!("{log}");
    }
    let worker = tmp.path().join("WaitPipe");
    // Drop the inter-wait action only on the fast path (#590).
    reject_mutation(
        &worker,
        "if (go) begin\n            work_flag <= 1'b1;",
        "if (go) begin\n            work_flag <= 1'b0;",
    );
    // Suppress the do-body update on the exit edge.
    reject_mutation(
        &worker,
        "work_cnt <= 3'((work_cnt + 1));",
        "if (!ready) work_cnt <= 3'((work_cnt + 1));",
    );
    let multi = tmp.path().join("MultiWait");
    reject_mutation(&multi, "if (issue_ready) begin", "if (mem_valid) begin");
    reject_mutation(
        &multi,
        "dataaccess_fsm_state <= 2'd2;",
        "dataaccess_fsm_state <= 2'd3;",
    );
    reject_mutation(
        &multi,
        "dataaccess_fsm_state <= 2'd3;",
        "dataaccess_fsm_state <= 2'd2;",
    );
    // Fetch can already hold B when the final guard for A succeeds.
    reject_mutation(
        &multi,
        "dataaccess_data <= mem_data;",
        "dataaccess_data <= fetch_addr;",
    );
    // The first do body also runs on a failed idle dispatch.
    reject_mutation(
        &multi,
        "dataaccess_attempts <= (4 > 1 ? 4 : 1)'(dataaccess_attempts + 1);",
        "if (dataaccess_fsm_state != 0) dataaccess_attempts <= 4'(dataaccess_attempts + 1);",
    );
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn pipeline_wait_chain_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    // Exercise both end stages and the no-bubble source in the existing tutorial.
    let simple = include_str!("../examples/simple_pipeline.arch")
        .replace(
            "port clk:",
            "port begin_ok: in Bool;\n  port end_ok: in Bool;\n  port clk:",
        )
        .replace(
            "captured <= data_in;",
            "captured <= data_in;\n      wait until begin_ok;",
        )
        .replace(
            "result <= Fetch.captured;",
            "result <= Fetch.captured;\n      wait until end_ok;",
        );
    // Three waiting stages with an intervening ordinary register.
    let spaced = include_str!("pipeline_wait_chain.arch")
        .replace("WaitChain", "Spaced")
        .replace(
            "  stage Commit\n",
            "  stage Relay
    reg word: UInt<16> reset rst => 0;
    seq on clk rising
      word <= Decode.word;
    end seq
  end stage Relay

  stage Commit\n",
        )
        .replace(
            "word <= Decode.word;\n      wait until ack;",
            "word <= Relay.word;\n      wait until ack;",
        )
        .replace(
            "word <= Commit.word;",
            "word <= Commit.word;\n      wait until permit;",
        );
    for (source, name, count) in [
        (include_str!("pipeline_wait_chain.arch"), "WaitChain", 2),
        (&simple, "SimplePipe", 2),
        (&spaced, "Spaced", 3),
    ] {
        let path = tmp.path().join(format!("{name}.arch"));
        std::fs::write(&path, source).unwrap();
        let out = arch()
            .arg(path)
            .arg("--out-dir")
            .arg(tmp.path().join(name))
            .output()
            .unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(
            ok && log.contains(&format!("PROVED {name} via Lean: {count} waiting stages"))
                && log.contains("Pipe.exact_history")
                && log.contains("Pipe.eventual_delivery")
                && log.contains("Pipe.ghost_order")
                && log.contains("Pipe.ghost_conservation")
                && log.contains("Pipe.ghost_erasure")
                && log.contains("Pipe.exactly_once")
                && log.contains("Pipe.conservation")
                && log.contains("Pipe.ordered_payloads")
                && !log.contains("sorryAx"),
            "{log}"
        );
    }
    let dir = tmp.path().join("WaitChain");
    // Original failure: dispatching C into Decode while Commit still blocks B.
    reject_mutation(&dir, "capture_valid_r && !capture_stall", "capture_valid_r");
    reject_mutation(
        &dir,
        "if (!decode_stall) decode_valid_r <= 1'b0;",
        "decode_valid_r <= 1'b0;",
    );
    reject_mutation(
        &dir,
        "if (!commit_stall) commit_valid_r <= 1'b0;",
        "if (1'b0) commit_valid_r <= 1'b0;",
    );
    reject_mutation(
        &dir,
        "commit_word <= decode_word;",
        "commit_word <= capture_word;",
    );
    reject_mutation(
        &dir,
        "commit_word <= decode_word;",
        "commit_word <= ~decode_word;",
    );
    reject_mutation(&dir, "if (grant) begin", "if (grant && ack) begin");
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn pipeline_wait_control_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("WaitControl");
    let out = arch()
        .args(["tests/pipeline_wait_control.arch", "--out-dir"])
        .arg(&dir)
        .output()
        .unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        ok && log.contains("Pipe.delivery_or_flush")
            && log.contains("Pipe.eventual_delivery")
            && log.contains("Pipe.ghost_order")
            && log.contains("Pipe.ghost_conservation")
            && log.contains("Pipe.ghost_erasure")
            && log.contains("Pipe.exactly_once")
            && log.contains("Pipe.conservation")
            && log.contains("Pipe.ordered_payloads")
            && !log.contains("sorryAx"),
        "{log}"
    );
    let regression = Command::new("lake")
        .current_dir("proofs/lean_yosys")
        .args(["env", "lean", "GhostRegression.lean"])
        .output()
        .unwrap();
    assert!(regression.status.success(), "{}", report(regression));

    // A ghost that reuses ID zero must fail even with the original RTL.
    let proof = std::fs::read_to_string(dir.join("Pipeline.lean")).unwrap();
    let alias = proof.replacen("kill0 (x (k+1))) id)", "kill0 (x (k+1))) (fun _ => 0))", 1);
    assert_ne!(proof, alias);
    let file = dir.join("Alias.lean");
    std::fs::write(&file, alias).unwrap();
    let out = Command::new("lake")
        .current_dir("proofs/lean_yosys")
        .args(["env", "lean", "-s131072"])
        .arg(file)
        .output()
        .unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        !ok && log.contains("error:") && log.contains("path0"),
        "{log}"
    );
    reject_mutation(
        &dir,
        "pause || buffer_fsm_busy",
        "hold_input || buffer_fsm_busy",
    );
    reject_mutation(&dir, "if (kill_b) begin", "if (kill_a) begin");
    reject_mutation(&dir, "if (kill_c) begin", "if (1'b0) begin");
    reject_unreset_flag(
        &dir,
        "pipeline",
        "Pipeline.lean",
        "clk",
        "out_valid",
        "commit_valid_r",
    );

    // The existing chain has a do-until phase and a resettable counter.
    let global = include_str!("pipeline_wait_chain.arch")
        .replace(
            "  port permit:",
            "  port freeze: in Bool;\n  port abort_decode: in Bool;\n  port permit:",
        )
        .replace(
            "end pipeline WaitChain",
            "  stall when freeze;\n  flush Decode when abort_decode clear;\nend pipeline WaitChain",
        );
    let path = tmp.path().join("chain.arch");
    std::fs::write(&path, global).unwrap();
    let out = arch().arg(path).output().unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        ok && log.contains("Pipe.delivery_or_flush")
            && log.contains("fair stall release")
            && !log.contains("sorryAx"),
        "{log}"
    );
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn pipeline_ram_read_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    for (pipe, source, ram) in [
        (
            "tests/pipeline_multi_wait.arch",
            "tests/buf_mgr_sm/data_mem_sm.arch",
            "DataMemSm",
        ),
        (
            "tests/pipeline_wait_stage.arch",
            "examples/single_port_ram.arch",
            "SimpleMem",
        ),
        (
            "tests/pipeline_log_wait.arch",
            "examples/simple_dual_ram.arch",
            "DualMem",
        ),
        (
            "tests/pipeline_wait_stage.arch",
            "tests/l1d/RamLruState.arch",
            "RamLruState",
        ),
    ] {
        let dir = tmp.path().join(ram);
        let out = arch()
            .args([pipe, source, "--ram", ram, "--out-dir"])
            .arg(&dir)
            .output()
            .unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(
            ok && log.contains(&format!("verified {ram} RAM reads"))
                && [
                    "Memory.ram_step",
                    "Pipe.ram_response_contract",
                    "Pipe.read_only",
                    "Pipe.memory_read",
                    "Pipe.memory_exactly_once",
                    "Top.connected",
                    "Top.read_correct",
                    "Top.exactly_once"
                ]
                .iter()
                .all(|name| log.contains(name))
                && !log.contains("sorryAx"),
            "{log}"
        );
        assert!(dir.join("ram.smt2").is_file());
        assert!(dir.join("top.smt2").is_file());
        assert!(dir.join("linked.v").is_file());
    }
    let dir = tmp.path().join("DataMemSm");
    // Simulate the proof top with a collision and a write during the wait.
    if Command::new("iverilog").arg("-V").output().is_ok() {
        std::fs::write(dir.join("read.sv"), include_str!("pipeline_ram_read.sv")).unwrap();
        let out = Command::new("iverilog")
            .current_dir(&dir)
            .args([
                "-g2012",
                "-s",
                "ReadThrough",
                "-o",
                "read.vvp",
                "linked.v",
                "read.sv",
            ])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", report(out));
        let out = Command::new("vvp")
            .current_dir(&dir)
            .arg("read.vvp")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", report(out));
    }
    for (good, bad) in [
        ("<= mem[rd_port_addr];", "<= mem[~rd_port_addr];"),
        ("<= wr_port_data;", "<= ~wr_port_data;"),
        ("if (rd_port_en)", "if (rd_port_en || wr_port_en)"),
    ] {
        reject_rtl_mutation(&dir, "ram", "Pipeline.lean", good, bad);
    }
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn pipeline_custom_ram_top_and_wiring_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("linked");
    let out = arch()
        .args([
            "tests/pipeline_multi_wait.arch",
            "tests/buf_mgr_sm/data_mem_sm.arch",
            "--ram",
            "DataMemSm",
            "--ram-top",
            "tests/pipeline_ram_top.sv",
            "--out-dir",
        ])
        .arg(&dir)
        .output()
        .unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        ok && log.contains("Top.connected")
            && log.contains("Top.exactly_once")
            && !log.contains("sorryAx"),
        "{log}"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("top.sv")).unwrap(),
        include_str!("pipeline_ram_top.sv")
    );
    // Keep both stand-alone models unchanged. Each altered top must
    // produce a Lean counterexample, not merely a synthesis failure.
    for (good, bad) in [
        (".rd_port_addr(request[3:0])", ".rd_port_addr(addr_in)"),
        (".rd_port_en(read)", ".rd_port_en(occupied)"),
        (
            ".wr_port_data(wr_data)",
            ".wr_port_data(wr_data ^ response)",
        ),
        (".mem_data(response)", ".mem_data(response ^ wr_data)"),
        (".wr_port_en(wr_en && !conflict)", ".wr_port_en(wr_en)"),
        (
            "assign accept = !waiting;",
            "assign accept = !waiting && !wr_en;",
        ),
        (".clk(clk), .rd_port_en", ".clk(clk && !wr_en), .rd_port_en"),
        (".rst(rst)", ".rst(rst || wr_en)"),
        (".mem_valid(waiting && ctrl_mem_valid)", ".mem_valid(1'b0)"),
    ] {
        reject_rtl_mutation(&dir, "top", "Pipeline.lean", good, bad);
    }

    // Reject additional state even if its effect would optimize away.
    let sequential = include_str!("pipeline_ram_top.sv").replace(
        "endmodule",
        "reg extra; always @(posedge clk) extra <= wr_en; endmodule",
    );
    std::fs::write(dir.join("top.sv"), sequential).unwrap();
    let out = Command::new("yosys")
        .current_dir(&dir)
        .args(["-qs", "top.ys"])
        .output()
        .unwrap();
    assert!(!out.status.success() && report(out).contains("RamTop/t:$*ff*"));
}

#[test]
#[ignore = "requires Yosys, yosys-smtbmc, z3 and the Lean toolchain pinned in proofs/lean_yosys"]
fn altered_ram_top_prints_the_failing_run() {
    let tmp = tempfile::tempdir().unwrap();
    let top = tmp.path().join("top.sv");
    let good = include_str!("pipeline_ram_top.sv");
    let bad = good.replace(".rd_port_en(read)", ".rd_port_en(occupied)");
    assert_ne!(good, bad);
    std::fs::write(&top, bad).unwrap();
    let out = arch()
        .args([
            "tests/pipeline_multi_wait.arch",
            "tests/buf_mgr_sm/data_mem_sm.arch",
            "--ram",
            "DataMemSm",
            "--ram-top",
        ])
        .arg(&top)
        .output()
        .unwrap();
    let failed = !out.status.success();
    let log = report(out);
    assert!(failed, "{log}");
    let verdict = log
        .lines()
        .find(|l| l.starts_with("TRACE Top.pins:"))
        .unwrap_or_else(|| panic!("no trace verdict:\n{log}"));
    assert!(verdict.contains("the obligation fails 3 cycles after reset"));
    // One run, printed once, with the RAM words named and sharing a row.
    let header = "The run up to that cycle, one column per cycle, inputs first:";
    assert_eq!(log.matches(header).count(), 1, "{log}");
    let rows: Vec<Vec<&str>> = log
        .lines()
        .skip_while(|l| !l.contains(header))
        .skip(1)
        .take_while(|l| l.starts_with("    "))
        .map(|l| l.split_whitespace().collect())
        .collect();
    let row = |name: &str| rows.iter().find(|r| r[0] == name);
    assert_eq!(row("cycle").unwrap()[1..], ["0", "1", "2", "3"], "{log}");
    assert_eq!(row("rst").unwrap()[1..], ["1", "0", "0", "0"], "{log}");
    assert_eq!(row("ram.mem[0..15]").map(|r| r.len()), Some(5), "{log}");
    assert!(!rows.iter().any(|r| r[0].starts_with("ram.mem<")), "{log}");
}

// The printed run of a failed proof, as rows of whitespace-separated cells.
fn printed_runs(log: &str) -> Vec<Vec<Vec<&str>>> {
    let header = "The run up to that cycle, one column per cycle, inputs first:";
    let lines: Vec<&str> = log.lines().collect();
    (0..lines.len())
        .filter(|&i| lines[i].contains(header))
        .map(|i| {
            lines[i + 1..]
                .iter()
                .take_while(|l| l.starts_with("    "))
                .map(|l| l.split_whitespace().collect())
                .collect()
        })
        .collect()
}

#[test]
fn reuse_sv_needs_an_output_directory() {
    let out = arch()
        .args(["tests/pipeline_multi_wait.arch", "--reuse-sv"])
        .output()
        .unwrap();
    assert!(!out.status.success() && report(out).contains("--out-dir"));
}

// No ARCH source makes these proofs fail, so alter the SystemVerilog the
// compiler wrote and check it again with the hidden --reuse-sv option.
#[test]
#[ignore = "requires Yosys, yosys-smtbmc, z3 and the Lean toolchain pinned in proofs/lean_yosys"]
fn altered_generated_sv_reports_power_up_replay_and_shared_run() {
    let tmp = tempfile::tempdir().unwrap();
    let good = tmp.path().join("good");
    let prove = |dir: &std::path::Path, reuse: bool| {
        let mut cmd = arch();
        cmd.args(BUFFERED).args(["--ram", "DataMemSm"]);
        if reuse {
            cmd.arg("--reuse-sv");
        }
        let out = cmd.arg("--out-dir").arg(dir).output().unwrap();
        (out.status.success(), report(out))
    };
    let (ok, log) = prove(&good, false);
    assert!(ok && log.contains("PROVED MultiWait"), "{log}");
    // Unaltered files pass, but the result is not reported as a proof.
    let (ok, log) = prove(&good, true);
    assert!(ok && log.contains("CHECKED MultiWait"), "{log}");
    assert!(!log.contains("PROVED"), "{log}");
    let altered = |name: &str, file: &str, from: &str, to: &str| {
        let dir = tmp.path().join(name);
        std::fs::create_dir(&dir).unwrap();
        for entry in std::fs::read_dir(&good).unwrap() {
            let entry = entry.unwrap();
            if entry.path().extension().is_some_and(|e| e == "sv") {
                std::fs::copy(entry.path(), dir.join(entry.file_name())).unwrap();
            }
        }
        let path = dir.join(file);
        let sv = std::fs::read_to_string(&path).unwrap();
        assert_eq!(sv.matches(from).count(), 1, "{from} in {file}");
        std::fs::write(&path, sv.replace(from, to)).unwrap();
        let (ok, log) = prove(&dir, true);
        assert!(!ok, "{log}");
        assert!(log.contains("NOTE: checking the SystemVerilog found in"));
        assert!(!log.contains("PROVED") && !log.contains("CHECKED"), "{log}");
        log
    };
    let verdict = |log: &str, theorem: &str| {
        let start = format!("TRACE {theorem}:");
        log.lines()
            .find(|l| l.starts_with(&start))
            .unwrap_or_else(|| panic!("no verdict for {theorem}:\n{log}"))
            .to_owned()
    };

    // The RAM alone has no reset: the reported states are replayed from power-up.
    let log = altered(
        "ram",
        "ram.sv",
        "rd_port_data_r <= mem[rd_port_addr];",
        "rd_port_data_r <= mem[~rd_port_addr];",
    );
    assert!(
        verdict(&log, "Memory.ram_step").contains("fails one step after a power-up state"),
        "{log}"
    );
    let runs = printed_runs(&log);
    assert_eq!(runs.len(), 1, "{log}");
    let row = |name: &str| runs[0].iter().find(|r| r[0] == name);
    assert_eq!(row("cycle").unwrap()[1..], ["0", "1"], "{log}");
    assert!(row("rst").is_none(), "{log}");
    assert_eq!(row("rd_port_data_r").map(|r| r.len()), Some(3), "{log}");
    assert!(runs[0].iter().any(|r| r[0].starts_with("mem[")), "{log}");
    assert!(!runs[0].iter().any(|r| r[0].starts_with("mem<")), "{log}");
    assert!(log.contains("\n  Other variables: a = "), "{log}");

    // Two theorems fail on one run: it is printed under the first only.
    let log = altered(
        "pipeline",
        "pipeline.sv",
        "dataaccess_data <= mem_data;",
        "dataaccess_data <= fetch_addr;",
    );
    for theorem in ["Pipe.phase_step", "Pipe.transition"] {
        assert!(
            verdict(&log, theorem).contains("the obligation fails 5 cycles after reset"),
            "{log}"
        );
    }
    let runs = printed_runs(&log);
    assert_eq!(runs.len(), 1, "{log}");
    assert_eq!(runs[0][0][1..], ["0", "1", "2", "3", "4", "5"], "{log}");
    assert!(
        log.contains("The run up to that cycle is the one printed above for Pipe.phase_step."),
        "{log}"
    );
}

const BUFFERED: [&str; 2] = [
    "tests/pipeline_multi_wait.arch",
    "tests/buf_mgr_sm/data_mem_sm.arch",
];

#[test]
fn ram_module_selection_is_unambiguous() {
    let tmp = tempfile::tempdir().unwrap();
    let alt = tmp.path().join("alt.arch");
    std::fs::write(
        &alt,
        include_str!("pipeline_buffered_read.arch").replace("BufferedRead", "OtherRead"),
    )
    .unwrap();
    let base = || {
        let mut cmd = arch();
        cmd.args(BUFFERED).arg("tests/pipeline_buffered_read.arch");
        cmd
    };
    for (out, reason) in [
        (
            base()
                .arg(&alt)
                .args(["--ram", "DataMemSm"])
                .output()
                .unwrap(),
            "multiple ARCH RAM tops",
        ),
        (
            base()
                .args(["--top", "BufferedRead", "--ram", "OtherMemory"])
                .output()
                .unwrap(),
            "OtherMemory instance",
        ),
        (
            base()
                .args(["tests/l1d/RamLruState.arch", "--ram", "RamLruState"])
                .output()
                .unwrap(),
            "no ARCH pipeline parent",
        ),
        (
            base()
                .args([
                    "--top",
                    "BufferedRead",
                    "--ram",
                    "DataMemSm",
                    "--ram-top",
                    "tests/pipeline_ram_top.sv",
                ])
                .output()
                .unwrap(),
            "cannot combine",
        ),
    ] {
        let ok = out.status.success();
        let log = report(out);
        assert!(!ok && log.contains(reason), "{log}");
    }
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn pipeline_arch_ram_modules_and_source_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    for (top, args) in [
        (
            "BufferedRead",
            vec![
                BUFFERED[0],
                BUFFERED[1],
                "tests/pipeline_buffered_read.arch",
                "--ram",
                "DataMemSm",
                "--top",
                "BufferedRead",
            ],
        ),
        (
            "ByteRead",
            vec![
                "tests/pipeline_wait_stage.arch",
                "examples/single_port_ram.arch",
                "tests/pipeline_byte_read.arch",
                "--ram",
                "SimpleMem",
            ],
        ),
    ] {
        let dir = tmp.path().join(top);
        let out = arch()
            .args(args)
            .arg("--out-dir")
            .arg(&dir)
            .output()
            .unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(
            ok && log.contains(&format!("verified ARCH module {top}"))
                && ["Top.connected", "Top.read_correct", "Top.exactly_once"]
                    .iter()
                    .all(|n| log.contains(n))
                && !log.contains("sorryAx"),
            "{log}"
        );
        let script = std::fs::read_to_string(dir.join("top.ys")).unwrap();
        assert!(script.contains(&format!("prep -flatten -top {top}")));
        assert!(!script.contains("expose"));
        let rtl = std::fs::read_to_string(dir.join("top.sv")).unwrap();
        assert!(rtl.contains(&format!("module {top} (")));
        assert!(!rtl.contains("module RamTop"));
    }
    // Alter only the parent ARCH source. Each design must still elaborate
    // and reach a counterexample in the flattened model.
    let file = tmp.path().join("bad.arch");
    for (old, new) in [
        ("rd_port.addr <- index_word;", "rd_port.addr <- addr_in;"),
        ("mem_data <- reply;", "mem_data <- reply ^ wr_data;"),
        ("wr_port.en <- wr_en and can_write;", "wr_port.en <- wr_en;"),
        (
            "mem_valid <- waiting and ctrl_mem_valid;",
            "mem_valid <- false;",
        ),
    ] {
        let source = include_str!("pipeline_buffered_read.arch");
        assert!(source.contains(old));
        std::fs::write(&file, source.replace(old, new)).unwrap();
        let out = arch()
            .args(BUFFERED)
            .arg(&file)
            .args(["--ram", "DataMemSm"])
            .output()
            .unwrap();
        let ok = out.status.success();
        let log = report(out);
        assert!(
            !ok && log.contains("The prover found a counterexample"),
            "{new} {log}"
        );
    }
}

fn buffer_manager(source: impl AsRef<std::path::Path>) -> Command {
    let mut cmd = arch();
    cmd.arg(source.as_ref()).args([
        "tests/buf_mgr_sm/data_mem_sm.arch",
        "tests/buf_mgr_sm/free_list_mem_sm.arch",
        "tests/buf_mgr_sm/next_ptr_mem_sm.arch",
        "tests/buf_mgr_sm/domain.arch",
        "--top",
        "BufMgrSm",
        "--ram",
    ]);
    cmd
}

#[test]
fn buf_mgr_sm_rejects_opposite_clock_edge() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("falling.arch");
    let rtl = include_str!("buf_mgr_sm/buf_mgr_sm.arch");
    std::fs::write(
        &file,
        rtl.replace("seq on clk rising", "seq on clk falling"),
    )
    .unwrap();
    let out = buffer_manager(file).arg("DataMemSm").output().unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(!ok && log.contains("requires rising clk"), "{log}");
}

#[test]
fn buf_mgr_sm_requires_payload_ram() {
    let out = buffer_manager("tests/buf_mgr_sm/buf_mgr_sm.arch")
        .arg("NextPtrMemSm")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(report(out).contains("BufMgrSm requires --ram DataMemSm"));
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn buf_mgr_sm_shared_queues_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("pool");
    let out = buffer_manager("tests/buf_mgr_sm/buf_mgr_sm.arch")
        .args(["DataMemSm", "--out-dir"])
        .arg(&dir)
        .output()
        .unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        ok && log.contains("PROVED BufMgrSm") && !log.contains("sorryAx"),
        "{log}"
    );
    for theorem in [
        "quiet",
        "capacity",
        "layout",
        "response",
        "conservation",
        "occupancy",
        "origin",
        "fifo_order",
        "payload",
        "exactly_once",
    ] {
        assert!(
            log.contains(&format!("'Pool.{theorem}' depends on axioms")),
            "{log}"
        );
    }
    // Original timing bug and independent corruptions of the three SRAM paths.
    for (from, to) in [
        (
            "assign dequeue_data = dq2_data;",
            "assign dequeue_data = data_rd_data;",
        ),
        (".wr_port_data(eq1_data)", ".wr_port_data(eq1_data ^ 32'd1)"),
        (".wr_port_addr(eq1_old_tail)", ".wr_port_addr(head)"),
        (
            "setup_done ? head : setup_ctr",
            "setup_done ? free_rd_ptr : setup_ctr",
        ),
        (
            "dq2_valid <= dq1_valid;",
            "dq2_valid <= dq1_valid && !enqueue_valid;",
        ),
    ] {
        reject_rtl_mutation(&dir, "buf", "BufMgrSm.lean", from, to);
    }
    reject_unreset_flag(
        &dir,
        "buf",
        "BufMgrSm.lean",
        "clk",
        "dequeue_resp_valid",
        "dq2_valid",
    );
}

fn banked_buffer_manager_with(links: &str, data: &str) -> Command {
    let mut cmd = arch();
    cmd.args([
        "tests/buf_mgr/buf_mgr.arch",
        data,
        "tests/buf_mgr/free_list_bank.arch",
        links,
        "tests/buf_mgr/setup_counter.arch",
        "tests/buf_mgr/domain.arch",
        "--top",
        "BufMgr",
        "--ram",
    ]);
    cmd
}

fn banked_buffer_manager() -> Command {
    banked_buffer_manager_with(
        "tests/buf_mgr/next_ptr_mem.arch",
        "tests/buf_mgr/data_mem.arch",
    )
}

#[test]
fn buf_mgr_banked_requires_one_cycle_successor() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("slower.arch");
    let rtl = include_str!("buf_mgr/next_ptr_mem.arch");
    std::fs::write(&file, rtl.replace("latency 1;", "latency 2;")).unwrap();
    let out = banked_buffer_manager_with(file.to_str().unwrap(), "tests/buf_mgr/data_mem.arch")
        .arg("DataMem")
        .output()
        .unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        !ok && log.contains("latency-1 simple_dual NextPtrMem"),
        "{log}"
    );
}

#[test]
fn buf_mgr_banked_requires_two_cycle_payload() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("faster.arch");
    let rtl = include_str!("buf_mgr/data_mem.arch");
    std::fs::write(&file, rtl.replace("latency 2;", "latency 1;")).unwrap();
    let out = banked_buffer_manager_with("tests/buf_mgr/next_ptr_mem.arch", file.to_str().unwrap())
        .arg("DataMem")
        .output()
        .unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        !ok && log.contains("latency-2 simple_dual DataMem"),
        "{log}"
    );
}

#[test]
fn buf_mgr_banked_requires_payload_ram() {
    let out = banked_buffer_manager()
        .arg("FreeListBank")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(report(out).contains("BufMgr requires --ram DataMem"));
}

#[test]
#[ignore = "requires Yosys and the Lean toolchain pinned in proofs/lean_yosys"]
fn buf_mgr_banked_proof_and_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("banked");
    let out = banked_buffer_manager()
        .args(["DataMem", "--out-dir"])
        .arg(&dir)
        .output()
        .unwrap();
    let ok = out.status.success();
    let log = report(out);
    assert!(
        ok && log.contains("PROVED BufMgr") && !log.contains("sorryAx"),
        "{log}"
    );
    for theorem in [
        "allocator_ready",
        "enqueue_ready",
        "collision_free",
        "full_exchange",
        "sustained",
        "quiet",
        "capacity",
        "layout",
        "response",
        "conservation",
        "occupancy",
        "origin",
        "fifo_order",
        "payload",
        "exactly_once",
    ] {
        assert!(
            log.contains(&format!("'Pool.{theorem}' depends on axioms")),
            "{log}"
        );
    }
    let smt = std::fs::read_to_string(dir.join("buf.smt2")).unwrap();
    assert_eq!(
        smt.lines()
            .filter(|l| l.starts_with("(declare-fun") && l.contains("(Array "))
            .count(),
        7
    );
    for (from, to) in [
        ("bank_d2 <= bank_d1;", "bank_d2 <= !bank_d1;"),
        (
            ".wr_port_data(store_data)",
            ".wr_port_data(store_data ^ 128'h80000000000000000000000000000000)",
        ),
        (".wr_port_data(allocated)", ".wr_port_data(allocated ^ 14'd1)"),
        ("fl_buf_count != 0 || pop", "fl_buf_count != 0"),
        ("reuse ? head : fl_buf0", "reuse ? (head ^ 14'd1) : fl_buf0"),
        ("assign release_slot = pop && !reuse;", "assign release_slot = pop;"),
        // Returning the forwarded value can hide an illegal physical read.
        (".rd_port_en(pop && !bypass)", ".rd_port_en(pop)"),
        ("bypass_data_d1 <= store_data;", "bypass_data_d1 <= enqueue_data;"),
        ("bypass_d2 <= bypass_d1;", "bypass_d2 <= bypass;"),
        ("store_valid <= push;", "store_valid <= push && !reuse;"),
        ("assign can_pop = setup_done && dq_count != 0;",
         "assign can_pop = setup_done && dq_count != 0 && !(dq1_follow && dq1_qn == dequeue_queue_number);"),
        ("? next_ptr_rd_data : saved_head", "? saved_head : saved_head"),
        ("pending < 4 &&", "pending < 3 &&"),
        ("eq_count + 15'd1", "eq_count + 15'd2"),
    ] {
        reject_rtl_mutation(&dir, "buf", "BufMgr.lean", from, to);
    }
}

fn power_up(args: &[&str]) -> (bool, String) {
    let out = arch().arg("--power-up").args(args).output().unwrap();
    (out.status.success(), report(out))
}

#[test]
fn power_up_rejects_unsupported_modules_before_starting_tools() {
    for (args, reason) in [
        (
            vec!["tests/verilog_eval/Prob080_timer.arch"],
            "needs a reset input",
        ),
        (
            vec!["tests/prove_power_up/SmallCache.arch", "--top", "Missing"],
            "no module Missing",
        ),
        (
            vec![
                "tests/prove_power_up/SmallCache.arch",
                "--reset-cycles",
                "0",
            ],
            "--reset-cycles must be at least 1",
        ),
        (
            vec!["tests/prove_power_up/SmallCache.arch", "--valid", "entry"],
            "expected --valid PORT=SIGNAL",
        ),
    ] {
        let (ok, text) = power_up(&args);
        assert!(!ok && text.contains(reason), "{args:?}\n{text}");
    }
    let out = arch()
        .args([
            "tests/prove_power_up/SmallCache.arch",
            "--valid",
            "entry=hit",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success(), "--valid needs --power-up");
}

#[test]
#[ignore = "requires Yosys and z3"]
fn power_up_rejects_falling_edge_registers() {
    // Every register of the model steps on one rising edge. The SD controller
    // has one clock input but samples the data lines on its falling edge.
    let mut files: Vec<String> = std::fs::read_dir("tests/sdc")
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "arch"))
        .map(|p| p.to_str().unwrap().to_owned())
        .collect();
    files.sort();
    let mut args: Vec<&str> = files.iter().map(String::as_str).collect();
    args.extend(["--top", "sdc_controller"]);
    let (ok, text) = power_up(&args);
    assert!(
        !ok && text.contains("models one rising-edge clock")
            && !text.contains("no compared output differs"),
        "{text}"
    );
}

#[test]
#[ignore = "requires Yosys and z3"]
fn power_up_search_reads_ghost_state_in_assumptions() {
    // The unreset holding register reaches the output only on a read, and the
    // rule "no read before the first write" needs the ghost register.
    let file = "tests/prove_power_up/GhostRule.arch";
    let (ok, text) = power_up(&[file]);
    assert!(
        ok && text.contains("assuming read_after_write")
            && text.contains("no compared output differs"),
        "{text}"
    );

    let source = std::fs::read_to_string(file).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let variant = |from: &str, to: &str| {
        assert!(source.contains(from), "fixture changed: {from}");
        let path = dir.path().join("GhostRule.arch");
        std::fs::write(&path, source.replace(from, to)).unwrap();
        power_up(&[path.to_str().unwrap()])
    };
    let rule = "(not rd) or written;";

    // Without the rule, and with a ghost register that starts set, the read
    // exposes the power-up value.
    for (from, to) in [
        ("  assume read_after_write: (not rd) or written;\n", ""),
        ("reset rst => false;", "reset rst => true;"),
    ] {
        let (ok, text) = variant(from, to);
        assert!(!ok && text.contains("dout differs in cycle"), "{text}");
    }

    // The same rule as a same-cycle implication.
    let (ok, text) = variant(rule, "rd |-> written;");
    assert!(
        ok && text.contains("assuming read_after_write")
            && text.contains("no compared output differs"),
        "{text}"
    );

    // An implication that says less than the rule must not hide the read.
    let (ok, text) = variant(rule, "wr |-> written;");
    assert!(!ok && text.contains("dout differs in cycle"), "{text}");

    // A rule over more than the current cycle is refused, not dropped.
    for held in [
        "rd |=> written;",
        "past(rd, 1) |-> written;",
        "rose(rd) |-> written;",
        "fell(rd) |-> written;",
    ] {
        let (ok, text) = variant(rule, held);
        assert!(
            !ok && text.contains("--power-up cannot use this assumption")
                && !text.contains("no compared output differs"),
            "{held}: {text}"
        );
    }
}

#[test]
#[ignore = "requires Yosys and z3"]
fn power_up_search_assumes_only_what_the_top_module_assumes() {
    // `Leaf` assumes its input low. Inside `Top` that input is an unreset
    // register, so keeping the assumption would assume the register away.
    let source = "module Leaf
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port d: in Bool;
  port q: out Bool;
  assume quiet: not d;
  let q = d;
end module Leaf
module Top
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port en: in Bool;
  port i: in Bool;
  port o: out Bool;
  reg u: Bool INIT reset none;
  seq on clk rising
    if en
      u <= i;
    end if
  end seq
  inst leaf: Leaf
    clk <- clk;
    rst <- rst;
    d <- u;
    q -> o;
  end inst leaf
end module Top
";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("top.arch");
    // An `init` value is not a reset: both copies still start anywhere.
    for init in ["", "init false"] {
        std::fs::write(&path, source.replace("INIT", init)).unwrap();
        let (ok, text) = power_up(&[path.to_str().unwrap(), "--top", "Top"]);
        assert!(
            !ok && text.contains("o differs in cycle")
                && text.contains("not assuming Leaf.quiet")
                && !text.contains("assuming quiet"),
            "{init}: {text}"
        );
    }
}

#[test]
#[ignore = "requires Yosys and z3"]
fn power_up_search_on_plain_modules() {
    let cache = "tests/prove_power_up/SmallCache.arch";
    let depth = ["--trace-depth", "8"];

    // Unreset tags and data are safe behind the reset valid bits.
    let (ok, text) = power_up(&[&[cache, "--valid", "entry=hit"], &depth[..]].concat());
    assert!(
        ok && text.contains("of which entry while hit is high")
            && text.contains("no compared output differs within 8 cycles")
            && text.contains("It is not a proof"),
        "{text}"
    );

    // The raw entry is power-up state until it is filled.
    let (ok, text) = power_up(&[&[cache], &depth[..]].concat());
    assert!(
        !ok && text.contains("SmallCache: entry differs in cycle"),
        "{text}"
    );

    // Returning the entry on a miss exposes it while the output is ready.
    let dir = tempfile::tempdir().unwrap();
    let source = std::fs::read_to_string(cache).unwrap();
    let original = "data = hit_w ? words[idx] : mem_data;";
    assert!(source.contains(original));
    let mutant = dir.path().join("SmallCache.arch");
    std::fs::write(&mutant, source.replace(original, "data = words[idx];")).unwrap();
    let kept = dir.path().join("kept");
    let args = [
        mutant.to_str().unwrap(),
        "--valid",
        "entry=hit",
        "--valid",
        "data=ready",
        "--out-dir",
        kept.to_str().unwrap(),
    ];
    let (ok, text) = power_up(&[&args[..], &depth[..]].concat());
    assert!(
        !ok && text.contains("data while ready is high differs in cycle")
            && !text.contains("entry while hit is high differs")
            && text.contains("1 output(s) of SmallCache depend on power-up state"),
        "{text}"
    );
    assert!(kept.join("smallcache_powerup0.vcd").is_file(), "{text}");
    // The correct design passes under the same two qualifiers.
    let (ok, text) = power_up(
        &[
            &[cache, "--valid", "entry=hit", "--valid", "data=ready"],
            &depth[..],
        ]
        .concat(),
    );
    assert!(ok, "{text}");

    // An input assumption in the source rules out the illegal pop.
    let queue = "tests/prove_power_up/TwoSlotQueue.arch";
    let (ok, text) = power_up(&[queue, "--valid", "dout=has"]);
    assert!(
        ok && text.contains("assuming pop_legal") && text.contains("no compared output differs"),
        "{text}"
    );
    let source = std::fs::read_to_string(queue).unwrap();
    let assumed = "  assume pop_legal: (not pop) or has_w;\n";
    assert!(source.contains(assumed));
    let free = dir.path().join("TwoSlotQueue.arch");
    std::fs::write(&free, source.replace(assumed, "")).unwrap();
    let (ok, text) = power_up(&[free.to_str().unwrap(), "--valid", "dout=has"]);
    assert!(
        !ok && !text.contains("assuming") && text.contains("dout while has is high differs"),
        "{text}"
    );
    // Without the qualifier the unwritten slot shows at once.
    let (ok, text) = power_up(&[queue]);
    assert!(
        !ok && text.contains("TwoSlotQueue: dout differs in cycle"),
        "{text}"
    );
    // A low-active qualifier names the same condition.
    let (ok, text) = power_up(&[queue, "--valid", "dout=!has"]);
    assert!(
        !ok && text.contains("dout while has is low differs"),
        "{text}"
    );

    // An assumption that no run satisfies must not read as a clean search.
    let never = dir.path().join("never");
    std::fs::create_dir(&never).unwrap();
    let never = never.join("TwoSlotQueue.arch");
    std::fs::write(
        &never,
        source.replace(assumed, "  assume pop_legal: pop and (not pop);\n"),
    )
    .unwrap();
    let (ok, text) = power_up(&[never.to_str().unwrap(), "--valid", "dout=has"]);
    assert!(
        !ok && text.contains("no run of TwoSlotQueue satisfies its assumptions")
            && !text.contains("no compared output differs"),
        "{text}"
    );

    // A registered output is qualified by its own guard.
    let guarded = "tests/prove_power_up/GuardedOutput.arch";
    let (ok, text) = power_up(&[guarded]);
    assert!(
        ok && text.contains("of which data while valid is high"),
        "{text}"
    );
    // Neither must a qualifier that never holds. Reset stays low once released.
    let (ok, text) = power_up(&[guarded, "--valid", "data=rst"]);
    assert!(
        !ok && text.contains("rst is never high within the searched depth")
            && !text.contains("no compared output differs"),
        "{text}"
    );
    let (ok, text) = power_up(&[guarded, "--valid", "data=load"]);
    assert!(
        !ok && text.contains("data while load is high differs"),
        "{text}"
    );
}
