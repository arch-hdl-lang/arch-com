// Self-checking testbench for #1187: 65..=128-bit (`_arch_u128` carrier)
// values inside a `pipeline` stage. Every expected value was cross-checked
// against the emitted SystemVerilog under Verilator 5.048 (see
// pipeline_sim_u128_band.arch). Prints "N pass / M fail".
#include "VPipeU128Band.h"
#include <cstdint>
#include <cstdio>

static int passes = 0;
static int fails = 0;

static void check(const char *name, uint32_t got, uint32_t want) {
  if (got == want) {
    passes++;
  } else {
    fails++;
    printf("FAIL %-12s got=%08x want=%08x\n", name, got, want);
  }
}

int main() {
  VPipeU128Band d;
  d.a = 0x0123456789ABCDEFULL;
  d.b = 0x00000001u;
  d.e = 0x1111111122222222ULL;
  d.f = 0x33333333u;
  d.sh = 4;
  d.x = (uint32_t)(-5);
  d.y = (uint32_t)(-7);
  d.oa = 0xFFFFFFFFFFFFFFFFULL;
  d.ob = 3;

  d.rst = 1;
  d.clk = 0;
  d.eval();
  d.clk = 1;
  d.eval();
  d.rst = 0;
  for (int i = 0; i < 3; i++) {
    d.clk = 0;
    d.eval();
    d.clk = 1;
    d.eval();
  }

  // Concat built in the carrier (not truncated to uint64_t).
  check("concat", d.o_concat, 0x01234567u);
  check("concat2", d.o_concat2, 0x01234567u);
  // Wrapping arithmetic, masked to the ARCH width in the carrier.
  check("addw", d.o_addw, 0x12345678u);
  check("subw", d.o_subw, 0xf0123456u);
  check("mulw", d.o_mulw, 0xf7e2441du);
  // Non-widening shift, masked in the carrier.
  check("shl", d.o_shl, 0x12345678u);
  // Bitwise-not, masked in the carrier.
  check("not", d.o_not, 0xfedcba98u);
  // Wide truncation, masked in the carrier.
  check("trunc", d.o_trunc, 0x5678abcdu);
  // Plain add whose carry lands in bit 64.
  check("add_bit64", d.o_add_bit64, 0x00000001u);
  check("add_mid", d.o_add_mid, 0x80000000u);
  // Signed wrap: sext<96> must sign-extend into bits 64..95.
  check("saddw_hi", d.o_saddw_hi, 0xffffffffu);
  check("saddw_lo", d.o_saddw_lo, 0xfffffff4u);
  // 128-bit and 127-bit concat boundaries.
  check("c128", d.o_c128, 0x01234567u);
  check("c127", d.o_c127, 0x02468acfu);

  printf("%d pass / %d fail\n", passes, fails);
  return fails == 0 ? 0 : 1;
}
