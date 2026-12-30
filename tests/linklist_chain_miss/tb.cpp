// A singly linked `delete` whose handle is not on the chain. The handle here
// is one held through `alloc`, so the walk reaches the tail without finding
// it: `arch sim` aborts with an ARCH-ERROR, and the SV fails
// `_auto_bound_delete`. With LC_ON_CHAIN the handle is a node and the run
// finishes. With the assertion off the hardware answers once and leaves the
// three nodes in place.

#include "VLinkChain.h"
#include <cstdio>

static VLinkChain dut;

static void step() {
    dut.clk = 0;
    dut.eval();
    dut.clk = 1;
    dut.eval();
    dut.clk = 0;
    dut.eval();
}

int main() {
    dut.rst = 1;
    step();
    step();
    dut.rst = 0;
    unsigned node[3], held = 0;
    for (int i = 0; i < 3; i++) {
        dut.insert_tail_req_valid = 1;
        dut.insert_tail_req_data = 0x40 + i;
        step();
        dut.insert_tail_req_valid = 0;
        step();
        node[i] = dut.insert_tail_resp_handle;
        step();
    }
    dut.alloc_req_valid = 1;
    step();
    dut.alloc_req_valid = 0;
    held = dut.alloc_resp_handle;
    step();
#ifdef LC_ON_CHAIN
    dut.delete_req_handle = node[2];
#else
    dut.delete_req_handle = held;
#endif
    (void)node;
    (void)held;
    dut.delete_req_valid = 1;
    step();
    dut.delete_req_valid = 0;
    int pulses = 0;
    for (int i = 0; i < 6; i++) {
        step();
        pulses += dut.delete_resp_valid;
    }
    printf("delete resp_valid pulses %d\n", pulses);
    printf("length %u\n", (unsigned)dut.length);
    printf("PASS\n");
    return 0;
}
