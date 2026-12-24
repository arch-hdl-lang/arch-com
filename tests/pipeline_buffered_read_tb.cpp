#include "VBufferedRead.h"

// Defer the colliding write until the read has dispatched. The pending
// response must retain the old value while the next read sees the new one.
int main() {
    VBufferedRead dut;
    auto edge = [&]() {
        dut.clk = 1;
        dut.eval();
        dut.clk = 0;
        dut.eval();
    };
    dut.clk = 0;
    dut.rst = 1;
    dut.addr_in = dut.wr_addr = 3;
    dut.ctrl_permit = dut.ctrl_issue_ready = 1;
    dut.ctrl_mem_valid = dut.wr_en = 0;
    dut.wr_data = 0;
    dut.eval();
    edge();
    dut.rst = 0;
    int retired = 0;
    for (int i = 0; i < 14; ++i) {
        dut.ctrl_mem_valid = i >= 5;
        dut.wr_en = i <= 2;
        dut.wr_data = i == 0 ? 0x1234 : 0x5678;
        dut.eval();
        if (i <= 2 && dut.wr_ready != (i != 1)) return 1;
        if (i <= 2 && dut.accept != (i != 2)) return 2;
        if (dut.valid) {
            if (dut.data_out != (retired ? 0x5678 : 0x1234)) return 3;
            ++retired;
        }
        edge();
    }
    return retired == 3 ? 0 : 4;
}
