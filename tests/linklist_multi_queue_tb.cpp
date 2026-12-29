// Overlapping tail inserts and head deletes on a two-head linklist.
//
// One reference queue per head takes each accepted insert and checks every
// delete response against the front of the queue its request named. The
// directed part repeats the overlaps that lost words: an insert linking in
// the cycle a delete on the same head finishes, an insert accepted in the
// cycle the last node of its head is deleted, and requests on two heads that
// move the free count on one edge. The random part mixes four traffic
// patterns on both heads.

#include "VLinkMultiQueue.h"
#include <cstdint>
#include <cstdio>
#include <deque>

static const unsigned DEPTH = 8;

static VLinkMultiQueue dut;
static std::deque<unsigned> model[2];
static int fail = 0, inserts = 0, deletes = 0, accepted_deletes = 0;
static int pending = -1;  // head of the delete whose response is due

// One cycle: sample accepted requests, clock, then check the responses.
static void cycle(bool insert, unsigned ihead, unsigned word, bool remove, unsigned dhead) {
    dut.insert_tail_req_valid = insert;
    dut.insert_tail_req_head_idx = ihead;
    dut.insert_tail_req_data = word;
    dut.delete_head_req_valid = remove;
    dut.delete_head_req_head_idx = dhead;
    dut.clk = 0;
    dut.eval();
    size_t total = model[0].size() + model[1].size();
    // Status is undefined until the first reset edge.
    if (!dut.rst && (dut.length != total || dut.empty != (total == 0) || dut.full != (total == DEPTH))) {
        if (++fail < 10) printf("  FAIL: status length=%d empty=%d full=%d, expected %zu\n",
                                (int)dut.length, (int)dut.empty, (int)dut.full, total);
    }
    bool ins_ok = insert && dut.insert_tail_req_ready;
    bool del_ok = remove && dut.delete_head_req_ready;
    dut.clk = 1;
    dut.eval();
    dut.clk = 0;
    dut.eval();
    if (dut.delete_head_resp_valid) {
        ++deletes;
        if (pending < 0) {
            if (++fail < 10) printf("  FAIL: delete response with no request\n");
        } else {
            std::deque<unsigned> &q = model[pending];
            if (q.empty() || q.front() != dut.delete_head_resp_data) {
                if (++fail < 10) printf("  FAIL: head %d delete returned 0x%02x, expected %s0x%02x\n", pending,
                                        (unsigned)dut.delete_head_resp_data, q.empty() ? "nothing " : "",
                                        q.empty() ? 0 : q.front());
            }
            if (!q.empty()) q.pop_front();
        }
        pending = -1;
    } else if (pending >= 0) {
        if (++fail < 10) printf("  FAIL: head %d delete got no response\n", pending);
        pending = -1;
    }
    if (del_ok) {
        ++accepted_deletes;
        pending = (int)dhead;
    }
    if (ins_ok) {
        ++inserts;
        model[ihead].push_back(word);
    }
}

static void idle(int n) {
    for (int i = 0; i < n; i++) cycle(false, 0, 0, false, 0);
}

// Delete from each head until both reference queues are empty.
static void drain(const char *what) {
    for (int i = 0; i < 64 && !(model[0].empty() && model[1].empty()); i++) {
        unsigned h = model[0].empty() ? 1 : 0;
        cycle(false, 0, 0, true, h);
    }
    idle(2);
    if (!model[0].empty() || !model[1].empty()) {
        ++fail;
        printf("  FAIL: %s left %zu and %zu words\n", what, model[0].size(), model[1].size());
    }
}

int main() {
    dut.rst = 1;
    idle(2);
    dut.rst = 0;

    // An insert on head 0 links in the cycle a delete on head 0 finishes.
    cycle(true, 0, 0x10, false, 0);
    idle(3);
    cycle(true, 0, 0x11, true, 0);
    idle(3);
    drain("insert linking with a delete finishing");

    // An insert is accepted in the cycle the last node of its head is deleted.
    cycle(true, 0, 0x20, false, 0);
    idle(3);
    cycle(false, 0, 0, true, 0);
    cycle(true, 0, 0x21, false, 0);
    idle(3);
    drain("insert accepted with the last delete finishing");

    // A delete on head 1 finishes in the cycle an insert on head 0 is accepted.
    cycle(true, 0, 0x30, false, 0);
    idle(3);
    cycle(true, 1, 0x40, false, 0);
    idle(3);
    cycle(false, 0, 0, true, 1);
    cycle(true, 0, 0x31, false, 0);
    idle(3);
    for (int i = 0; i < 8; i++) cycle(true, i & 1, 0x50 + i, false, 0), idle(1);
    drain("requests on two heads");

    uint32_t x = 12345;
    for (int c = 0; c < 20000; c++) {
        x ^= x << 13; x ^= x >> 17; x ^= x << 5;
        int mode = (c / 500) % 4;
        bool insert = mode == 0 ? (x & 1) : mode == 1 ? ((x & 7) != 0) : mode == 2 ? ((x & 7) == 0) : true;
        bool remove = mode == 0 ? ((x >> 1) & 1) : mode == 1 ? (((x >> 3) & 7) == 0)
                    : mode == 2 ? (((x >> 3) & 7) != 0) : true;
        cycle(insert, (x >> 16) & 1, (x >> 8) & 0xff, remove, (x >> 17) & 1);
    }
    idle(2);
    drain("random part");
    // Every slot must be usable again.
    for (unsigned i = 0; i < DEPTH; i++) cycle(true, i & 1, 0x80 + i, false, 0), idle(1);
    if (!dut.full || model[0].size() + model[1].size() != DEPTH) {
        ++fail;
        printf("  FAIL: pool did not refill to %u words\n", DEPTH);
    }
    drain("refill");
    printf("=== %d inserts, %d deletes of %d accepted, %d fail ===\n", inserts, deletes, accepted_deletes, fail);
    return fail == 0 && inserts > 1000 && deletes > 1000 && deletes == accepted_deletes ? 0 : 1;
}
