// Random requests on every op of a singly linked list at once, with handles
// picked at random, so `free`, `delete`, `read_data`, `write_data` and `next`
// also name slots that are not theirs to name. There is no reference model:
// the run prints a signature of every output, and the signatures from
// `arch sim` and from Verilator on the emitted SV must be the same.

#include "VLinkOpsAll.h"
#include <cstdint>
#include <cstdio>
static VLinkOpsAll dut;
static uint32_t x = 0xBADC0DEu;
static unsigned rnd() { x ^= x << 13; x ^= x >> 17; x ^= x << 5; return x; }
int main() {
    dut.rst = 1;
    for (int i = 0; i < 3; i++) { dut.clk = 0; dut.eval(); dut.clk = 1; dut.eval(); }
    dut.rst = 0;
    unsigned long long sig = 0; int acc = 0;
    for (int i = 0; i < 60000; i++) {
        unsigned r = rnd(), q = rnd();
        dut.alloc_req_valid = (r & 3) == 0;
        dut.free_req_valid = ((r >> 2) & 7) == 0; dut.free_req_handle = q & 7;
        dut.insert_tail_req_valid = ((r >> 5) & 1) == 0; dut.insert_tail_req_data = q;
        dut.delete_head_req_valid = ((r >> 7) & 1) == 0;
        dut.delete_req_valid = ((r >> 9) & 7) == 0; dut.delete_req_handle = (q >> 3) & 7;
        dut.read_data_req_valid = (r >> 12) & 1; dut.read_data_req_handle = (q >> 6) & 7;
        dut.write_data_req_valid = ((r >> 13) & 3) == 0; dut.write_data_req_handle = (q >> 9) & 7; dut.write_data_req_data = ~q;
        dut.next_req_valid = (r >> 15) & 1; dut.next_req_handle = (q >> 12) & 7;
        dut.clk = 0; dut.eval();
        unsigned rdy = dut.alloc_req_ready | dut.free_req_ready << 1 | dut.insert_tail_req_ready << 2 | dut.delete_head_req_ready << 3 | dut.delete_req_ready << 4;
        acc += __builtin_popcount(rdy & (dut.alloc_req_valid | dut.free_req_valid << 1 | dut.insert_tail_req_valid << 2 | dut.delete_head_req_valid << 3 | dut.delete_req_valid << 4));
        dut.clk = 1; dut.eval(); dut.clk = 0; dut.eval();
        unsigned long long o = rdy;
        o = o * 131 + dut.empty + 2 * dut.full + 4 * dut.length;
        o = o * 131 + (dut.alloc_resp_valid ? 1 + dut.alloc_resp_handle : 0);
        o = o * 131 + (dut.insert_tail_resp_valid ? 1 + dut.insert_tail_resp_handle : 0);
        o = o * 131 + (dut.delete_head_resp_valid ? 1 + (unsigned long long)dut.delete_head_resp_data : 0);
        o = o * 131 + (dut.read_data_resp_valid ? 1 + (unsigned long long)dut.read_data_resp_data : 0);
        o = o * 131 + dut.write_data_resp_valid + 2 * dut.delete_resp_valid;
        o = o * 131 + (dut.next_resp_valid ? 1 + dut.next_resp_handle : 0);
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
