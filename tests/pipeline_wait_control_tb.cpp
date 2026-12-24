#include "VWaitControl.h"

int main() {
    VWaitControl dut;
    auto edge = [&](unsigned input, unsigned expected) {
        dut.in_valid = input != 0;
        dut.data_in = input;
        dut.clk = 0;
        dut.eval();
        dut.clk = 1;
        dut.eval();
        dut.clk = 0;
        dut.eval();
        return bool(dut.out_valid) == (expected != 0) &&
               (!expected || dut.data_out == expected);
    };
    dut.rst = 1;
    dut.kill_a = dut.kill_b = dut.kill_c = 0;
    dut.hold_input = dut.pause = dut.permit = dut.ack = 0;
    dut.out_ready = 1;
    if (!edge(0, 0)) return 1;
    dut.rst = 0;
    if (!edge(11, 0) || !edge(22, 0)) return 2;
    // Cancel busy Buffer while Capture holds 22. A late permit cannot revive 11.
    dut.kill_b = dut.pause = 1;
    if (!edge(0, 0)) return 3;
    dut.kill_b = dut.pause = 0;
    dut.permit = 1;
    if (!edge(33, 0) || !edge(0, 0)) return 4;
    // Cancel busy Commit, then let 33 retire after output backpressure.
    dut.kill_c = 1;
    if (!edge(0, 0)) return 5;
    dut.kill_c = 0;
    dut.ack = 1;
    if (!edge(0, 33)) return 6;
    dut.out_ready = 0;
    if (!edge(0, 33)) return 7;
    dut.out_ready = 1;
    if (!edge(0, 0) || !edge(0, 0)) return 8;
    return 0;
}
