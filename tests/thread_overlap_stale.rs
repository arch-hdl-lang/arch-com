//! A thread state entered early (comb overlap, thread spec §20.15) runs on the
//! edge of the state before it, so it must not read a register that state
//! assigns: it would see the value from before the assignment (#1268).

use std::path::Path;
use std::process::Command;

fn arch(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_arch"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run arch");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

/// `LATCH` is what the first state does with the request address.
fn forwarder(latch: &str) -> String {
    format!(
        "module Forward
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync, High>;
  port req: in Bool;
  port req_addr: in UInt<8>;
  port gnt: out Bool;
  port out_valid: out Bool;
  port out_addr: out UInt<8>;
  port out_ready: in Bool;
  reg addr_r: UInt<8> reset rst => 0;
  reg other_r: UInt<8> reset rst => 0;

  thread on clk rising, rst high
    default comb
      gnt = false;
      out_valid = false;
      out_addr = 0;
    end default

    do
      gnt = true;
      {latch}
    until req;
    do
      out_valid = true;
      out_addr = addr_r;
    until out_ready;
  end thread
end module Forward
"
    )
}

fn lowered(latch: &str) -> String {
    lowered_source(&forwarder(latch))
}

fn lowered_source(source: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("f.arch"), source).unwrap();
    let (ok, text) = arch(dir.path(), &["build", "f.arch", "-o", "f.sv"]);
    assert!(ok, "{text}");
    let sv = std::fs::read_to_string(dir.path().join("f.sv")).unwrap();
    sv.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The early arm of the second state: its outputs driven from the first.
const EARLY: &str = "if (_t0_state == _t0_S0_wait_until && req) begin out_valid = 1'b1;";

#[test]
fn overlap_waits_for_a_register_the_source_state_assigns() {
    // The second state presents `addr_r`, which the first state is still
    // writing in the cycle it exits.
    let sv = lowered("addr_r <= req_addr;");
    assert!(!sv.contains(EARLY), "stale `addr_r` presented early:\n{sv}");
    // The same register, one `let` away.
    let through_let = forwarder("addr_r <= req_addr;")
        .replace(
            "  reg other_r",
            "  let next_addr: UInt<8> = addr_r +% 1;\n  reg other_r",
        )
        .replace("out_addr = addr_r;", "out_addr = next_addr;");
    let sv = lowered_source(&through_let);
    assert!(
        !sv.contains(EARLY),
        "stale `next_addr` presented early:\n{sv}"
    );
    // An unrelated register does not hold the overlap back.
    let sv = lowered("other_r <= req_addr;");
    assert!(sv.contains(EARLY), "overlap lost:\n{sv}");
}

/// The two converters in which the bug was found: each latches a request and
/// issues the onward request from those registers in the next state.
#[test]
fn nic400_converters_issue_the_request_they_latched() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/nic400");
    let dir = tempfile::tempdir().unwrap();
    for entry in std::fs::read_dir(&examples).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if name.ends_with(".arch") || name.ends_with(".cpp") {
            std::fs::copy(&path, dir.path().join(&name)).unwrap();
        }
    }
    for (module, tb) in [
        ("Nic400Axi4ToAxi3.arch", "tb_nic400_axi4_to_axi3_split.cpp"),
        ("Nic400Axi3ToAxi4.arch", "tb_nic400_axi3_to_axi4_limit.cpp"),
    ] {
        let (ok, text) = arch(dir.path(), &["sim", module, "--tb", tb, "-o", "out"]);
        assert!(
            ok && text.contains("PASS ") && !text.contains("FAIL"),
            "{tb}:\n{text}"
        );
    }
}
