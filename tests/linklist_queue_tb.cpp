// Overlapping tail inserts and head deletes on the linklist queue.
//
// A reference queue takes each accepted insert and checks every delete
// response against its front. The directed part accepts an insert in the
// cycle a delete finishes, and a delete while the first node is still being
// linked. The random part mixes four traffic patterns.

#include "VLinkQueue.h"
#include <cstdint>
#include <cstdio>
#include <deque>

// Slots in the queue under test; another testbench may set it before including this file.
#ifndef QUEUE_DEPTH
#define QUEUE_DEPTH 4
#endif

static VLinkQueue dut;
static std::deque<unsigned> model;
static int fail = 0, inserts = 0, deletes = 0;

// One cycle: sample accepted requests, clock, then check the responses.
static void cycle(bool insert, unsigned word, bool remove) {
    dut.insert_tail_req_valid = insert;
    dut.insert_tail_req_data = word;
    dut.delete_head_req_valid = remove;
    dut.clk = 0;
    dut.eval();
    // Status is undefined until the first reset edge.
    if (!dut.rst && (dut.length != model.size() || dut.empty != model.empty() || dut.full != (model.size() == QUEUE_DEPTH))) {
        if (++fail < 10) printf("  FAIL: status length=%d empty=%d full=%d, expected %zu\n",
                                (int)dut.length, (int)dut.empty, (int)dut.full, model.size());
    }
    bool accepted = insert && dut.insert_tail_req_ready;
    dut.clk = 1;
    dut.eval();
    dut.clk = 0;
    dut.eval();
    if (dut.delete_head_resp_valid) {
        ++deletes;
        if (model.empty() || model.front() != dut.delete_head_resp_data) {
            if (++fail < 10) printf("  FAIL: delete returned 0x%02x\n", (unsigned)dut.delete_head_resp_data);
        }
        if (!model.empty()) model.pop_front();
    }
    if (accepted) {
        ++inserts;
        model.push_back(word);
    }
}

int main() {
    dut.rst = 1;
    cycle(false, 0, false);
    cycle(false, 0, false);
    dut.rst = 0;
    model.clear();

    // Insert B is accepted in the cycle the delete of A finishes.
    cycle(true, 0xA1, false);
    cycle(false, 0, false);
    cycle(false, 0, true);
    cycle(true, 0xB2, false);
    cycle(false, 0, false);
    cycle(false, 0, true);
    cycle(false, 0, false);
    cycle(false, 0, false);
    // A delete is accepted while the first node is still being linked.
    cycle(true, 0xC3, false);
    cycle(false, 0, true);
    cycle(false, 0, false);
    cycle(false, 0, false);
    if (!model.empty() || deletes != 3) {
        ++fail;
        printf("  FAIL: directed part left %zu words after %d deletes\n", model.size(), deletes);
    }

    uint32_t x = 12345;
    for (int c = 0; c < 20000; c++) {
        x ^= x << 13; x ^= x >> 17; x ^= x << 5;
        int mode = (c / 500) % 4;
        bool insert = mode == 0 ? (x & 1) : mode == 1 ? ((x & 7) != 0) : mode == 2 ? ((x & 7) == 0) : true;
        bool remove = mode == 0 ? ((x >> 1) & 1) : mode == 1 ? (((x >> 3) & 7) == 0)
                    : mode == 2 ? (((x >> 3) & 7) != 0) : true;
        cycle(insert, (x >> 8) & 0xff, remove);
    }
    printf("=== %d inserts, %d deletes, %d fail ===\n", inserts, deletes, fail);
    return fail == 0 && inserts > 1000 && deletes > 1000 ? 0 : 1;
}
