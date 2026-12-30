//! `arch sim` checks `assert` / `assume` rules at every rising clock edge
//! while reset is inactive, and counts `cover` hits. That covers same-cycle
//! rules and those using `past`, `rose`, `fell` and a top-level `|=>`.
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
  assert ahead: ##1 en |=> (cnt < 13);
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
    // The `##1` rule is named as not checked, and nothing else is.
    assert!(text.contains("not checked in `Rules`: ahead\n"), "{text}");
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

/// Rules that read another clock edge. Every expected edge below was read
/// off Verilator 5.048 `--assert` running the same testbench on the emitted
/// SV (without `r_ahead`, which needs `--timing` there).
const TEMPORAL: &str = r#"
module Tmp
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port a: in Bool;
  port b: in Bool;
  port c: in Bool;
  port d: in Bool;
  port e: in Bool;
  port f: in Bool;
  port x: in UInt<4>;
  port s: in SInt<8>;
  port wide: in UInt<100>;
  assert r_rose: rose(a) |-> b;
  assert r_next: c |=> d;
  assert r_p2: e |-> (x == past(x, 2));
  assert r_sgn: f |-> (past(s, 1) < s);
  assert r_nest: past(past(x, 1), 1) == past(x, 2);
  assert r_wide: wide == past(wide, 1);
  assert r_ahead: ##1 c |=> d;
  cover c_fell: fell(a);
  cover c_next: c |=> d;
end module Tmp
"#;

const TEMPORAL_TB: &str = r#"
#include "VTmp.h"
#include <cstdio>
#include <cstdlib>
int main() {
  const char* env = getenv("BAD");
  int bad = env ? atoi(env) : 0;
  VTmp d;
  d.rst = 0; d.a = d.b = d.c = d.d = d.e = d.f = 0; d.x = 0; d.s = 0; d.clk = 0;
  int n = 0;
  auto tick = [&]() { d.clk = 1; d.eval(); printf("q=%d\n", ++n); fflush(stdout); d.clk = 0; d.eval(); };
  auto done = [&]() { printf("PASS\n"); return 0; };
  // No reset at all: the histories still hold their start value, zero.
  if (bad == 1) { d.a = 1; }               // rose(a) at the first edge, b low
  if (bad == 2) { d.e = 1; d.x = 5; }      // x is 5, past(x, 2) is still 0
  if (bad == 3) { d.f = 1; d.s = 0xFD; }   // 0 < -3 is false
  d.eval();
  if (bad >= 1 && bad <= 3) { tick(); tick(); return done(); }
  d.rst = 1; tick(); tick();
  // Antecedent on the last edge in reset: nothing is owed afterwards.
  if (bad == 4) { d.c = 1; tick(); d.rst = 0; d.c = 0; tick(); tick(); return done(); }
  // x changes during reset: the history has to sample there too.
  if (bad == 10) { d.x = 7; tick(); tick(); d.rst = 0; d.e = 1; tick(); tick(); return done(); }
  tick(); d.rst = 0; tick();
  // A reset edge where the consequent was due drops the check.
  if (bad == 5) { d.c = 1; tick(); d.c = 0; d.rst = 1; tick(); d.rst = 0; tick(); tick(); return done(); }
  if (bad == 6) { d.c = 1; tick(); d.c = 0; tick(); }                        // c, then d low
  if (bad == 7) { d.e = 1; d.x = 5; tick(); }                                // x changed 2 edges ago
  if (bad == 8) { d.s = 0xFE; tick(); d.f = 1; d.s = 0xFD; tick(); }         // -2 < -3 is false
  if (bad == 9) { d.b = 1; d.a = 1; tick(); d.a = 0; tick(); d.b = 0; d.a = 1; tick(); }
  // Clean: a falls once, and c is followed by d once.
  d.a = 1; d.b = 1; tick(); d.a = 0; tick();
  d.c = 1; tick(); d.c = 0; d.d = 1; tick(); d.d = 0; tick();
  return done();
}
"#;

fn temporal_run(bad: &str) -> (bool, String) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Tmp.arch"), TEMPORAL).unwrap();
    std::fs::write(dir.path().join("tb.cpp"), TEMPORAL_TB).unwrap();
    sim(dir.path(), bad, &["Tmp.arch", "--tb", "tb.cpp"])
}

#[test]
fn temporal_rules_pass_a_clean_run_and_count_covers() {
    let (ok, text) = temporal_run("0");
    assert!(ok, "{text}");
    assert!(text.contains("PASS"), "{text}");
    assert_eq!(edges(&text), 9, "{text}");
    assert!(
        text.contains("ARCH-COVER: Tmp.c_fell: hit 1 times"),
        "{text}"
    );
    // `cover a |=> b` counts the edges where `b` follows `a`.
    assert!(
        text.contains("ARCH-COVER: Tmp.c_next: hit 1 times"),
        "{text}"
    );
    // The two rules left out are named, each with its reason.
    assert!(
        text.contains("at the top of the rule; not checked in `Tmp`: r_ahead\n"),
        "{text}"
    );
    assert!(
        text.contains("or call result); not checked in `Tmp`: r_wide\n"),
        "{text}"
    );
}

#[test]
fn a_history_starts_at_zero_and_is_checked_from_the_first_edge() {
    for (bad, rule) in [("1", "r_rose"), ("2", "r_p2"), ("3", "r_sgn")] {
        let (ok, text) = temporal_run(bad);
        assert!(!ok, "BAD={bad}: {text}");
        assert!(
            text.contains(&format!("ARCH-ERROR: ASSERTION FAILED: Tmp.{rule}")),
            "BAD={bad}: {text}"
        );
        assert_eq!(edges(&text), 0, "BAD={bad}: {text}");
    }
}

#[test]
fn reset_drops_a_pending_next_cycle_check() {
    // The antecedent on the last edge in reset, and a reset edge where the
    // consequent was due: neither is a failure.
    for (bad, n) in [("4", 5), ("5", 8)] {
        let (ok, text) = temporal_run(bad);
        assert!(ok, "BAD={bad}: {text}");
        assert_eq!(edges(&text), n, "BAD={bad}: {text}");
    }
}

#[test]
fn temporal_rules_abort_at_the_edge_verilator_does() {
    for (bad, rule, n) in [
        ("6", "r_next", 5),
        ("7", "r_p2", 4),
        ("8", "r_sgn", 5),
        ("9", "r_rose", 6),
    ] {
        let (ok, text) = temporal_run(bad);
        assert!(!ok, "BAD={bad}: {text}");
        assert!(
            text.contains(&format!("ARCH-ERROR: ASSERTION FAILED: Tmp.{rule}")),
            "BAD={bad}: {text}"
        );
        assert_eq!(edges(&text), n, "BAD={bad}: {text}");
    }
}

#[test]
fn a_history_keeps_sampling_while_reset_is_active() {
    // `x` becomes 7 during reset. `past(x, 2)` on the first edge out of
    // reset is 7 only if the history took its samples in reset.
    let (ok, text) = temporal_run("10");
    assert!(ok, "{text}");
    assert_eq!(edges(&text), 6, "{text}");
}

/// `past` of values wider than a byte and of compound expressions, and a
/// `|=>` rule declared in a bus. Expected edges are Verilator's, as above.
const WIDE: &str = r#"
bus Dat
  data: out UInt<32>;
  valid: out Bool;
  ready: in Bool;
  assert keep: (past(valid, 1) and not past(ready, 1)) |-> (data == past(data, 1));
  assert fresh: rose(valid) |-> ready;
  assume answer: (valid and past(valid, 1) and not past(ready, 1)) |-> ready;
  assert hold: (valid and not ready) |=> valid;
end bus Dat

module Wd
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port en: in Bool;
  port p32: in UInt<32>;
  port p64: in UInt<64>;
  port a16: in UInt<16>;
  port b16: in UInt<16>;
  port sel: in Bool;
  port tx: initiator Dat;
  let l17: UInt<17> = a16 + b16;
  function dbl(v: UInt<16>) -> UInt<17>
    return v + v;
  end function dbl
  comb
    tx.data = p32;
    tx.valid = en;
  end comb
  assert sbus: en |-> (tx.data == past(tx.data, 1));
  assert s32: en |-> (p32 == past(p32, 1));
  assert s64: en |-> (p64 == past(p64, 1));
  assert slet: en |-> (l17 == past(l17, 1));
  assert sslice: en |-> (p32[31:12] == past(p32[31:12], 1));
  assert scat: en |-> ({a16, b16} == past({a16, b16}, 1));
  assert sadd: en |-> ((a16 + b16) == past(a16 + b16, 1));
  assert stern: en |-> ((sel ? a16 : b16) == past(sel ? a16 : b16, 1));
  assert sfn: en |-> (dbl(a16) == past(dbl(a16), 1));
end module Wd
"#;

const WIDE_TB: &str = r#"
#include "VWd.h"
#include <cstdio>
#include <cstdlib>
int main() {
  const char* env = getenv("BAD"); int bad = env ? atoi(env) : 0;
  VWd d; d.rst = 0; d.en = 0; d.sel = 1; d.clk = 0; d.tx_ready = 1;
  d.p32 = 0xDEADBEEFu; d.p64 = 0xFEDCBA9876543210ull; d.a16 = 0xF123; d.b16 = 0xE456; d.eval();
  int n = 0;
  auto tick = [&]() { d.clk = 1; d.eval(); printf("q=%d\n", ++n); fflush(stdout); d.clk = 0; d.eval(); };
  tick(); tick(); d.en = 1; tick(); tick();
  if (bad == 1) { d.p64 ^= (1ull << 40); tick(); }
  if (bad == 2) { d.p64 ^= (1ull << 63); tick(); }
  if (bad == 3) { d.sel = 0; tick(); }
  if (bad == 4) { d.b16 ^= 0x8000; d.a16 ^= 0x8000; tick(); }
  if (bad == 5) { d.p32 ^= 0x80000000u; tick(); }
  if (bad == 6) { d.tx_ready = 0; tick(); d.en = 0; tick(); }   // valid dropped while not ready
  if (bad == 7) { d.en = 0; tick(); d.tx_ready = 0; d.en = 1; tick(); }   // valid rises while not ready
  if (bad == 8) { d.tx_ready = 0; tick(); tick(); }   // not ready for a second cycle
  tick(); printf("PASS\n"); return 0;
}
"#;

fn wide_run(bad: &str) -> (bool, String) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Wd.arch"), WIDE).unwrap();
    std::fs::write(dir.path().join("tb.cpp"), WIDE_TB).unwrap();
    sim(dir.path(), bad, &["Wd.arch", "--tb", "tb.cpp"])
}

#[test]
fn past_keeps_every_bit_of_wide_and_compound_values() {
    // Every value here is above 255 and held steady, so a history stored
    // too narrow would break its rule on a clean run.
    let (ok, text) = wide_run("0");
    assert!(ok, "{text}");
    assert_eq!(edges(&text), 5, "{text}");
    // A call result has no width the simulator can tell: skipped, by name.
    assert!(
        text.contains("or call result); not checked in `Wd`: sfn\n"),
        "{text}"
    );
    for (bad, rule) in [
        ("1", "s64"),
        ("2", "s64"),
        ("3", "stern"),
        ("4", "slet"),
        ("5", "sbus"),
    ] {
        let (ok, text) = wide_run(bad);
        assert!(!ok, "BAD={bad}: {text}");
        assert!(
            text.contains(&format!("ARCH-ERROR: ASSERTION FAILED: Wd.{rule}")),
            "BAD={bad}: {text}"
        );
        assert_eq!(edges(&text), 4, "BAD={bad}: {text}");
    }
}

#[test]
fn a_next_cycle_rule_in_a_bus_is_checked_per_port() {
    let (ok, text) = wide_run("6");
    assert!(!ok, "{text}");
    assert!(
        text.contains("ARCH-ERROR: ASSERTION FAILED: Wd.tx_hold"),
        "{text}"
    );
    assert_eq!(edges(&text), 5, "{text}");
}

#[test]
fn past_and_rose_in_a_bus_rule_are_checked_per_port() {
    for (bad, failed) in [
        ("7", "ASSERTION FAILED: Wd.tx_fresh"),
        ("8", "ASSUMPTION FAILED: Wd.tx_answer"),
    ] {
        let (ok, text) = wide_run(bad);
        assert!(!ok, "BAD={bad}: {text}");
        assert!(
            text.contains(&format!("ARCH-ERROR: {failed}")),
            "BAD={bad}: {text}"
        );
        assert_eq!(edges(&text), 5, "BAD={bad}: {text}");
    }
}
