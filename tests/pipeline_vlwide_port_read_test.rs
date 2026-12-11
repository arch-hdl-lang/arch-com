// Regression for arch#1191: a `pipeline` stage that reads a 65..=128-bit
// *input port* into a carrier-band expression emitted C++ that did not compile.
// Such a port is carried as `VlWide<N>`, but `pipeline_sim_expr`
// (`src/sim_codegen/pipeline.rs`) read the port Ident as the bare member name
// and the carrier-band lowering then cast the `VlWide` operand straight to
// `_arch_u128` (which has no conversion operator from `VlWide`), so `arch sim`
// failed with `assigning to '_arch_u128' ... from incompatible type
// 'VlWide<3>'`. The module emitter handled the identical design correctly by
// bridging the read through `_arch_vl_to_u128`; the pipeline emitter now does
// the same at the port-read boundary.
//
// This is orthogonal to #1187/#1190 (65..=128-bit values built *internally* in
// the `_arch_u128` carrier) and to #1188 (>128-bit VlWide). Here the value is
// <=128 bits but lives in a `VlWide` carrier purely because it is a *port*.
//
// The fix has two halves and this fixture covers both: the `Ident` arm bridges
// a direct carrier-band port read (`+%`, `-%`, `~`), and `ctx.wide_names` makes
// the `cpp_expr` catch-all bridge expr kinds with no manual arm (the `c[64 +:
// 32]` PartSelect). Both emit `_arch_vl_to_u128(c._data, 3)`.
//
// Non-vacuity: pre-fix the generated C++ did not compile, so `arch sim` failed
// outright (`output.status.success()` is false). The testbench additionally
// pins the computed values so a future bridge that compiles but reads the wrong
// words would still be caught.
//
// The wide-*output*-port write boundary was already bridged (via
// `_arch_u128_to_vl`) and is not retested here. The parallel-`thread` sim
// emitter should be audited for the same read boundary separately (#1191).
use std::process::Command;

const PIPE_VLWIDE_READ: &str = r#"
pipeline PipeVlwRead
  port clk:   in Clock<SysDomain>;
  port reset: in Reset<Sync, High>;
  port c: in UInt<96>;
  port d: in UInt<96>;
  port o_add: out UInt<32>;
  port o_sub: out UInt<32>;
  port o_not: out UInt<32>;
  port o_ps:  out UInt<32>;

  stage S0
    reg r_add: UInt<96> reset reset => 0;
    reg r_sub: UInt<96> reset reset => 0;
    reg r_not: UInt<96> reset reset => 0;
    reg r_ps:  UInt<32> reset reset => 0;
    seq on clk rising
      r_add <= c +% d;
      r_sub <= c -% d;
      r_not <= ~c;
      r_ps  <= c[64 +: 32];
    end seq
    comb
      o_add = r_add[95:64];
      o_sub = r_sub[31:0];
      o_not = r_not[31:0];
      o_ps  = r_ps;
    end comb
  end stage S0
end pipeline PipeVlwRead
"#;

#[test]
fn pipeline_reads_wide_input_port_through_u128_bridge_in_native_sim() {
    let temp = tempfile::tempdir().expect("tempdir");
    let source = temp.path().join("PipeVlwRead.arch");
    let tb = temp.path().join("tb.cpp");
    std::fs::write(&source, PIPE_VLWIDE_READ).expect("write source");
    std::fs::write(
        &tb,
        r#"
#include "VPipeVlwRead.h"
#include <cassert>
int main() {
  VPipeVlwRead dut;
  // Reset.
  dut.reset = 1; dut.clk = 0; dut.eval(); dut.clk = 1; dut.eval();
  // Drive two 96-bit inputs whose significant bits live above word 1 (bit 80),
  // so the VlWide->u128 bridge must read all three backing words, not just the
  // low 64 bits. c = 2^80 + 0x100, d = 2^80 + 9.
  dut.reset = 0;
  dut.c = ((unsigned __int128)1 << 80) + 0x100;
  dut.d = ((unsigned __int128)1 << 80) + 9;
  dut.clk = 0; dut.eval(); dut.clk = 1; dut.eval(); dut.clk = 0; dut.eval();

  // r_add = c +% d = 2^81 + 0x109 (fits in 96 bits, no wrap).
  //   o_add = r_add[95:64] = bit 81 only = 2^17 = 131072.
  assert(dut.o_add == 131072u);
  // r_sub = c -% d = 0x100 - 9 = 0xF7 = 247 (high bits cancel).
  //   o_sub = r_sub[31:0] = 247.
  assert(dut.o_sub == 247u);
  // r_not = ~c ; low 32 bits = ~0x100 = 0xFFFFFEFF = 4294967039.
  //   o_not = r_not[31:0] = 4294967039.
  assert(dut.o_not == 4294967039u);
  // r_ps = c[64 +: 32]: bit 80 lands at window position 16 = 2^16 = 65536.
  // (PartSelect has no manual arm in pipeline_sim_expr, so this read routes
  //  through the cpp_expr catch-all, exercising ctx.wide_names rather than the
  //  Ident arm.)
  assert(dut.o_ps == 65536u);
  return 0;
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
        "pipeline wide-input-port read simulation failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
