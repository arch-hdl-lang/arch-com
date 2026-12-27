//! `arch sim` checks same-cycle `assert` / `assume` rules at every rising
//! clock edge while reset is inactive, and counts `cover` hits.
//!
//! Each design below runs once clean and once per violation; the testbench
//! picks the violation from the `BAD` environment variable and prints one
//! `q=` line per clock edge, so a test can also pin the failing edge.

use std::path::Path;
use std::process::Command;

fn sim(dir: &Path, bad: &str, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_arch"))
        .current_dir(dir)
        .env("BAD", bad)
        .arg("sim")
        .args(args)
        .output()
        .expect("run arch sim");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

fn edges(text: &str) -> usize {
    text.lines().filter(|l| l.starts_with("q=")).count()
}

const RULES: &str = r#"
module Child
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port v: in UInt<4>;
  assert child_small: v < 8;
end module Child

module Rules
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port en: in Bool;
  port d: in UInt<4>;
  port q: out UInt<4>;
  reg cnt: UInt<4> reset rst => 0;
  seq on clk rising
    if en
      cnt <= d;
    end if
  end seq
  comb
    q = cnt;
  end comb
  inst c: Child
    clk <- clk;
    rst <- rst;
    v <- cnt;
  end inst c
  assert cnt_small: cnt < 10;
  assume d_small: en |-> (d < 14);
  cover saw_five: cnt == 5;
  cover never: cnt == 15;
  assert next_ok: en |=> (cnt < 13);
end module Rules
"#;

const RULES_TB: &str = r#"
#include "VRules.h"
#include <cstdio>
#include <cstdlib>
int main() {
  const char* e = getenv("BAD");
  int bad = e ? atoi(e) : 0;
  VRules d;
  d.rst = 1; d.en = 0; d.d = 15; d.clk = 0; d.eval();
  auto tick = [&]() { d.clk = 1; d.eval(); printf("q=%d\n", (int)d.q); d.clk = 0; d.eval(); };
  d.en = 1; tick();                       // every rule is broken here, in reset
  d.rst = 0; d.d = 5; tick();             // cnt = 5
  d.en = 0; tick();
  if (bad == 1) { d.en = 1; d.d = 14; tick(); }          // assume: this edge
  if (bad == 2) { d.en = 1; d.d = 10; tick(); tick(); }  // assert: the edge after
  if (bad == 3) { d.en = 1; d.d = 8; tick(); tick(); }   // child's rule only
  if (bad == 4) { d.en = 1; d.d = 14; d.clk = 1; d.eval(); printf("q=%d\n", (int)d.q); }
  d.en = 1; d.d = 3; tick(); tick();
  printf("PASS\n");
  return 0;
}
"#;

fn rules_run(bad: &str, flags: &[&str]) -> (bool, String) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Rules.arch"), RULES).unwrap();
    std::fs::write(dir.path().join("tb.cpp"), RULES_TB).unwrap();
    let mut args = flags.to_vec();
    args.extend(["Rules.arch", "--tb", "tb.cpp"]);
    sim(dir.path(), bad, &args)
}

#[test]
fn a_clean_run_passes_and_reports_covers() {
    let (ok, text) = rules_run("0", &[]);
    assert!(ok, "{text}");
    assert!(text.contains("PASS"), "{text}");
    assert!(!text.contains("FAILED"), "{text}");
    assert!(
        text.contains("ARCH-COVER: Rules.saw_five: hit 2 times"),
        "{text}"
    );
    assert!(
        text.contains("ARCH-COVER: Rules.never: never hit"),
        "{text}"
    );
    // The `|=>` rule is named as not checked, and nothing else is.
    assert!(text.contains("not checked in `Rules`: next_ok\n"), "{text}");
    assert!(!text.contains("not checked in `Child`"), "{text}");
}

#[test]
fn a_failed_assert_aborts_at_the_edge_that_sees_it() {
    // cnt becomes 10 on the fourth edge; the rule reads it on the fifth,
    // which never completes — the edge Verilator's `--assert` stops at too.
    let (ok, text) = rules_run("2", &[]);
    assert!(!ok, "{text}");
    assert!(
        text.contains("ARCH-ERROR: ASSERTION FAILED: Rules.cnt_small"),
        "{text}"
    );
    assert_eq!(edges(&text), 4, "{text}");
    assert!(!text.contains("PASS"), "{text}");
    assert!(!text.contains("ARCH-COVER"), "{text}");
}

#[test]
fn a_failed_assume_aborts_like_an_assert() {
    let (ok, text) = rules_run("1", &[]);
    assert!(!ok, "{text}");
    assert!(
        text.contains("ARCH-ERROR: ASSUMPTION FAILED: Rules.d_small"),
        "{text}"
    );
    assert_eq!(edges(&text), 3, "{text}");
}

#[test]
fn an_input_changed_with_the_clock_is_what_the_rule_reads() {
    let (ok, text) = rules_run("4", &[]);
    assert!(!ok, "{text}");
    assert!(
        text.contains("ARCH-ERROR: ASSUMPTION FAILED: Rules.d_small"),
        "{text}"
    );
    assert_eq!(edges(&text), 3, "{text}");
}

#[test]
fn a_rule_in_a_child_instance_is_checked() {
    let (ok, text) = rules_run("3", &[]);
    assert!(!ok, "{text}");
    assert!(
        text.contains("ARCH-ERROR: ASSERTION FAILED: Child.child_small"),
        "{text}"
    );
    assert!(!text.contains("Rules.cnt_small"), "{text}");
}

#[test]
fn no_asserts_turns_every_check_off() {
    for bad in ["1", "2", "3"] {
        let (ok, text) = rules_run(bad, &["--no-asserts"]);
        assert!(ok, "BAD={bad}: {text}");
        assert!(text.contains("PASS"), "BAD={bad}: {text}");
        assert!(!text.contains("ARCH-COVER"), "BAD={bad}: {text}");
        assert!(!text.contains("not checked"), "BAD={bad}: {text}");
    }
}

/// A rule declared in a `bus` reaches the simulator as the port's own copy,
/// and a module whose only sequential code is a thread still has its rules
/// checked.
const LINK: &str = r#"
bus Stream
  valid: out Bool;
  last: out Bool;
  ready: in Bool;
  assert last_with_valid: (not last) or valid;
end bus Stream

module Link
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port go: in Bool;
  port d: in UInt<4>;
  port v: in Bool;
  port l: in Bool;
  port tx: initiator Stream;
  port q: out UInt<4>;
  reg held: UInt<4> reset rst => 0;
  thread Latch on clk rising, rst high
    wait until go;
    held <= d;
    wait 1 cycle;
  end thread Latch
  comb
    q = held;
    tx.valid = v;
    tx.last = l;
  end comb
  assert held_small: held < 10;
end module Link
"#;

const LINK_TB: &str = r#"
#include "VLink.h"
#include <cstdio>
#include <cstdlib>
int main() {
  const char* e = getenv("BAD");
  int bad = e ? atoi(e) : 0;
  VLink d;
  d.rst = 1; d.go = 0; d.d = 0; d.v = 0; d.l = 0; d.tx_ready = 1; d.clk = 0; d.eval();
  auto tick = [&]() { d.clk = 1; d.eval(); printf("q=%d\n", (int)d.q); d.clk = 0; d.eval(); };
  tick();
  d.rst = 0; d.v = 1; d.l = 1; tick();
  if (bad == 1) { d.v = 0; d.l = 1; tick(); }
  d.v = 0; d.l = 0;
  d.go = 1; d.d = bad == 2 ? 11 : 4; tick(); d.go = 0;
  for (int i = 0; i < 4; i++) tick();
  printf("PASS\n");
  return 0;
}
"#;

fn link_run(bad: &str) -> (bool, String) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Link.arch"), LINK).unwrap();
    std::fs::write(dir.path().join("tb.cpp"), LINK_TB).unwrap();
    sim(dir.path(), bad, &["Link.arch", "--tb", "tb.cpp"])
}

#[test]
fn bus_rules_and_thread_only_modules_are_checked() {
    let (ok, text) = link_run("0");
    assert!(ok, "{text}");
    assert!(text.contains("PASS"), "{text}");

    let (ok, text) = link_run("1");
    assert!(!ok, "{text}");
    assert!(
        text.contains("ARCH-ERROR: ASSERTION FAILED: Link.tx_last_with_valid"),
        "{text}"
    );

    let (ok, text) = link_run("2");
    assert!(!ok, "{text}");
    assert!(
        text.contains("ARCH-ERROR: ASSERTION FAILED: Link.held_small"),
        "{text}"
    );
}

/// A NIC-400 testbench written to break one protocol rule: `arch sim` used
/// to run it to the end and report that nothing stopped it. Now it stops on
/// the rule the testbench names, and the positive testbench of the same
/// module still passes with every rule checked.
#[test]
fn nic400_width_adapter_stops_on_the_rule_its_testbench_breaks() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/nic400");
    let dir = tempfile::tempdir().unwrap();
    for entry in std::fs::read_dir(&examples).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if name.ends_with(".arch") || name.ends_with(".cpp") {
            std::fs::copy(&path, dir.path().join(&name)).unwrap();
        }
    }
    let run = |tb: &str, flags: &[&str]| {
        let mut args = flags.to_vec();
        args.extend(["Nic400WidthAdapter.arch", "--tb", tb, "-o", "out"]);
        sim(dir.path(), "0", &args)
    };

    let (ok, text) = run("tb_nic400_width_adapter.cpp", &[]);
    assert!(
        ok && text.contains("PASS") && !text.contains("FAILED"),
        "{text}"
    );

    let (ok, text) = run("tb_nic400_width_adapter_fixed_reject.cpp", &[]);
    assert!(!ok, "{text}");
    assert!(
        text.contains("ARCH-ERROR: ASSERTION FAILED: Nic400WidthAdapter.ar_burst_supported")
            || text
                .contains("ARCH-ERROR: ASSUMPTION FAILED: Nic400WidthAdapter.ar_burst_supported"),
        "{text}"
    );

    let (_, text) = run(
        "tb_nic400_width_adapter_fixed_reject.cpp",
        &["--no-asserts"],
    );
    assert!(!text.contains("ARCH-ERROR"), "{text}");
}
