// Overlapping head inserts and head deletes on a linklist used as a stack.
//
// The reference stack takes each insert in the cycle its request is accepted
// and each delete in the cycle its request is accepted. When both are
// accepted in one cycle the delete goes first: it returns the word that was
// on top before that cycle. Every delete response is checked against the
// word the reference stack gave at the request. The directed part repeats
// the overlaps that returned a wrong word or lost one: a delete accepted in
// the cycle an insert links, both ops accepted in one cycle, and an insert
// accepted in the cycle a delete finishes. The random part mixes four
// traffic patterns.

#include "VLinkStack.h"
#include <cstdint>
#include <cstdio>
#include <vector>

static const unsigned DEPTH = 8;

static VLinkStack dut;
static std::vector<unsigned> model;
static int fail = 0, inserts = 0, deletes = 0, accepted_deletes = 0;
static int pending = -1;  // word the delete in flight must return

// One cycle: sample accepted requests, clock, then check the response.
static void cycle(bool insert, unsigned word, bool remove) {
    dut.insert_head_req_valid = insert;
    dut.insert_head_req_data = word;
    dut.delete_head_req_valid = remove;
    dut.clk = 0;
    dut.eval();
    // A slot goes back to the pool when its delete finishes.
    size_t used = model.size() + (pending >= 0 ? 1 : 0);
    // Status is undefined until the first reset edge.
    if (!dut.rst && (dut.length != used || dut.empty != (used == 0) || dut.full != (used == DEPTH))) {
        if (++fail < 10) printf("  FAIL: status length=%d empty=%d full=%d, expected %zu\n",
                                (int)dut.length, (int)dut.empty, (int)dut.full, used);
    }
    bool ins_ok = insert && dut.insert_head_req_ready;
    bool del_ok = remove && dut.delete_head_req_ready;
    dut.clk = 1;
    dut.eval();
    dut.clk = 0;
    dut.eval();
    if (dut.delete_head_resp_valid) {
        ++deletes;
        if (pending < 0) {
            if (++fail < 10) printf("  FAIL: delete response with no request\n");
        } else if ((unsigned)pending != dut.delete_head_resp_data) {
            if (++fail < 10) printf("  FAIL: delete returned 0x%02x, expected 0x%02x\n",
                                    (unsigned)dut.delete_head_resp_data, (unsigned)pending);
        }
        pending = -1;
    } else if (pending >= 0) {
        if (++fail < 10) printf("  FAIL: delete got no response\n");
        pending = -1;
    }
    if (del_ok) {
        ++accepted_deletes;
        if (model.empty()) {
            if (++fail < 10) printf("  FAIL: delete accepted on an empty stack\n");
            pending = 0x100;
        } else {
            pending = (int)model.back();
            model.pop_back();
        }
    }
    if (ins_ok) {
        ++inserts;
        model.push_back(word);
    }
}

static void idle(int n) {
    for (int i = 0; i < n; i++) cycle(false, 0, false);
}

static void drain(const char *what) {
    for (int i = 0; i < 64 && !model.empty(); i++) cycle(false, 0, true);
    idle(2);
    if (!model.empty() || !dut.empty) {
        ++fail;
        printf("  FAIL: %s left %zu words, empty=%d\n", what, model.size(), (int)dut.empty);
    }
}

int main() {
    dut.rst = 1;
    idle(2);
    dut.rst = 0;

    // A delete is accepted in the cycle an insert links its node.
    cycle(true, 0x10, false);
    idle(3);
    cycle(true, 0x11, false);
    cycle(false, 0, true);
    idle(3);
    drain("delete accepted with an insert linking");

    // The same on an empty stack: the only word is the one being linked.
    cycle(true, 0x18, false);
    cycle(false, 0, true);
    idle(3);
    drain("delete accepted with the first insert linking");

    // Both ops accepted in one cycle: they finish together.
    cycle(true, 0x20, false);
    idle(3);
    cycle(true, 0x21, false);
    idle(3);
    cycle(true, 0x22, true);
    idle(3);
    drain("both accepted in one cycle");

    // An insert is accepted in the cycle a delete finishes.
    cycle(true, 0x30, false);
    idle(3);
    cycle(true, 0x31, false);
    idle(3);
    cycle(false, 0, true);
    cycle(true, 0x32, false);
    idle(3);
    drain("insert accepted with a delete finishing");

    uint32_t x = 12345;
    for (int c = 0; c < 20000; c++) {
        x ^= x << 13; x ^= x >> 17; x ^= x << 5;
        int mode = (c / 500) % 4;
        bool insert = mode == 0 ? (x & 1) : mode == 1 ? ((x & 7) != 0) : mode == 2 ? ((x & 7) == 0) : true;
        bool remove = mode == 0 ? ((x >> 1) & 1) : mode == 1 ? (((x >> 3) & 7) == 0)
                    : mode == 2 ? (((x >> 3) & 7) != 0) : true;
        cycle(insert, (x >> 8) & 0xff, remove);
    }
    idle(2);
    drain("random part");
    // Every slot must be usable again.
    for (unsigned i = 0; i < DEPTH; i++) cycle(true, 0x80 + i, false), idle(1);
    if (!dut.full || model.size() != DEPTH) {
        ++fail;
        printf("  FAIL: pool did not refill to %u words\n", DEPTH);
    }
    drain("refill");
    printf("=== %d inserts, %d deletes of %d accepted, %d fail ===\n", inserts, deletes, accepted_deletes, fail);
    return fail == 0 && inserts > 1000 && deletes > 1000 && deletes == accepted_deletes ? 0 : 1;
}
