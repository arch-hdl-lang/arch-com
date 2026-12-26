// `alloc`/`free` mixed with `insert_tail`/`delete_head` on one linklist.
//
// A handle taken by `alloc` is not a list node. `length` and `empty` follow
// the list, `full` follows the shared pool, and `delete_head` is ready only
// when a node is linked. A reference queue and a set of allocated handles
// check every response. Requests are spaced so that no two ops change state
// at one clock edge: overlapping ops on this op set are a separate matter.

#include "VTaskQueue.h"
#include <cstdint>
#include <cstdio>
#include <deque>
#include <set>

#define DEPTH 8

static VTaskQueue dut;
static std::deque<unsigned> model;     // words on the list, oldest first
static std::set<unsigned> allocated;   // handles from alloc, not yet freed
static int fail = 0, allocs = 0, frees = 0, inserts = 0, deletes = 0;

static void flunk(const char* what, unsigned got) {
    if (++fail < 10) printf("  FAIL: %s (got %u)\n", what, got);
}

static void tick() {
    dut.clk = 0; dut.eval();
    dut.clk = 1; dut.eval();
    dut.clk = 0; dut.eval();
}

static void idle() {
    dut.alloc_req_valid = 0;
    dut.free_req_valid = 0;
    dut.insert_tail_req_valid = 0;
    dut.delete_head_req_valid = 0;
}

// Status before every request: the list and the pool are counted apart.
static void check_status() {
    dut.clk = 0; dut.eval();
    size_t used = model.size() + allocated.size();
    if (dut.length != model.size()) flunk("length is not the number of list nodes", dut.length);
    if (dut.empty != model.empty()) flunk("empty does not follow the list", dut.empty);
    if (dut.full != (used == DEPTH)) flunk("full does not follow the pool", dut.full);
    if (dut.delete_head_req_ready != !model.empty()) flunk("delete_head ready without a list node", dut.delete_head_req_ready);
    if (dut.alloc_req_ready != (used < DEPTH)) flunk("alloc ready does not follow the pool", dut.alloc_req_ready);
    if (dut.insert_tail_req_ready != (used < DEPTH)) flunk("insert_tail ready does not follow the pool", dut.insert_tail_req_ready);
}

static void do_alloc() {
    idle(); check_status();
    if (!dut.alloc_req_ready) return;
    dut.alloc_req_valid = 1; tick(); idle();
    unsigned h = dut.alloc_resp_handle;
    if (!dut.alloc_resp_valid) flunk("alloc did not respond", 0);
    if (!allocated.insert(h).second) flunk("alloc returned a handle that is still allocated", h);
    ++allocs;
}

static void do_free(unsigned h) {
    idle(); check_status();
    dut.free_req_valid = 1; dut.free_req_handle = h; tick(); idle();
    allocated.erase(h);
    ++frees;
}

static void do_insert(unsigned word) {
    idle(); check_status();
    if (!dut.insert_tail_req_ready) return;
    dut.insert_tail_req_valid = 1; dut.insert_tail_req_data = word; tick(); idle();
    model.push_back(word);
    tick();
    if (!dut.insert_tail_resp_valid) flunk("insert_tail did not respond", 0);
    if (allocated.count(dut.insert_tail_resp_handle)) flunk("insert_tail took an allocated handle", dut.insert_tail_resp_handle);
    ++inserts;
}

static void do_delete() {
    idle(); check_status();
    if (!dut.delete_head_req_ready) return;
    dut.delete_head_req_valid = 1; tick(); idle();
    tick();
    if (!dut.delete_head_resp_valid) flunk("delete_head did not respond", 0);
    if (model.empty() || model.front() != dut.delete_head_resp_data) flunk("delete_head returned the wrong word", dut.delete_head_resp_data);
    if (!model.empty()) model.pop_front();
    ++deletes;
}

int main() {
    idle();
    dut.read_data_req_valid = 0;
    dut.write_data_req_valid = 0;
    dut.rst = 1; tick(); tick(); dut.rst = 0;

    // A handle is allocated before the first insert: the insert is still the
    // first node, and the delete returns its word, not the allocated slot.
    do_alloc();
    do_insert(0x11);
    do_delete();
    // The list empties while a handle is allocated, then takes a new node.
    do_insert(0x22);
    do_delete();
    do_insert(0x33);
    do_insert(0x44);
    do_delete();
    do_delete();
    do_free(*allocated.begin());
    check_status();
    if (fail || deletes != 4) { printf("  FAIL: directed part, %d deletes\n", deletes); ++fail; }

    uint32_t x = 2463534242u;
    for (int c = 0; c < 20000; c++) {
        x ^= x << 13; x ^= x >> 17; x ^= x << 5;
        int bias = (c / 400) % 4;   // fill the pool, drain it, mostly alloc, mostly queue
        unsigned r = x & 15;
        unsigned pick = bias == 0 ? (r < 6 ? 0 : r < 12 ? 2 : r < 14 ? 1 : 3)
                      : bias == 1 ? (r < 2 ? 0 : r < 4 ? 2 : r < 10 ? 1 : 3)
                      : bias == 2 ? (r < 8 ? 0 : r < 13 ? 1 : r < 14 ? 2 : 3)
                      :             (r < 2 ? 0 : r < 3 ? 1 : r < 10 ? 2 : 3);
        if (pick == 0) do_alloc();
        else if (pick == 1) {
            if (!allocated.empty()) {
                auto it = allocated.begin();
                std::advance(it, (x >> 8) % allocated.size());
                do_free(*it);
            }
        } else if (pick == 2) do_insert((x >> 8) & 0xffffff);
        else do_delete();
    }
    printf("=== %d allocs, %d frees, %d inserts, %d deletes, %d fail ===\n", allocs, frees, inserts, deletes, fail);
    return fail == 0 && allocs > 1000 && frees > 1000 && inserts > 1000 && deletes > 1000 ? 0 : 1;
}
