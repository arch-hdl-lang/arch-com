// A doubly linked `delete` with a handle that is held through `alloc`, not a
// node. A delete of a node comes first and must go through. The bad request
// stops the run: `arch sim` aborts with an ARCH-ERROR and the SV fails
// `_auto_bound_delete`.

#include "VLinkChainDoubly.h"
#define DUT VLinkChainDoubly
#define HEAD(op, c) (void)(c)
#include "common.h"

int main() {
    reset();
    unsigned a = insert_tail(0x10, 0), b = insert_tail(0x11, 0);
    unsigned held = alloc();
    (void)a;
    dut.delete_req_handle = b;
    dut.delete_req_valid = 1;
    step();
    dut.delete_req_valid = 0;
    step();
    step();
    printf("before: length %u\n", (unsigned)dut.length);
    fflush(stdout);
    dut.delete_req_handle = held;
    dut.delete_req_valid = 1;
    step();
    dut.delete_req_valid = 0;
    for (int i = 0; i < 4; i++) step();
    printf("PASS\n");
    return 0;
}
