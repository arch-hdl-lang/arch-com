// A three-head queue has a two-bit `req_head_idx`, so index 3 names no head.
// The run inserts on head 2, then requests an insert on head 3. That request
// must stop the run: `arch sim` aborts with an out-of-bounds ARCH-ERROR, and
// Verilator `--assert` fails `_auto_bound_head.insert_tail`.
//
// Before the request, the index sits at 3 for a cycle with no request valid.
// That is not an error and the run must get past it.

#include "VLinkMultiQueue3.h"

#include <cstdio>

static VLinkMultiQueue3 dut;

static void step() {
    dut.clk = 0;
    dut.eval();
    dut.clk = 1;
    dut.eval();
    dut.clk = 0;
    dut.eval();
}

static void idle() {
    dut.insert_tail_req_valid = 0;
    dut.delete_head_req_valid = 0;
    step();
}

int main() {
    dut.rst = 1;
    idle();
    idle();
    dut.rst = 0;
    idle();

    dut.insert_tail_req_head_idx = 3;
    dut.delete_head_req_head_idx = 3;
    idle();

    dut.insert_tail_req_valid = 1;
    dut.insert_tail_req_head_idx = 2;
    dut.insert_tail_req_data = 0xAA;
    step();
    idle();
    printf("inserted on head 2: length=%d\n", (int)dut.length);
    fflush(stdout);

    dut.insert_tail_req_valid = 1;
    dut.insert_tail_req_head_idx = 3;
    dut.insert_tail_req_data = 0xBB;
    step();
    idle();
    printf("NOT STOPPED: length=%d\n", (int)dut.length);
    return 0;
}
