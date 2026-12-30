// A doubly linked `delete` of a node that `delete` has already removed. The
// first delete must go through. The second stops the run: `arch sim` aborts
// with an ARCH-ERROR and the SV fails `_auto_bound_delete`.

#include "VLinkChainDoubly.h"
#define DUT VLinkChainDoubly
#define HEAD(op, c) (void)(c)
#include "common.h"

int main() {
    reset();
    unsigned a = insert_tail(0x10, 0), b = insert_tail(0x11, 0), c = insert_tail(0x12, 0);
    (void)a;
    (void)c;
    dut.delete_req_handle = b;
    dut.delete_req_valid = 1;
    step();
    dut.delete_req_valid = 0;
    step();
    step();
    printf("before: length %u\n", (unsigned)dut.length);
    fflush(stdout);
    dut.delete_req_valid = 1;
    step();
    dut.delete_req_valid = 0;
    for (int i = 0; i < 4; i++) step();
    printf("PASS\n");
    return 0;
}
