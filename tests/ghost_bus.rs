//! Rules and `ghost` blocks declared in a `bus`: every module port of the
//! bus gets its own copy, and a `target` port swaps `assert` and `assume`.

use std::path::Path;
use std::process::Command;

fn arch(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_arch"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("arch should run");
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

/// A folder with a copy of the fixture, so that the interface files that a
/// build writes next to its sources stay out of the repository.
fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for name in ["BurstRead", "BurstReader", "BurstSource"] {
        let file = format!("{name}.arch");
        std::fs::copy(
            Path::new("tests/ghost_bus").join(&file),
            dir.path().join(&file),
        )
        .unwrap();
    }
    dir
}

fn edit(dir: &Path, file: &str, from: &str, to: &str) {
    let path = dir.join(file);
    let source = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        source.matches(from).count(),
        1,
        "`{from}` should occur once"
    );
    std::fs::write(path, source.replace(from, to)).unwrap();
}

fn build(dir: &Path, module: &str) -> String {
    let out = format!("{module}.sv");
    let (ok, text) = arch(
        dir,
        &[
            "build",
            "BurstRead.arch",
            &format!("{module}.arch"),
            "-o",
            &out,
        ],
    );
    assert!(ok, "{text}");
    std::fs::read_to_string(dir.join(out)).unwrap()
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
        } else if !hidden && !line.trim_start().starts_with("//") {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    kept
}

const RULES: &str = "  ghost Beats
    reg open: Bool reset => false;
    reg left: UInt<LEN_W> reset => 0;
    seq
      if ar_valid and ar_ready
        open <= true;
        left <= ar_len;
      elsif r_valid and r_ready
        if left == 0
          open <= false;
        else
          left <= left -% 1;
        end if
      end if
    end seq
  end ghost Beats

  assert one_burst_at_a_time: (not ar_valid) or (not open);
  assume no_stray_beat: (not r_valid) or open;
  assume last_on_final_beat: (not r_valid) or (r_last == (left == 0));
";

#[test]
fn each_port_gets_the_rules_with_its_own_role() {
    let dir = fixture();
    let reader = build(dir.path(), "BurstReader");
    let source = build(dir.path(), "BurstSource");
    let kind = |rtl: &str, rule: &str| {
        let line = rtl
            .lines()
            .find(|l| l.trim_start().starts_with(&format!("rd_{rule}:")))
            .unwrap_or_else(|| panic!("no rd_{rule} in:\n{rtl}"));
        line.split_whitespace().nth(1).unwrap().to_owned()
    };
    // Written from the initiator's side; the target swaps them.
    for (rule, at_initiator, at_target) in [
        ("one_burst_at_a_time", "assert", "assume"),
        ("no_stray_beat", "assume", "assert"),
        ("last_on_final_beat", "assume", "assert"),
    ] {
        assert_eq!(kind(&reader, rule), at_initiator, "{rule}");
        assert_eq!(kind(&source, rule), at_target, "{rule}");
    }
    // The ghost code reads the port's signals and runs on the module's clock
    // and reset. The bus parameter is the port's value.
    for rtl in [&reader, &source] {
        assert!(rtl.contains("logic [3:0] rd_left;"), "{rtl}");
        assert!(
            rtl.contains("if (rd_ar_valid && rd_ar_ready) begin"),
            "{rtl}"
        );
        assert!(rtl.contains("rd_r_last == (rd_left == 0)"), "{rtl}");
    }

    // Synthesis reads the same design as with a bus that has no rules.
    let plain = fixture();
    edit(plain.path(), "BurstRead.arch", RULES, "");
    for (module, with) in [("BurstReader", &reader), ("BurstSource", &source)] {
        let without = build(plain.path(), module);
        assert!(!without.contains("rd_left"), "{without}");
        assert_eq!(synthesized(with), synthesized(&without), "{module}");
    }
}

#[test]
fn interface_file_carries_the_rules() {
    // A module compiled against the bus stub owes the same rules.
    let dir = fixture();
    let whole = build(dir.path(), "BurstReader");
    let stub = std::fs::read_to_string(dir.path().join("BurstRead.archi")).unwrap();
    assert!(
        stub.contains("ghost Beats") && stub.contains("assume no_stray_beat"),
        "{stub}"
    );

    let apart = tempfile::tempdir().unwrap();
    for file in ["BurstRead.archi", "BurstReader.arch"] {
        std::fs::copy(dir.path().join(file), apart.path().join(file)).unwrap();
    }
    let (ok, text) = arch(apart.path(), &["build", "BurstReader.arch", "-o", "r.sv"]);
    assert!(ok, "{text}");
    let alone = std::fs::read_to_string(apart.path().join("r.sv")).unwrap();
    let code = |rtl: &str| -> Vec<String> {
        rtl.lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .map(str::to_owned)
            .collect()
    };
    assert!(
        alone.contains("rd_last_on_final_beat: assume property"),
        "{alone}"
    );
    assert_eq!(code(&alone), code(&whole));
}

#[test]
fn bus_rules_read_only_the_bus() {
    let bus = "bus B\n  v: out Bool;\n";
    let module = "module M
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port p: initiator B;
  reg busy: Bool reset rst => false;
  comb
    p.v = busy;
  end comb
end module M
";
    let ghost = |reg: &str, seq: &str, stmt: &str| {
        format!("  ghost G\n    {reg}\n    {seq}\n      {stmt}\n    end seq\n  end ghost G\n")
    };
    let good = ghost("reg g: Bool reset => false;", "seq", "g <= v;");
    let cases: Vec<(String, String, &str)> = vec![
        // A rule may not reach into the module that has the port.
        (
            "  assert a: v or busy;\n".into(),
            module.into(),
            "bus `B` has no signal, param or ghost signal `busy`",
        ),
        (
            ghost("reg g: Bool reset rst => false;", "seq", "g <= v;"),
            module.into(),
            "ghost code in a bus names no reset",
        ),
        (
            ghost(
                "reg g: Bool reset => false;",
                "seq on clk rising",
                "g <= v;",
            ),
            module.into(),
            "ghost code in a bus names no clock",
        ),
        (
            "  assert v;\n".into(),
            module.into(),
            "a rule in a bus needs a name",
        ),
        (
            "  assert a: v;\n".into(),
            module.replace(
                "  port rst:",
                "  port clk2: in Clock<SysDomain>;\n  port rst:",
            ),
            "must have exactly one clock port",
        ),
        (
            "  assert a: v;\n".into(),
            module
                .replace("  port rst: in Reset<Sync>;\n", "")
                .replace(" reset rst => false", " reset none"),
            "must have exactly one reset port",
        ),
        (
            "  assert a: v;\n".into(),
            module
                .replace("initiator B;", "initiator Vec<B, 2>;")
                .replace("    p.v = busy;", "    p[0].v = busy;\n    p[1].v = busy;"),
            "which a `Vec` of bus ports cannot carry yet",
        ),
        (
            "  assert a: v;\n".into(),
            module.replace("  port p: initiator B;\n", "").replace(
                "  reg busy:",
                "  generate_if 1 > 0\n    port p: initiator B;\n  end generate_if\n  reg busy:",
            ),
            "which a port inside `generate` cannot carry yet",
        ),
        // Ghost code may not drive the bus, and the design may not read it.
        (
            ghost("reg g: Bool reset => false;", "seq", "v <= g;"),
            module.into(),
            "assigns the design signal `p`",
        ),
        (
            format!("{good}  assert a: g or v;\n"),
            module.replace("p.v = busy;", "p.v = p_g;"),
            "`p_g` is declared in ghost block `p_G`",
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    for (rules, module, expected) in cases {
        std::fs::write(
            dir.path().join("e.arch"),
            format!("{bus}{rules}end bus B\n{module}"),
        )
        .unwrap();
        let (ok, text) = arch(dir.path(), &["check", "e.arch"]);
        let flat = text.replace("\n  │ ", " ");
        assert!(
            !ok && flat.contains(expected),
            "expected `{expected}`:\n{text}"
        );
    }
    // A bus that no module uses is checked too.
    std::fs::write(
        dir.path().join("e.arch"),
        format!("{bus}  assert a: v or missing;\nend bus B\n"),
    )
    .unwrap();
    let (ok, text) = arch(dir.path(), &["check", "e.arch"]);
    assert!(!ok && text.contains("ghost signal `missing`"), "{text}");

    // The well-formed version of the same bus is accepted.
    std::fs::write(
        dir.path().join("e.arch"),
        format!("{bus}{good}  assert a: g or v or true;\nend bus B\n{module}"),
    )
    .unwrap();
    let (ok, text) = arch(dir.path(), &["check", "e.arch"]);
    assert!(ok, "{text}");
}

#[test]
#[ignore = "requires Yosys and z3"]
fn power_up_search_assumes_the_rules_of_the_other_side() {
    // The reader keeps only the beat marked `r_last`, in a register with no
    // reset. Its result is defined because the target owes `last_on_final_beat`.
    let run = |dir: &Path| {
        arch(
            dir,
            &["prove", "--power-up", "BurstRead.arch", "BurstReader.arch"],
        )
    };
    let dir = fixture();
    let (ok, text) = run(dir.path());
    assert!(
        ok && text.contains("assuming rd_last_on_final_beat, rd_no_stray_beat")
            && text.contains("no compared output differs"),
        "{text}"
    );
    for (from, to) in [
        // Without the rule, and with a rule that marks the wrong beat.
        (
            "  assume last_on_final_beat: (not r_valid) or (r_last == (left == 0));\n",
            "",
        ),
        ("(r_last == (left == 0))", "(r_last == (left == 1))"),
        // A ghost counter that is one beat off.
        ("left <= ar_len;", "left <= ar_len +% 1;"),
    ] {
        let dir = fixture();
        edit(dir.path(), "BurstRead.arch", from, to);
        let (ok, text) = run(dir.path());
        assert!(!ok && text.contains("result differs in cycle"), "{text}");
    }
}

#[test]
fn bus_params_take_the_value_at_the_port() {
    // `CW` defaults to an expression over `W`, and the port overrides `W`.
    let source = |port: &str| {
        format!(
            "bus Str
  param W: const = 8;
  param CW: const = $clog2(W);
  handshake_channel t: send kind: valid_ready
    data: UInt<W>;
    last: Bool;
  end handshake_channel t
  ghost Count
    reg n: UInt<CW> reset => 0;
    seq
      if t_valid and t_ready
        n <= t_last ? 0 : (n +% 1);
      end if
    end seq
  end ghost Count
  assert short_packets: (not (t_valid and (n == 3))) or t_last;
end bus Str
module Src
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port m: {port};
  reg c: UInt<2> reset rst => 0;
  comb
    m.t_valid = true;
    m.t_data = 0;
    m.t_last = c == 3;
  end comb
  seq on clk rising
    if m.t_ready
      c <= c +% 1;
    end if
  end seq
end module Src
"
        )
    };
    let dir = tempfile::tempdir().unwrap();
    for (port, width) in [
        ("initiator Str", "$clog2(8)"),
        ("initiator Str<W=16>", "$clog2(16)"),
    ] {
        std::fs::write(dir.path().join("s.arch"), source(port)).unwrap();
        let (ok, text) = arch(dir.path(), &["build", "s.arch", "-o", "s.sv"]);
        assert!(ok, "{text}");
        let rtl = std::fs::read_to_string(dir.path().join("s.sv")).unwrap();
        assert!(rtl.contains(&format!("logic [{width}-1:0] m_n;")), "{rtl}");
        assert!(rtl.contains("m_short_packets: assert property"), "{rtl}");
        // The handshake channel keeps its own protocol assertions.
        assert!(rtl.contains("_auto_hs_m_t_"), "{rtl}");
    }
}

const USER: &str = "module M
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port p: initiator PORT;
  comb
    p.v = false;
  end comb
end module M
";

#[test]
fn rules_reach_a_port_through_a_package_or_an_alias() {
    let bus = "bus B
  param W: const = 1;
  v: out Bool;
  ghost G
    reg n: UInt<W> reset => 0;
    seq
      n <= n +% 1;
    end seq
  end ghost G
  assert a: v or (n == 0);
end bus B
";
    let indented: String = bus.lines().map(|l| format!("  {l}\n")).collect();
    let aliased = USER.replace("  comb", "  type R = B<W=3>;\n  comb");
    let cases = [
        // (source, width of the ghost counter)
        (format!("{bus}{}", USER.replace("PORT", "B")), "p_n;"),
        (
            format!(
                "package P\n{indented}end package P\nuse P;\n{}",
                USER.replace("PORT", "B")
            ),
            "p_n;",
        ),
        (
            format!("{bus}{}", aliased.replace("PORT", "R")),
            "[2:0] p_n;",
        ),
        // The port's own value wins over the alias's.
        (
            format!("{bus}{}", aliased.replace("PORT", "R<W=5>")),
            "[4:0] p_n;",
        ),
    ];
    for (source, counter) in cases {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("m.arch"), &source).unwrap();
        let (ok, text) = arch(dir.path(), &["build", "m.arch", "-o", "m.sv"]);
        assert!(ok, "{text}\n{source}");
        let rtl = std::fs::read_to_string(dir.path().join("m.sv")).unwrap();
        assert!(rtl.contains("p_a: assert property"), "{rtl}\n{source}");
        assert!(rtl.contains(counter), "expected `{counter}`:\n{rtl}");
    }
}

#[test]
fn bus_rules_mean_the_same_at_every_port() {
    // Each of these would be looked up in the module that has the port.
    let module = USER.replace("PORT", "B");
    let ghost = |decl: &str, stmt: &str| {
        format!("  ghost G\n    {decl}\n    seq\n      {stmt}\n    end seq\n  end ghost G\n")
    };
    let cases: Vec<(String, String, &str)> =
        vec![
        (
            "".into(),
            "  assert a: v or helper(v);\n".into(),
            "may call only a top-level or package function, and `helper` is not one",
        ),
        // A history is legal in a rule only, as in a module.
        (
            "".into(),
            ghost("reg g: Bool reset => false;", "g <= past(v, 1);"),
            "`past` is legal only in a rule",
        ),
        (
            "".into(),
            ghost("reg g: Bool reset => false;", "g <= rose(v);"),
            "`rose` is legal only in a rule",
        ),
        (
            "".into(),
            format!("  param T: type = Bool;\n{}", ghost("reg g: T reset => false;", "g <= v;")),
            "cannot use the type param `T` yet",
        ),
        (
            "".into(),
            ghost(
                "reg g: Bool reset => false;",
                "match v\n        LIMIT => g <= true;\n        _ => g <= false;\n      end match",
            ),
            "cannot match on the name `LIMIT`",
        ),
        (
            "".into(),
            ghost("reg v: Bool reset => false;", "v <= true;"),
            "has both a signal and a ghost signal named `v`",
        ),
        (
            "".into(),
            ghost("reg g: Bool reset => false async low;", "g <= v;"),
            "names no reset kind or level",
        ),
        // A `reg default` of an earlier module gives a bus register no reset.
        (
            "module Before
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port o: out Bool;
  reg default: reset rst => false;
  reg r: Bool;
  seq on clk rising
    r <= not r;
  end seq
  let o = r;
end module Before
"
            .into(),
            ghost("reg g: Bool;", "g <= v;"),
            "ghost register `p_g` has no reset",
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    for (before, rules, expected) in cases {
        let source = format!("{before}bus B\n  v: out Bool;\n{rules}end bus B\n{module}");
        std::fs::write(dir.path().join("e.arch"), &source).unwrap();
        let (ok, text) = arch(dir.path(), &["check", "e.arch"]);
        let flat = text.replace("\n  │ ", " ");
        assert!(
            !ok && flat.contains(expected),
            "expected `{expected}`:\n{text}\n{source}"
        );
    }
    // A top-level function may be called.
    let source = format!(
        "function helper(x: Bool) -> Bool\n  return not x;\nend function helper\n\
         bus B\n  v: out Bool;\n  assert a: v or helper(v);\nend bus B\n{module}"
    );
    std::fs::write(dir.path().join("e.arch"), &source).unwrap();
    let (ok, text) = arch(dir.path(), &["check", "e.arch"]);
    assert!(ok, "{text}");
}

#[test]
fn a_bus_rule_may_read_earlier_cycles() {
    // `past`, `rose` and `fell` are built in, so they mean the same at every
    // port: each copy reads the signals of its own port.
    let bus = "bus B
  param BACK: const = 1;
  v: out Bool;
  r: in Bool;
  assert held: (past(v, BACK) and not past(r, 1)) |-> v;
  assume taken: fell(v) |-> past(r, 1);
  cover began: rose(v);
end bus B
";
    let module = "module M
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port a: initiator B;
  port b: target B<BACK=2>;
  comb
    a.v = b.v;
    b.r = a.r;
  end comb
end module M
";
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("B.arch"), bus).unwrap();
    std::fs::write(dir.path().join("M.arch"), module).unwrap();
    let (ok, text) = arch(dir.path(), &["build", "B.arch", "M.arch", "-o", "M.sv"]);
    assert!(ok, "{text}");
    let rtl = std::fs::read_to_string(dir.path().join("M.sv")).unwrap();
    // The same from the interface file of the bus alone.
    let apart = tempfile::tempdir().unwrap();
    for file in ["B.archi", "M.arch"] {
        std::fs::copy(dir.path().join(file), apart.path().join(file)).unwrap();
    }
    let (ok, text) = arch(apart.path(), &["build", "M.arch", "-o", "M.sv"]);
    assert!(ok, "{text}");
    let rtl = rtl + &std::fs::read_to_string(apart.path().join("M.sv")).unwrap();
    for line in [
        "a_held: assert property (@(posedge clk) disable iff (rst) ($past(a_v, 1) && !$past(a_r, 1)) |-> a_v)",
        "a_taken: assume property (@(posedge clk) disable iff (rst) $fell(a_v) |-> $past(a_r, 1));",
        "a_began: cover property (@(posedge clk) disable iff (rst) $rose(a_v));",
        // The target port swaps assert and assume, and has its own `BACK`.
        "b_held: assume property (@(posedge clk) disable iff (rst) ($past(b_v, 2) && !$past(b_r, 1)) |-> b_v);",
        "b_taken: assert property (@(posedge clk) disable iff (rst) $fell(b_v) |-> $past(b_r, 1))",
    ] {
        assert_eq!(rtl.matches(line).count(), 2, "`{line}`:\n{rtl}");
    }
}
