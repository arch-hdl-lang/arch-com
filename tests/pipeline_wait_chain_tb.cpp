#include "VWaitChain.h"

// A and B overlap. B finishes while A is waiting. C must not overwrite B.
int main() {
    VWaitChain dut;
    auto edge = [&](unsigned input, bool ack, unsigned expected) {
        dut.in_valid = input != 0;
        dut.data_in = input;
        dut.ack = ack;
        dut.clk = 0;
        dut.eval();
        dut.clk = 1;
        dut.eval();
        dut.clk = 0;
        dut.eval();
        return bool(dut.out_valid) == (expected != 0) &&
               (!expected || dut.data_out == expected);
    };
    dut.permit = dut.grant = 1;
    dut.rst = 1;
    if (!edge(0, false, 0)) return 1;
    dut.rst = 0;
    if (!edge(11, false, 0)) return 2;
    if (!edge(22, false, 0)) return 3;
    if (!edge(0, false, 0)) return 4;
    if (!edge(33, false, 0)) return 5;
    if (!edge(0, false, 0)) return 6;
    if (!edge(0, true, 0)) return 7;
    if (!edge(0, true, 11)) return 8;
    if (!edge(0, true, 22)) return 9;
    if (!edge(0, true, 0)) return 10;
    if (!edge(0, true, 33)) return 11;
    for (int i = 0; i < 5; ++i)
        if (!edge(0, true, 0)) return 12;
    return 0;
}
