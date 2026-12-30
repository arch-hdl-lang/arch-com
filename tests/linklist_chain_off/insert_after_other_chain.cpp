// `insert_after` on chain 0 with a handle that is a node of chain 1. An
// insert after that node on its own chain comes first and must go through.
// The bad request stops the run: `arch sim` aborts with an ARCH-ERROR and
// the SV fails `_auto_bound_insert_after`.

#include "VLinkChainHeads.h"
#define DUT VLinkChainHeads
#define HEAD(op, c) dut.op##_req_head_idx = (c)
#include "common.h"

int main() {
    reset();
    unsigned a = insert_tail(0x10, 0), b = insert_tail(0x11, 1);
    (void)a;
    dut.insert_after_req_data = 0x20;
    dut.insert_after_req_handle = b;
    HEAD(insert_after, 1);
    dut.insert_after_req_valid = 1;
    step();
    dut.insert_after_req_valid = 0;
    step();
    step();
    printf("before: full %u\n", (unsigned)dut.full);
    fflush(stdout);
    HEAD(insert_after, 0);
    dut.insert_after_req_valid = 1;
    step();
    dut.insert_after_req_valid = 0;
    for (int i = 0; i < 4; i++) step();
    printf("PASS\n");
    return 0;
}
