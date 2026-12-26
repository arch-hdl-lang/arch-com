//! `ghost` blocks: modeling code that only assertions read and synthesis skips.

use std::path::Path;
use std::process::Command;

const FIXTURE: &str = "tests/ghost/ReadBurst.arch";

fn arch(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_arch"))
        .args(args)
        .output()
        .expect("arch should run");
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

/// Write the fixture with `from` replaced by `to` and return its path.
fn variant(dir: &Path, name: &str, from: &str, to: &str) -> String {
    let source = std::fs::read_to_string(FIXTURE).unwrap();
    assert_eq!(
        source.matches(from).count(),
        1,
        "`{from}` should occur once"
    );
    let path = dir.join(format!("{name}.arch"));
    std::fs::write(&path, source.replace(from, to)).unwrap();
    path.to_str().unwrap().to_owned()
}

fn build(dir: &Path, source: &str, name: &str) -> String {
    let out = dir.join(format!("{name}.sv"));
    let (ok, text) = arch(&["build", source, "-o", out.to_str().unwrap()]);
    assert!(ok, "{text}");
    std::fs::read_to_string(out).unwrap()
}

/// What a synthesis tool reads: everything outside `translate_off` regions.
fn synthesized(rtl: &str) -> String {
    let mut kept = String::new();
    let mut hidden = false;
    for line in rtl.lines() {
        if line.contains("synopsys translate_off") {
            hidden = true;
        } else if line.contains("synopsys translate_on") {
            hidden = false;
        } else if !hidden {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    kept
}

const GHOST_BLOCK: &str = "  ghost Beats
    reg left: UInt<8> reset rst => 0;
    let final_beat: Bool = left == 0;
    seq on clk rising
      if ar_valid and (not active)
        left <= ar_len;
      elsif r_valid and (left != 0)
        left <= left -% 1;
      end if
    end seq
  end ghost Beats

  assert last_on_final_beat: (not (active and r_valid)) or (r_last == final_beat);
";

#[test]
fn ghost_code_is_emitted_only_inside_translate_off() {
    let dir = tempfile::tempdir().unwrap();
    let with = build(dir.path(), FIXTURE, "with");
    // The ghost register, its logic and the rule that reads it are emitted.
    assert!(with.contains("logic [7:0] left;"), "{with}");
    assert!(with.contains("left <= ar_len;"), "{with}");
    assert!(with.contains("r_last == final_beat"), "{with}");
    // None of it is visible to synthesis.
    let visible = synthesized(&with);
    for hidden in ["left", "final_beat"] {
        assert!(!visible.contains(hidden), "{hidden} is visible:\n{visible}");
    }
    // Synthesis reads exactly the design that has no ghost block at all.
    let plain = variant(dir.path(), "plain", GHOST_BLOCK, "");
    let without = build(dir.path(), &plain, "without");
    assert_eq!(visible, synthesized(&without));
    // The declaration precedes the rule that reads it.
    assert!(with.find("logic final_beat;").unwrap() < with.find("r_last == final_beat").unwrap());
}

#[test]
fn design_code_cannot_read_or_assign_ghost_signals() {
    let dir = tempfile::tempdir().unwrap();
    let ghost_only = "is declared in ghost block `Beats`";
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "let",
            "  comb\n    ar_ready",
            "  let spy: Bool = final_beat;\n  comb\n    ar_ready",
            ghost_only,
        ),
        (
            "comb",
            "busy = active;",
            "busy = active and (left == 0);",
            ghost_only,
        ),
        (
            "seq",
            "elsif r_valid and r_last\n      active",
            "elsif r_valid and final_beat\n      active",
            ghost_only,
        ),
        (
            "guard",
            "  reg active: Bool reset rst => false;",
            "  reg active: Bool reset rst => false;\n  reg data: UInt<8> guard final_beat;",
            "guard signal `final_beat` for `data` not found",
        ),
        (
            "design_drives_ghost",
            "      active <= true;",
            "      active <= true;\n      left <= 0;",
            "multiple drivers",
        ),
    ];
    for (name, from, to, expected) in cases {
        let (ok, text) = arch(&["check", &variant(dir.path(), name, from, to)]);
        assert!(!ok && text.contains(expected), "{name}: {text}");
    }
    // An instance connection is a read too.
    let source = std::fs::read_to_string(FIXTURE).unwrap();
    let path = dir.path().join("inst.arch");
    std::fs::write(
        &path,
        format!(
            "module Sink\n  port d: in Bool;\n  port q: out Bool;\n  comb q = d; end comb\n\
             end module Sink\n\n{}",
            source.replace(
                "  comb\n    ar_ready",
                "  wire seen: Bool;\n  inst sink: Sink\n    d <- final_beat;\n    q -> seen;\n  \
                 end inst sink\n  comb\n    ar_ready"
            )
        ),
    )
    .unwrap();
    let (ok, text) = arch(&["check", path.to_str().unwrap()]);
    assert!(!ok && text.contains(ghost_only), "inst: {text}");
}

#[test]
fn design_code_cannot_be_the_only_driver_of_a_ghost_signal() {
    // The ghost block only declares `mark`, so no second driver hides the error.
    let dir = tempfile::tempdir().unwrap();
    let source = std::fs::read_to_string(FIXTURE).unwrap();
    let declare = |kind: &str| {
        source.replace(
            "    reg left: UInt<8> reset rst => 0;",
            &format!("    reg left: UInt<8> reset rst => 0;\n    {kind}"),
        )
    };
    let sink = "module Sink\n  port d: in Bool;\n  port q: out Bool;\n  comb q = d; end comb\n\
                end module Sink\n\n";
    let cases = [
        (
            "seq",
            declare("reg mark: Bool reset rst => false;").replace(
                "      active <= true;",
                "      active <= true;\n      mark <= true;",
            ),
            "`mark` is declared in ghost block `Beats`",
        ),
        (
            "comb",
            declare("wire mark: Bool;").replace(
                "    busy = active;",
                "    busy = active;\n    mark = active;",
            ),
            "`mark` is declared in ghost block `Beats`",
        ),
        (
            "inst_output",
            format!(
                "{sink}{}",
                declare("wire mark: Bool;").replace(
                    "  comb\n    ar_ready",
                    "  inst sink: Sink\n    d <- active;\n    q -> mark;\n  end inst sink\n  \
                     comb\n    ar_ready"
                )
            ),
            "instance `sink` is connected to `mark`",
        ),
    ];
    for (name, text, expected) in cases {
        assert!(text.contains("mark"), "{name}: the variant was not applied");
        let path = dir.path().join(format!("{name}.arch"));
        std::fs::write(&path, text).unwrap();
        let (ok, out) = arch(&["check", path.to_str().unwrap()]);
        assert!(!ok && out.contains(expected), "{name}: {out}");
    }
}

#[test]
fn ghost_code_cannot_drive_the_design() {
    let dir = tempfile::tempdir().unwrap();
    let design_signal = "assigns the design signal `busy`";
    let cases: &[(&str, &str, &str, &str)] = &[
        // Already driven by the design: the single-driver rule fires first.
        (
            "second_driver",
            "        left <= ar_len;",
            "        left <= ar_len;\n        active <= false;",
            "multiple drivers",
        ),
        // Driven by nothing else: only the ghost rule can catch it.
        (
            "only_driver_comb",
            "    busy = active;\n  end comb\n\n  ghost Beats",
            "  end comb\n\n  ghost Beats\n    comb\n      busy = active;\n    end comb",
            design_signal,
        ),
        (
            "only_driver_let",
            "    busy = active;\n  end comb\n\n  ghost Beats",
            "  end comb\n\n  ghost Beats\n    let busy = active;",
            design_signal,
        ),
    ];
    for (name, from, to, expected) in cases {
        let (ok, text) = arch(&["check", &variant(dir.path(), name, from, to)]);
        assert!(!ok && text.contains(expected), "{name}: {text}");
    }
}

#[test]
fn ghost_block_shape_is_checked() {
    let dir = tempfile::tempdir().unwrap();
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "no_reset",
            "reg left: UInt<8> reset rst => 0;",
            "reg left: UInt<8> reset none;",
            "ghost register `left` has no reset",
        ),
        (
            "instance",
            "    let final_beat: Bool = left == 0;",
            "    inst x: Foo end inst x\n    let final_beat: Bool = left == 0;",
            "found inst",
        ),
        (
            "closing_name",
            "end ghost Beats",
            "end ghost Beat",
            "expected `Beats`, found `Beat`",
        ),
        (
            "name_clash",
            "reg left: UInt<8> reset rst => 0;",
            "reg left: UInt<8> reset rst => 0;\n    reg active: Bool reset rst => false;",
            "duplicate definition: `active`",
        ),
    ];
    for (name, from, to, expected) in cases {
        let (ok, text) = arch(&["check", &variant(dir.path(), name, from, to)]);
        assert!(!ok && text.contains(expected), "{name}: {text}");
    }
}

#[test]
fn ghost_is_still_an_ordinary_name() {
    // `ghost` is contextual: it opens a block only when a name follows it.
    let dir = tempfile::tempdir().unwrap();
    let path = variant(
        dir.path(),
        "name",
        "  reg active:",
        "  wire ghost: Bool;\n  comb ghost = ar_valid; end comb\n  reg active:",
    );
    let (ok, text) = arch(&["check", &path]);
    assert!(ok, "{text}");
}

const HEAD: &str = "module M
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port x: in Bool;
  port o: out Bool;
";

#[test]
fn ghost_code_cannot_leave_its_region() {
    // Each of these would put ghost code where synthesis reads it, or let
    // the design read a ghost signal unnoticed.
    let cases: &[(&str, &str, &str)] = &[
        // A register that no `seq` assigns gets a reset-only process, which
        // is emitted with the design's own.
        (
            "",
            "  let o = x;
  ghost G
    reg k: UInt<4> reset rst => 5;
  end ghost G
  assert a: k == 5;
",
            "ghost register `k` is never assigned in a ghost `seq`",
        ),
        // A log statement closes the hidden region early.
        (
            "",
            "  let o = x;
  ghost G
    reg k: Bool reset rst => false;
    seq on clk rising
      log(Low, \"T\", \"x\");
      k <= x;
    end seq
  end ghost G
  assert a: k or x;
",
            "holds a `log` statement",
        ),
        // A thread is design code.
        (
            "",
            "  ghost G
    reg k: Bool reset rst => false;
  end ghost G
  thread t on clk rising, rst high
    wait until x;
    k <= true;
  end thread t
  let o = x;
",
            "which is declared in ghost block `G`",
        ),
        // With the ghost register removed, `o = N` would read the function.
        (
            "function N() -> Bool
  return true;
end function N
",
            "  ghost G
    reg N: Bool reset rst => false;
    seq on clk rising
      N <= x;
    end seq
  end ghost G
  let o = N;
",
            "ghost signal `N` of block `G` has the name of a global",
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    for (before, body, expected) in cases {
        let path = dir.path().join("m.arch");
        std::fs::write(&path, format!("{before}{HEAD}{body}end module M\n")).unwrap();
        let (ok, text) = arch(&["check", path.to_str().unwrap()]);
        let flat = text.replace("\n  │ ", " ");
        assert!(
            !ok && flat.contains(expected),
            "expected `{expected}`:\n{text}"
        );
    }
}

#[test]
fn ghost_lets_are_declared_before_use() {
    // `a` reads `b`, which is declared after it.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m.arch");
    let body = "  let o = x;
  ghost G
    let a: Bool = b;
    let b: Bool = x;
  end ghost G
  assert p: a or x;
";
    std::fs::write(&path, format!("{HEAD}{body}end module M\n")).unwrap();
    let rtl = build(dir.path(), path.to_str().unwrap(), "m");
    let at = |text: &str| {
        rtl.find(text)
            .unwrap_or_else(|| panic!("no `{text}` in:\n{rtl}"))
    };
    assert!(at("logic b;") < at("assign a = b;"), "{rtl}");
    assert!(at("synopsys translate_off") < at("logic a;"), "{rtl}");
}
