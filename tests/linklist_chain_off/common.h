// Shared by the testbenches in this directory. Each defines DUT and HEAD and
// includes its model header first, then makes one request with a handle
// that is not on the chain; a line starting "before" is printed just ahead
// of it.
#include <cstdio>

static DUT dut;

static void step() {
    dut.clk = 0;
    dut.eval();
    dut.clk = 1;
    dut.eval();
    dut.clk = 0;
    dut.eval();
}

static unsigned insert_tail(unsigned word, unsigned chain) {
    dut.insert_tail_req_valid = 1;
    dut.insert_tail_req_data = word;
    HEAD(insert_tail, chain);
    step();
    dut.insert_tail_req_valid = 0;
    step();
    unsigned h = dut.insert_tail_resp_handle;
    step();
    return h;
}

static unsigned alloc() {
    dut.alloc_req_valid = 1;
    step();
    dut.alloc_req_valid = 0;
    unsigned h = dut.alloc_resp_handle;
    step();
    return h;
}

static void delete_head(unsigned chain) {
    dut.delete_head_req_valid = 1;
    HEAD(delete_head, chain);
    step();
    dut.delete_head_req_valid = 0;
    step();
    step();
}

static void reset() {
    dut.rst = 1;
    step();
    step();
    dut.rst = 0;
}

