// Regression for arch-com#1194: `arch sim` of a `pipeline` whose stage reads a
// `Vec<T, N>` **input port** miscompiled. The pipeline sim emitter registered
// the vector port as a single scalar member (`uint32_t v;`, also width-
// truncated) instead of an element array, and element indexing `v[i]` lowered
// to a 1-bit *bit-select* `(v >> i) & 1` instead of element access. `arch
// check` passed and the design built and ran, but read the wrong value — a
// silent sim != SV miscompile. The module emitter handled the identical port
// correctly, so the bug was specific to `gen_pipeline` / `pipeline_sim_expr`.
//
// The fix mirrors the module emitter: a Vec input port becomes a public
// `name[N]` array (+ `name_0..` lane aliases), backed by an internal `_name[N]`
// refreshed from it at the top of `eval_comb`, and `v[i]` is routed through the
// shared `cpp_expr` path (via `ctx.vec_names`) so **every** expression form
// containing `v[i]` — a direct read, a runtime index, a part-select, a concat —
// lowers to element access with the always-on runtime bounds check, not a
// scalar bit-select.
//
// A pipeline output must come from a stage register, so a Vec input port is
// only *read* inside a `seq` block or a `let` binding feeding a register (a
// `comb` path straight from an input is rejected by `arch check`). This test
// exercises that surface: constant index (`v[2]`), runtime index (`v[sel]`),
// a bit-select of an element (`v[0][7:0]`), and a concat of two element
// slices. A second test confirms a runtime index out of range hard-aborts.
//
// Non-vacuity: pre-fix the port member was a scalar, so the testbench's
// `dut.v[i] = ...` does not even compile. Verilator agrees with the post-fix
// native result (confirmed manually: `input logic [5:0][15:0] v`, o=0x1002).
use std::process::Command;

const PIPE_VEC_INPUT: &str = r#"
pipeline PipeVecInput
  port clk:   in Clock<SysDomain>;
  port reset: in Reset<Sync, High>;
  port v:   in Vec<UInt<16>, 6>;
  port sel: in UInt<3>;
  port o:    out UInt<16>;
  port odyn: out UInt<16>;
  port oslice: out UInt<16>;

  stage S0
    reg r:    UInt<16> reset reset => 0;
    reg rdyn: UInt<16> reset reset => 0;
    reg rslc: UInt<16> reset reset => 0;
    seq on clk rising
      r    <= v[2];                      // direct constant index
      rdyn <= v[sel];                    // runtime index (bounds-checked)
      rslc <= {v[0][7:0], v[1][7:0]};    // concat of element bit-selects
    end seq
    comb
      o      = r;
      odyn   = rdyn;
      oslice = rslc;
    end comb
  end stage S0
end pipeline PipeVecInput
"#;

#[test]
fn pipeline_vec_input_port_reads_element_not_bitselect() {
    let temp = tempfile::tempdir().expect("tempdir");
    let source = temp.path().join("PipeVecInput.arch");
    let tb = temp.path().join("tb.cpp");
    std::fs::write(&source, PIPE_VEC_INPUT).expect("write source");
    std::fs::write(
        &tb,
        r#"
#include "VPipeVecInput.h"
#include <cassert>
int main() {
  VPipeVecInput dut;
  // Reset.
  dut.reset = 1; dut.clk = 0; dut.eval();
  dut.clk = 1; dut.eval(); dut.clk = 0; dut.eval();
  // Drive the vector input: v[i] = 0x1000 + i, with distinct low bytes on
  // v[0]/v[1] for the slice/concat check. (Pre-fix `v` was a scalar and this
  // subscript did not compile.)
  dut.reset = 0;
  for (int i = 0; i < 6; i++) dut.v[i] = 0x1000 + i;
  dut.v[0] = 0xAB12; dut.v[1] = 0xCD34;
  dut.sel = 4;                 // runtime index selects v[4] = 0x1004
  dut.eval();
  // One rising edge latches the three regs.
  dut.clk = 1; dut.eval(); dut.clk = 0; dut.eval();
  // Constant-index read: v[2] = 0x1002. Pre-fix read ((v>>2)&1) = 0.
  assert(dut.o == 0x1002);
  // Runtime-index read: v[4] = 0x1004. Pre-fix read ((v>>sel)&1).
  assert(dut.odyn == 0x1004);
  // Concat of element bit-selects: {v[0][7:0], v[1][7:0]} = {0x12, 0x34}.
  // This path goes through the shared cpp_expr catch-all, which pre-fix
  // bit-selected on what is now a C array (did not compile).
  assert(dut.oslice == 0x1234);
}
"#,
    )
    .expect("write testbench");

    let output = run_sim(&source, &tb, temp.path());
    assert!(
        output.status.success(),
        "pipeline Vec input-port simulation failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

const PIPE_VEC_OOB: &str = r#"
pipeline PipeVecOob
  port clk:   in Clock<SysDomain>;
  port reset: in Reset<Sync, High>;
  port v:   in Vec<UInt<16>, 6>;
  port sel: in UInt<3>;
  port o:    out UInt<16>;

  stage S0
    reg r: UInt<16> reset reset => 0;
    seq on clk rising
      r <= v[sel];
    end seq
    comb
      o = r;
    end comb
  end stage S0
end pipeline PipeVecOob
"#;

#[test]
fn pipeline_vec_input_port_runtime_index_is_bounds_checked() {
    let temp = tempfile::tempdir().expect("tempdir");
    let source = temp.path().join("PipeVecOob.arch");
    let tb = temp.path().join("tb.cpp");
    std::fs::write(&source, PIPE_VEC_OOB).expect("write source");
    std::fs::write(
        &tb,
        r#"
#include "VPipeVecOob.h"
int main() {
  VPipeVecOob dut;
  dut.reset = 1; dut.clk = 0; dut.eval();
  dut.clk = 1; dut.eval(); dut.clk = 0; dut.eval();
  dut.reset = 0;
  for (int i = 0; i < 6; i++) dut.v[i] = 0x1000 + i;
  dut.sel = 6;                 // out of range for a 6-element Vec
  dut.eval();
  dut.clk = 1; dut.eval();     // read v[6] → must hard-abort
  return 0;
}
"#,
    )
    .expect("write testbench");

    let output = run_sim(&source, &tb, temp.path());
    // The runtime bounds check must fire (non-zero exit, ARCH-ERROR on stderr).
    assert!(
        !output.status.success(),
        "expected a bounds-check abort for v[6] on a 6-element Vec, but the \
         simulation exited cleanly:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("out of bounds"),
        "expected an 'out of bounds' ARCH-ERROR, got stderr:\n{stderr}"
    );
}

fn run_sim(
    source: &std::path::Path,
    tb: &std::path::Path,
    dir: &std::path::Path,
) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_arch"))
        .args(["sim"])
        .arg(source)
        .args(["--tb"])
        .arg(tb)
        .arg("--outdir")
        .arg(dir.join("sim"))
        .output()
        .expect("run arch sim")
}
