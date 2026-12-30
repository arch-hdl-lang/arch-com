// Random overlapping requests on a linklist with alloc, free, insert_head,
// insert_tail and delete_head. Built with -DLINK_HEADS=2 it drives the
// two-head list in linklist_ops_heads.arch, with a head index on each chain op.
//
// A reference model follows every accepted request: a deque per chain
// and a set for the handles taken with alloc. It checks each delete response
// against the front of the deque, that no slot is handed out while it is
// still in use, and the status outputs. The run prints every response, so
// the output of `arch sim` and of Verilator on the emitted SV can be compared
// line for line.

#ifndef LINK_HEADS
#define LINK_HEADS 1
#endif
#if LINK_HEADS == 3
#include "VLinkOpsHeads3.h"
typedef VLinkOpsHeads3 Dut;
#elif LINK_HEADS > 1
#include "VLinkOpsHeads.h"
typedef VLinkOpsHeads Dut;
#elif defined(LINK_TOP)
#include "VLinkOpsTop.h"
typedef VLinkOpsTop Dut;
#else
#include "VLinkOps.h"
typedef VLinkOps Dut;
#endif
#include <cstdint>
#include <cstdio>
#include <deque>
#include <set>
#include <vector>

#define POOL 8

static Dut dut;
static std::deque<unsigned> chains[LINK_HEADS];       // words, head first
static std::deque<unsigned> chain_slots_of[LINK_HEADS];  // their handles, head first
static std::set<unsigned> held;                       // handles taken with alloc
static std::set<unsigned> linked;                     // handles of nodes on a chain
static int fail = 0, accepted[5] = {0, 0, 0, 0, 0}, overlap = 0;
static uint32_t lfsr = 0x1234567u;

static unsigned rnd() {
    lfsr ^= lfsr << 13;
    lfsr ^= lfsr >> 17;
    lfsr ^= lfsr << 5;
    return lfsr;
}

static void bad(const char* what, unsigned v) {
    if (++fail < 12) printf("  FAIL: %s (%u)\n", what, v);
}

// Whether the new node goes to the head, for the insert in flight.
static int pending = 0;  // 0 none, 1 head, 2 tail
static unsigned pending_word = 0, pending_chain = 0, deleting_chain = 0;

// `ci` and `cd` pick the chain of the insert and of the delete.
static void cycle(bool a, bool f, unsigned fh, bool ih, bool it, unsigned w, bool d,
                  unsigned ci = 0, unsigned cd = 0) {
#if LINK_HEADS > 1
    dut.insert_head_req_head_idx = ci;
    dut.insert_tail_req_head_idx = ci;
    dut.delete_head_req_head_idx = cd;
#endif
    dut.alloc_req_valid = a;
    dut.free_req_valid = f;
    dut.free_req_handle = fh;
    dut.insert_head_req_valid = ih;
    dut.insert_head_req_data = w;
    dut.insert_tail_req_valid = it;
    dut.insert_tail_req_data = w;
    dut.delete_head_req_valid = d;
    dut.clk = 0;
    dut.eval();
    if (!dut.rst) {
        // A node counts from the cycle its insert is accepted, and until
        // the cycle its delete finishes.
        unsigned nodes = linked.size() + (pending ? 1 : 0);
#if LINK_HEADS == 1
        // One chain: `length` and `empty` are the chain's.
        if (dut.length != nodes) bad("length", dut.length);
        if (dut.empty != (nodes == 0)) bad("empty", dut.empty);
#endif
        if (dut.full != (nodes + held.size() == POOL)) bad("full", dut.full);
    }
    bool go_a = a && dut.alloc_req_ready;
    bool go_f = f && dut.free_req_ready;
    bool go_ih = ih && dut.insert_head_req_ready;
    bool go_it = it && dut.insert_tail_req_ready;
    bool go_d = d && dut.delete_head_req_ready;
    int n = go_a + go_f + go_ih + go_it + go_d;
    if (n > 1) bad("two requests accepted in one cycle", n);
    if (a + f + ih + it + d > 1) ++overlap;
    dut.clk = 1;
    dut.eval();
    dut.clk = 0;
    dut.eval();

    if (dut.alloc_resp_valid) {
        unsigned h = dut.alloc_resp_handle;
        printf("alloc %u\n", h);
        if (held.count(h) || linked.count(h)) bad("alloc returned a slot in use", h);
        held.insert(h);
    }
    if (dut.insert_head_resp_valid || dut.insert_tail_resp_valid) {
        bool head = dut.insert_head_resp_valid;
        unsigned h = head ? dut.insert_head_resp_handle : dut.insert_tail_resp_handle;
        printf("%s %u\n", head ? "insert_head" : "insert_tail", h);
        if (pending != (head ? 1 : 2)) bad("insert response with no insert in flight", h);
        if (held.count(h) || linked.count(h)) bad("insert returned a slot in use", h);
        linked.insert(h);
        if (head) {
            chains[pending_chain].push_front(pending_word);
            chain_slots_of[pending_chain].push_front(h);
        } else {
            chains[pending_chain].push_back(pending_word);
            chain_slots_of[pending_chain].push_back(h);
        }
        pending = 0;
    }
    if (dut.delete_head_resp_valid) {
        unsigned got = dut.delete_head_resp_data;
        printf("delete_head 0x%02x\n", got);
        std::deque<unsigned>& chain = chains[deleting_chain];
        if (chain.empty()) {
            bad("delete response on an empty chain", got);
        } else {
            if (chain.front() != got) bad("delete returned the wrong word", got);
            chain.pop_front();
            linked.erase(chain_slots_of[deleting_chain].front());
            chain_slots_of[deleting_chain].pop_front();
        }
    }
    if (go_a) ++accepted[0];
    if (go_f) {
        ++accepted[1];
        held.erase(fh);
    }
    if (go_ih || go_it) {
        ++accepted[go_ih ? 2 : 3];
        pending = go_ih ? 1 : 2;
        pending_word = w;
        pending_chain = ci;
    }
    if (go_d) {
        ++accepted[4];
        deleting_chain = cd;
    }
}

int main() {
    dut.rst = 1;
    cycle(0, 0, 0, 0, 0, 0, 0);
    cycle(0, 0, 0, 0, 0, 0, 0);
    dut.rst = 0;

    // Directed: the case from the report, alloc and insert_tail together.
    cycle(1, 0, 0, 0, 1, 0x55, 0);
    for (int i = 0; i < 4; i++) cycle(0, 0, 0, 0, 1, 0x55, 0);
    for (int i = 0; i < 4; i++) cycle(0, 0, 0, 0, 0, 0, 0);

    // Random: four traffic mixes, each request with its own rate.
    for (int phase = 0; phase < 4; phase++) {
        static const unsigned rate[4][5] = {
            {2, 2, 2, 2, 2}, {1, 3, 1, 1, 3}, {3, 1, 3, 3, 1}, {4, 4, 4, 4, 4}};
        for (int i = 0; i < 20000; i++) {
            unsigned r = rnd();
            bool a = (r & 7) < rate[phase][0];
            // Free only a handle the model holds; a caller owns what it frees.
            unsigned fh = 0;
            bool f = ((r >> 3) & 7) < rate[phase][1] && !held.empty();
            if (f) {
                auto it = held.begin();
                std::advance(it, (r >> 20) % held.size());
                fh = *it;
            }
            bool ih = ((r >> 6) & 7) < rate[phase][2];
            bool it2 = ((r >> 9) & 7) < rate[phase][3];
            bool d = ((r >> 12) & 7) < rate[phase][4];
            cycle(a, f, fh, ih, it2, (r >> 24) & 0xff, d, (r >> 15) % LINK_HEADS,
                  (r >> 17) % LINK_HEADS);
        }
    }
    for (int i = 0; i < 4; i++) cycle(0, 0, 0, 0, 0, 0, 0);

    printf("accepted: alloc=%d free=%d insert_head=%d insert_tail=%d delete_head=%d, cycles with overlapping requests=%d\n",
           accepted[0], accepted[1], accepted[2], accepted[3], accepted[4], overlap);
    for (int k = 0; k < 5; k++)
        if (accepted[k] < 1000) bad("too few requests of one kind accepted", k);
    if (overlap < 10000) bad("too few overlapping requests", overlap);
    printf(fail ? "FAIL: %d\n" : "PASS\n", fail);
    return fail ? 1 : 0;
}
