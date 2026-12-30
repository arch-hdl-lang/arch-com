// A doubly linked `delete` on chain 0 of a node of chain 2, on a list with
// one-cycle head and tail ops. A delete of a node on its own chain comes
// first and must go through. The bad request stops the run: `arch sim`
// aborts with an ARCH-ERROR and the SV fails `_auto_bound_delete`.

#include "VLinkChainDoublyHeads.h"
#define DUT VLinkChainDoublyHeads
#define HEAD(op, c) dut.op##_req_head_idx = (c)
#include "common.h"

int main() {
    reset();
    unsigned a = insert_tail(0x10, 0), b = insert_tail(0x11, 2), c = insert_tail(0x12, 2);
    (void)a;
    dut.delete_req_handle = c;
    HEAD(delete, 2);
    dut.delete_req_valid = 1;
    step();
    dut.delete_req_valid = 0;
    step();
    step();
    printf("before: full %u\n", (unsigned)dut.full);
    fflush(stdout);
    dut.delete_req_handle = b;
    HEAD(delete, 0);
    dut.delete_req_valid = 1;
    step();
    dut.delete_req_valid = 0;
    for (int i = 0; i < 4; i++) step();
    printf("PASS\n");
    return 0;
}
