// `insert_after` with the handle of a node whose slot the caller has since
// returned with `free`. The bad request stops the run: `arch sim` aborts
// with an ARCH-ERROR and the SV fails `_auto_bound_insert_after`.

#include "VLinkChain.h"
#define DUT VLinkChain
#define HEAD(op, c) (void)(c)
#include "common.h"

int main() {
    reset();
    unsigned a = insert_tail(0x10, 0), b = insert_tail(0x11, 0);
    (void)a;
    dut.free_req_handle = b;
    dut.free_req_valid = 1;
    step();
    dut.free_req_valid = 0;
    step();
    printf("before: length %u\n", (unsigned)dut.length);
    fflush(stdout);
    dut.insert_after_req_data = 0x20;
    dut.insert_after_req_handle = b;
    dut.insert_after_req_valid = 1;
    step();
    dut.insert_after_req_valid = 0;
    for (int i = 0; i < 4; i++) step();
    printf("PASS\n");
    return 0;
}
