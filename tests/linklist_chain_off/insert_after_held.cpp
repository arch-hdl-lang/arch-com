// `insert_after` with a handle that is held through `alloc`, not a node. An
// insert after a node comes first and must go through. The bad request stops
// the run: `arch sim` aborts with an ARCH-ERROR and the SV fails
// `_auto_bound_insert_after`.

#include "VLinkChain.h"
#define DUT VLinkChain
#define HEAD(op, c) (void)(c)
#include "common.h"

int main() {
    reset();
    unsigned a = insert_tail(0x10, 0);
    unsigned held = alloc();
    dut.insert_after_req_data = 0x20;
    dut.insert_after_req_handle = a;
    dut.insert_after_req_valid = 1;
    step();
    dut.insert_after_req_valid = 0;
    step();
    step();
    printf("before: length %u\n", (unsigned)dut.length);
    fflush(stdout);
    dut.insert_after_req_handle = held;
    dut.insert_after_req_valid = 1;
    step();
    dut.insert_after_req_valid = 0;
    for (int i = 0; i < 4; i++) step();
    printf("PASS\n");
    return 0;
}
