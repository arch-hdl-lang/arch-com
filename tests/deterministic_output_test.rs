// `arch build` must emit byte-identical SystemVerilog every time it runs on
// the same input. Rust seeds each `HashMap` / `HashSet` differently, so a
// lowering pass that iterates one straight into emitted statements reorders
// its output from run to run.
//
// Each design here has at least four entries in the collection under test.
// With an unordered collection, ten builds then agree by luck with
// probability (1/24)^9 at most if the orders are uniform.

use std::path::Path;
use std::process::Command;

const RUNS: usize = 10;

/// Build `arch` `RUNS` times, each in a new process, and require one output.
fn assert_builds_are_identical(arch: &Path, out_dir: &Path) {
    let mut first: Option<String> = None;
    for run in 0..RUNS {
        let sv = out_dir.join("out.sv");
        let out = Command::new(env!("CARGO_BIN_EXE_arch"))
            .arg("build")
            .arg(arch)
            .arg("-o")
            .arg(&sv)
            .output()
            .expect("run arch build");
        assert!(
            out.status.success(),
            "arch build failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = std::fs::read_to_string(&sv).expect("read SV");
        let Some(first) = &first else {
            first = Some(text);
            continue;
        };
        if let Some((n, (a, b))) = first
            .lines()
            .zip(text.lines())
            .enumerate()
            .find(|(_, (a, b))| a != b)
        {
            panic!(
                "build {run} of {} differs from build 0 at line {}:\n  build 0: {a}\n  build {run}: {b}",
                arch.display(),
                n + 1
            );
        }
        assert!(*first == text, "build {run} differs from build 0 in length");
    }
}

fn assert_source_builds_identically(source: &str) {
    let dir = tempfile::tempdir().expect("tempdir");
    let arch = dir.path().join("Design.arch");
    std::fs::write(&arch, source).expect("write source");
    assert_builds_are_identical(&arch, dir.path());
}

/// Several `lock` resources: default assignments of the request and
/// release-pending wires.
#[test]
fn lock_resources_emit_in_a_stable_order() {
    let mut ports = String::new();
    let mut resources = String::new();
    let mut body = String::new();
    for r in ["ra", "rb", "rc", "rd"] {
        ports += &format!("  port {r}_o: out Bool shared(or);\n");
        resources += &format!("  resource {r}: mutex<round_robin>;\n");
        body +=
            &format!("    lock {r}\n      {r}_o = true;\n      wait until go;\n    end lock {r}\n");
    }
    assert_source_builds_identically(&format!(
        "module Locks
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port go: in Bool;
{ports}{resources}
  thread T0 on clk rising, rst high
{body}  end thread T0
  thread T1 on clk rising, rst high
{body}  end thread T1
end module Locks
"
    ));
}

/// Several registered `shared` outputs: shadow wires, reductions and the
/// final register updates.
#[test]
fn shared_registered_outputs_emit_in_a_stable_order() {
    let mut ports = String::new();
    let mut body = String::new();
    for s in ["sa", "sb", "sc", "sd"] {
        ports += &format!("  port {s}: out Bool shared(and);\n");
        body += &format!("    {s} <= go;\n");
    }
    assert_source_builds_identically(&format!(
        "module SharedRegs
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port go: in Bool;
{ports}
  thread T0 on clk rising, rst high
{body}    wait 1 cycle;
  end thread T0
  thread T1 on clk rising, rst high
{body}    wait 1 cycle;
  end thread T1
end module SharedRegs
"
    ));
}

/// Several indexed TLM target methods: each group lowers to its own lanes
/// and mux.
#[test]
fn indexed_tlm_target_groups_emit_in_a_stable_order() {
    let mut methods = String::new();
    let mut threads = String::new();
    for m in ["ma", "mb", "mc", "md"] {
        methods += &format!("  tlm_method {m}(addr: UInt<32>) -> UInt<64>: out_of_order tags 1;\n");
        threads += &format!(
            "  generate_for t in 0..1
    thread s.{m}[t](addr) on clk rising, rst high
      return 64'h42;
    end thread s.{m}
  end generate_for
"
        );
    }
    assert_source_builds_identically(&format!(
        "bus Mem
{methods}end bus Mem

use Mem;

module MemTarget
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port s: target Mem;
{threads}end module MemTarget
"
    ));
}

/// The design the problem was first seen on. Built from a copy, so that the
/// `.archi` files go to the temporary directory.
#[test]
fn nic400_master_port_builds_identically() {
    let dir = tempfile::tempdir().expect("tempdir");
    for entry in std::fs::read_dir("examples/nic400").expect("read examples/nic400") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_some_and(|e| e == "arch") {
            let name = path.file_name().expect("file name");
            std::fs::copy(&path, dir.path().join(name)).expect("copy fixture");
        }
    }
    assert_builds_are_identical(&dir.path().join("Nic400MasterPort.arch"), dir.path());
}
