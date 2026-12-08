// Regression for arch-com#1194: `arch sim` of a `pipeline` whose stage reads a
// `Vec<T, N>` **input port** miscompiled. The pipeline sim emitter registered
// the vector port as a single scalar member (`uint32_t v;`, also width-
// truncated) instead of an element array (`uint16_t v[6]`), and element
// indexing `v[i]` lowered to a 1-bit *bit-select* `(v >> i) & 1` instead of
// element access. `arch check` passed and the design built and ran, but read
// the wrong value — a silent sim miscompile (sim != SV). The module emitter
// handled the identical port correctly, so the bug was specific to
// `gen_pipeline` / `pipeline_sim_expr`.
//
// A `pipeline` output must come from a stage register, so a Vec input port can
// only be *read* inside a `seq` block (a `comb` path straight from an input is
// rejected by `arch check`). This test therefore exercises the reachable
// surface: a seq read with a constant index (`v[2]`) and a seq read with a
// runtime index (`v[sel]`). Both lower through the shared `pipeline_sim_expr`
// `Index` arm.
//
// Non-vacuity: pre-fix the port member was a scalar, so the testbench's
// `dut.v[i] = ...` does not even compile — the sim build fails and this test
// fails. Verilator agrees with the post-fix native result (o=0x1002,
// odyn=0x1004), confirming sim == SV.
use std::process::Command;

const PIPE_VEC_INPUT: &str = r#"
pipeline PipeVecInput
  port clk:   in Clock<SysDomain>;
  port reset: in Reset<Sync, High>;
  port v:   in Vec<UInt<16>, 6>;
  port sel: in UInt<3>;
  port o:    out UInt<16>;
  port odyn: out UInt<16>;

  stage S0
    reg r:    UInt<16> reset reset => 0;
    reg rdyn: UInt<16> reset reset => 0;
    seq on clk rising
      r    <= v[2];
      rdyn <= v[sel];
    end seq
    comb
      o    = r;
      odyn = rdyn;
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
  // Drive the vector input: v[i] = 0x1000 + i. (Pre-fix `v` was a scalar and
  // this subscript did not compile.)
  dut.reset = 0;
  for (int i = 0; i < 6; i++) dut.v[i] = 0x1000 + i;
  dut.sel = 4;                 // runtime index selects v[4] = 0x1004
  dut.eval();
  // One rising edge latches r <= v[2] and rdyn <= v[sel].
  dut.clk = 1; dut.eval(); dut.clk = 0; dut.eval();
  // Constant-index read: v[2] = 0x1002. Pre-fix this read ((v>>2)&1) = 0.
  assert(dut.o == 0x1002);
  // Runtime-index read: v[4] = 0x1004. Pre-fix this read ((v>>sel)&1).
  assert(dut.odyn == 0x1004);
}
"#,
    )
    .expect("write testbench");

    let output = Command::new(env!("CARGO_BIN_EXE_arch"))
        .args(["sim"])
        .arg(&source)
        .args(["--tb"])
        .arg(&tb)
        .arg("--outdir")
        .arg(temp.path().join("sim"))
        .output()
        .expect("run arch sim");
    assert!(
        output.status.success(),
        "pipeline Vec input-port simulation failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
