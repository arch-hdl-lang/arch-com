// Regression: `arch sim` used to emit non-compiling C++ for a `linklist`
// read/write op that omits the optional `resp_valid` port — `write_data`,
// `read_data`, `next` and `prev` all assigned `_ctrl_<op>_resp_v`, which is
// declared only when the port exists. The SV emitter already drove only the
// response signals each op has a port for, so the two backends disagreed at the
// C++ compile step. The `resp_valid` pulse is now emitted only when the port is
// present, matching the SV emitter. The fixture declares all four response-less
// read/write ops so each emitter is exercised.

use std::process::Command;

#[test]
fn arch_sim_builds_and_runs_respless_read_write_ops() {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = Command::new(env!("CARGO_BIN_EXE_arch"))
        .arg("sim")
        .arg("tests/linklist_write_respless/Wd.arch")
        .arg("--tb")
        .arg("tests/linklist_write_respless/tb.cpp")
        .arg("--outdir")
        .arg(dir.path())
        .output()
        .expect("run arch sim");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "arch sim must build and run the response-less read/write op design:\n{stdout}\n{stderr}"
    );
    // The write landed at the allocated slot and read back through read_data.
    assert!(
        stdout.contains("readback 0xab"),
        "the byte written through write_data must read back:\n{stdout}\n{stderr}"
    );
}
