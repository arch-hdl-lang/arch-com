//! Regression coverage for 65..=128-bit (`_arch_u128` carrier) width
//! correctness inside a `pipeline` stage in the native `arch sim` model
//! (#1187).
//!
//! `pipeline_sim_expr` (src/sim_codegen/pipeline.rs) duplicates expression
//! lowering and was never made carrier-aware: concatenations were assembled in
//! `uint64_t` (dropping every bit at or above 64), wrapping/widening arithmetic
//! was not masked to the ARCH width in the carrier, `<<` was masked only at
//! <=64 bits, `~`/`.trunc<N>()`/`.sext<N>()` ignored the carrier, and `.zext`
//! truncated to 64 bits. The emitted SystemVerilog is width-correct, so each of
//! these was a silent `sim != SV` miscompile.
//!
//! The fixture builds 65..=128-bit values from narrow inputs (so they live in
//! the `_arch_u128` carrier, the band the issue is about) and exercises concat,
//! `+%`/`-%`/`*%`, a plain add whose carry lands in bit 64, `<<`, `~`, a wide
//! `.trunc<80>()`, a signed `.sext<96>()` wrap, and the 127/128-bit concat
//! boundaries. All expected values were cross-checked against the emitted
//! SystemVerilog under Verilator 5.048.

use std::process::Command;

fn arch() -> Command {
    Command::new(env!("CARGO_BIN_EXE_arch"))
}

#[test]
fn pipeline_u128_band_values_match_sv_sim() {
    let td = tempfile::tempdir().expect("tempdir");
    let out = arch()
        .arg("sim")
        .arg("tests/pipeline_sim_u128_band.arch")
        .arg("--tb")
        .arg("tests/pipeline_sim_u128_band_tb.cpp")
        .arg("--outdir")
        .arg(td.path())
        .output()
        .expect("run arch sim");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "arch sim should pass for pipeline_sim_u128_band\nstdout:\n{stdout}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(
        stdout.contains("14 pass / 0 fail"),
        "expected all fourteen pipeline u128-band checks to pass; got:\n{stdout}"
    );
}
