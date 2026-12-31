// Allocate one slot, write a known byte through the response-less `write_data`
// op, then read it back through the response-less `read_data` op (it exposes
// resp_data but no resp_valid). The design also declares response-less `next`
// and `prev` ops so their emitters are exercised; the point under test is that
// the generated model compiles and the write still lands.
#include "VWd.h"
#include <cstdio>
typedef VWd Dut;
static Dut dut;

static void step() { dut.clk = 1; dut.eval(); dut.clk = 0; dut.eval(); }
static void idle() {
  dut.alloc_req_valid = 0;
  dut.write_data_req_valid = 0;
  dut.read_data_req_valid = 0;
  dut.next_req_valid = 0;
  dut.prev_req_valid = 0;
}

int main() {
  dut.rst = 1; idle(); dut.clk = 0; dut.eval(); step(); step(); dut.rst = 0;

  idle(); dut.alloc_req_valid = 1; dut.clk = 0; dut.eval(); step();
  unsigned h = dut.alloc_resp_handle;

  idle(); dut.write_data_req_valid = 1; dut.write_data_req_handle = h;
  dut.write_data_req_data = 0xAB; dut.clk = 0; dut.eval(); step();

  idle(); dut.read_data_req_valid = 1; dut.read_data_req_handle = h;
  dut.clk = 0; dut.eval(); step();
  printf("readback 0x%02x\n", (unsigned)dut.read_data_resp_data);
  return 0;
}
