// Random requests on every op of the doubly linked example list at once,
// with handles picked at random, so `free` and `insert_after` also name
// slots that are not theirs to name. There is no reference model: the run
// prints a signature of every output, and the signatures from `arch sim` and
// from Verilator on the emitted SV must be the same. `next`, `prev` and the
// status outputs are part of it, so a link written differently by the two
// backends shows up.

#include "VSchedList.h"
#include <cstdint>
#include <cstdio>
static VSchedList dut;
static uint32_t x = 0xC0FFEEu;
static unsigned rnd() { x ^= x << 13; x ^= x >> 17; x ^= x << 5; return x; }
int main() {
    dut.rst = 1;
    for (int i = 0; i < 3; i++) { dut.clk = 0; dut.eval(); dut.clk = 1; dut.eval(); }
    dut.rst = 0;
    unsigned long long sig = 0; int acc = 0;
    for (int i = 0; i < 60000; i++) {
        unsigned r = rnd(), q = rnd();
        dut.alloc_req_valid = (r & 3) == 0;
        dut.free_req_valid = ((r >> 2) & 7) == 0; dut.free_req_handle = (q >> 0) & 15;
        dut.insert_head_req_valid = ((r >> 5) & 3) == 0; dut.insert_head_req_data = q;
        dut.insert_tail_req_valid = ((r >> 7) & 3) == 0; dut.insert_tail_req_data = ~q;
        dut.insert_after_req_valid = ((r >> 9) & 3) == 0; dut.insert_after_req_handle = (q >> 4) & 15; dut.insert_after_req_data = q * 3;
        dut.delete_head_req_valid = ((r >> 11) & 1) == 0;
        dut.next_req_valid = (r >> 13) & 1; dut.next_req_handle = (q >> 8) & 15;
        dut.prev_req_valid = (r >> 14) & 1; dut.prev_req_handle = (q >> 12) & 15;
        dut.clk = 0; dut.eval();
        unsigned rdy = dut.alloc_req_ready | dut.free_req_ready << 1 | dut.insert_head_req_ready << 2 | dut.insert_tail_req_ready << 3 | dut.insert_after_req_ready << 4 | dut.delete_head_req_ready << 5;
        acc += __builtin_popcount(rdy & (dut.alloc_req_valid | dut.free_req_valid << 1 | dut.insert_head_req_valid << 2 | dut.insert_tail_req_valid << 3 | dut.insert_after_req_valid << 4 | dut.delete_head_req_valid << 5));
        dut.clk = 1; dut.eval(); dut.clk = 0; dut.eval();
        unsigned long long o = rdy;
        o = o * 131 + dut.empty + 2 * dut.full + 4 * dut.length;
        o = o * 131 + (dut.alloc_resp_valid ? 1 + dut.alloc_resp_handle : 0);
        o = o * 131 + (dut.insert_head_resp_valid ? 1 + dut.insert_head_resp_handle : 0);
        o = o * 131 + (dut.insert_tail_resp_valid ? 1 + dut.insert_tail_resp_handle : 0);
        o = o * 131 + (dut.insert_after_resp_valid ? 1 + dut.insert_after_resp_handle : 0);
        o = o * 131 + (dut.delete_head_resp_valid ? 1 + (unsigned long long)dut.delete_head_resp_data : 0);
        o = o * 131 + (dut.next_resp_valid ? 1 + dut.next_resp_handle : 0);
        o = o * 131 + (dut.prev_resp_valid ? 1 + dut.prev_resp_handle : 0);
        sig = sig * 1000003ULL + o;
        if (i % 50 == 49) printf("sig %d %016llx accepted=%d\n", i, sig, acc);
    }
    // The two-cycle ops share the cycles, so about four in ten are accepts.
    if (acc < 20000) {
        printf("FAIL: only %d requests accepted\n", acc);
        return 1;
    }
    printf("PASS\n");
    return 0;
}
