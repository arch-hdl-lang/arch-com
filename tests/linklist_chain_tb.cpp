// Reference-model testbench for the linklist ops that change a chain:
// insert_head, insert_tail, insert_after, delete_head and delete by handle,
// next to alloc and free on the same pool.
//
// The model keeps every chain as the list of its nodes, head first, each
// with its handle and its word. Against it the run checks
//   - the word of every delete_head,
//   - that a handle given out is not already a node or a held handle,
//   - the links themselves: `next` of a node that has a successor, and on a
//     doubly linked list `prev` of a node that has a predecessor,
//   - the cycle in which each response arrives, including the walk of a
//     singly linked `delete`,
//   - the status outputs, that one op at most is accepted per cycle, and
//     that insert_after waits while its chain has no node.
//
// The first part of the run sends one request at a time; the rest sends
// random requests on every op at once. A wrapper sets the macros below for
// another list; the default is LinkChain (tests/linklist_chain.arch).

#ifndef LC_HEADER
#define LC_HEADER "VLinkChain.h"
#define LC_DUT VLinkChain
#define LC_HEADS 1
#define LC_DOUBLY 0
#define LC_FAST 0
#endif
#include LC_HEADER
#include <cstdint>
#include <cstdio>
#include <set>
#include <vector>

static const unsigned POOL = 8;
static const long SPACED = 20000, CYCLES = 100000;

struct Node {
    unsigned h, w;
};
static std::vector<Node> chain[LC_HEADS];
static std::set<unsigned> held;
static LC_DUT dut;
static long cyc, fails;
static unsigned long n_alloc, n_free, n_ih, n_it, n_ia, n_dh, n_del, n_next, n_prev, n_walk, n_wait;

static uint32_t seed = 0x1291C0DEu;
static unsigned rnd() {
    seed ^= seed << 13;
    seed ^= seed >> 17;
    seed ^= seed << 5;
    return seed;
}

static void bad(const char* what, long got, long want) {
    if (fails++ < 20) printf("FAIL cycle %ld: %s is %ld, expected %ld\n", cyc, what, got, want);
}

static bool in_use(unsigned h) {
    if (held.count(h)) return true;
    for (auto& c : chain)
        for (auto& n : c)
            if (n.h == h) return true;
    return false;
}

static int find(unsigned c, unsigned h) {
    for (size_t i = 0; i < chain[c].size(); i++)
        if (chain[c][i].h == h) return (int)i;
    return -1;
}

// An accepted op whose response has not arrived.
struct Pending {
    bool on = false;
    long due = 0;      // the cycle after whose edge resp_valid is high
    unsigned c = 0;    // chain
    unsigned arg = 0;  // handle or word
    unsigned word = 0;
};
static Pending p_al, p_ih, p_it, p_ia, p_dh, p_del;

static void expect_resp(const char* name, Pending& p, bool valid) {
    bool want = p.on && p.due == cyc;
    if (valid != want) bad(name, valid, want);
}

int main() {
    dut.rst = 1;
    for (int i = 0; i < 3; i++) {
        dut.clk = 0;
        dut.eval();
        dut.clk = 1;
        dut.eval();
    }
    dut.rst = 0;

    for (cyc = 0; cyc < CYCLES; cyc++) {
        unsigned r = rnd(), q = rnd();
        bool a = (r & 7) == 0, f = ((r >> 3) & 3) == 0;
        bool ih = ((r >> 5) & 7) == 0, it = ((r >> 8) & 7) == 0, ia = ((r >> 11) & 7) == 0;
        bool dh = ((r >> 14) & 3) == 0, dl = ((r >> 16) & 7) == 0;
        bool nx = (r >> 19) & 1, pv = (r >> 20) & 1;
        if (cyc < SPACED) {
            // One request at a time, with idle cycles in between.
            unsigned pick = (r >> 21) % 21;
            a = pick == 0;
            f = pick == 1;
            ih = pick == 2;
            it = pick == 3;
            ia = pick == 4;
            dh = pick == 5;
            dl = pick == 6;
        }
        unsigned c_ih = q % LC_HEADS, c_it = (q >> 2) % LC_HEADS, c_ia = (q >> 4) % LC_HEADS;
        unsigned c_dh = (q >> 6) % LC_HEADS, c_dl = (q >> 8) % LC_HEADS;
        unsigned c_nx = (q >> 10) % LC_HEADS, c_pv = (q >> 12) % LC_HEADS;
        unsigned w_ih = (q >> 14) & 0xff, w_it = (q >> 22) & 0xff, w_ia = (r >> 24) & 0xff;

        // Handles are taken from the model: a held one for free, a node of
        // the chain for insert_after and delete, a node with a successor for
        // next and one with a predecessor for prev.
        unsigned h_f = 0, h_ia = 0, h_dl = 0, h_nx = 0, h_pv = 0, want_nx = 0, want_pv = 0;
        unsigned pick2 = rnd();
        if (held.empty()) f = false;
        else {
            auto p = held.begin();
            for (unsigned k = pick2 % held.size(); k; k--) ++p;
            h_f = *p;
        }
        // On an empty chain the request stays up and must wait.
        if (!chain[c_ia].empty()) h_ia = chain[c_ia][(pick2 >> 4) % chain[c_ia].size()].h;
        if (chain[c_dl].empty()) dl = false;
        else h_dl = chain[c_dl][(pick2 >> 8) % chain[c_dl].size()].h;
        if (chain[c_nx].size() < 2) nx = false;
        else {
            size_t i = (pick2 >> 12) % (chain[c_nx].size() - 1);
            h_nx = chain[c_nx][i].h;
            want_nx = chain[c_nx][i + 1].h;
        }
        if (!LC_DOUBLY || chain[c_pv].size() < 2) pv = false;
        else {
            size_t i = 1 + (pick2 >> 16) % (chain[c_pv].size() - 1);
            h_pv = chain[c_pv][i].h;
            want_pv = chain[c_pv][i - 1].h;
        }

        dut.alloc_req_valid = a;
        dut.free_req_valid = f;
        dut.free_req_handle = h_f;
        dut.insert_head_req_valid = ih;
        dut.insert_head_req_data = w_ih;
        dut.insert_tail_req_valid = it;
        dut.insert_tail_req_data = w_it;
        dut.insert_after_req_valid = ia;
        dut.insert_after_req_handle = h_ia;
        dut.insert_after_req_data = w_ia;
        dut.delete_head_req_valid = dh;
        dut.delete_req_valid = dl;
        dut.delete_req_handle = h_dl;
        dut.next_req_valid = nx;
        dut.next_req_handle = h_nx;
#if LC_DOUBLY
        dut.prev_req_valid = pv;
        dut.prev_req_handle = h_pv;
#endif
#if LC_HEADS > 1
        dut.insert_head_req_head_idx = c_ih;
        dut.insert_tail_req_head_idx = c_it;
        dut.insert_after_req_head_idx = c_ia;
        dut.delete_head_req_head_idx = c_dh;
        dut.delete_req_head_idx = c_dl;
#endif
        dut.clk = 0;
        dut.eval();

        // Status, before the edge. A two-cycle insert counts from its accept.
        unsigned nodes = 0;
        for (auto& c : chain) nodes += c.size();
        unsigned linking = p_ih.on + p_it.on + p_ia.on;
        unsigned taken = nodes + linking + held.size();
#if LC_HEADS == 1
        if (dut.length != nodes + linking) bad("length", dut.length, nodes + linking);
        if (dut.empty != (nodes + linking == 0)) bad("empty", dut.empty, nodes + linking == 0);
#endif
        if (dut.full != (taken == POOL)) bad("full", dut.full, taken == POOL);

        bool go_a = a && dut.alloc_req_ready, go_f = f && dut.free_req_ready;
        bool go_ih = ih && dut.insert_head_req_ready, go_it = it && dut.insert_tail_req_ready;
        bool go_ia = ia && dut.insert_after_req_ready, go_dh = dh && dut.delete_head_req_ready;
        bool go_dl = dl && dut.delete_req_ready;
        int accepts = go_a + go_f + go_ih + go_it + go_ia + go_dh + go_dl;
        if (accepts > 1) bad("ops accepted in one cycle", accepts, 1);
        bool flying = p_ih.on || p_it.on || p_ia.on || p_dh.on || p_del.on;
        if (accepts && flying) bad("an op accepted while one is in flight", accepts, 0);
        if ((go_a || go_ih || go_it || go_ia) && taken == POOL) bad("a slot taken from a full pool", 1, 0);
        if (go_dh && chain[c_dh].empty()) bad("delete_head accepted on an empty chain", 1, 0);
        if (go_ia && chain[c_ia].empty()) bad("insert_after accepted on an empty chain", 1, 0);
        if (ia && chain[c_ia].empty()) n_wait++;

        const long two = cyc + 1, head_op = LC_FAST ? cyc : cyc + 1;
        if (go_a) p_al = {true, cyc, 0, 0, 0};
        if (go_ih) p_ih = {true, head_op, c_ih, 0, w_ih};
        if (go_it) p_it = {true, head_op, c_it, 0, w_it};
        if (go_ia) p_ia = {true, two, c_ia, h_ia, w_ia};
        if (go_dh) p_dh = {true, head_op, c_dh, 0, chain[c_dh].empty() ? 0 : chain[c_dh][0].w};
        if (go_dl) {
            // A doubly linked node is unlinked through `prev`. A singly
            // linked one after a walk from the head: one more cycle for each
            // node between the head and the node before it.
            int pos = find(c_dl, h_dl);
            long walk = (LC_DOUBLY || pos < 2) ? 0 : pos - 1;
            p_del = {true, two + walk, c_dl, h_dl, 0};
            n_walk += walk;
        }

        dut.clk = 1;
        dut.eval();
        dut.clk = 0;
        dut.eval();

        // The read ops answer from the state before the edge.
        if (dut.next_resp_valid != nx) bad("next resp_valid", dut.next_resp_valid, nx);
        if (nx) {
            n_next++;
            if (dut.next_resp_handle != want_nx) bad("next", dut.next_resp_handle, want_nx);
        }
#if LC_DOUBLY
        if (dut.prev_resp_valid != pv) bad("prev resp_valid", dut.prev_resp_valid, pv);
        if (pv) {
            n_prev++;
            if (dut.prev_resp_handle != want_pv) bad("prev", dut.prev_resp_handle, want_pv);
        }
#endif

        expect_resp("alloc resp_valid", p_al, dut.alloc_resp_valid);
        expect_resp("insert_head resp_valid", p_ih, dut.insert_head_resp_valid);
        expect_resp("insert_tail resp_valid", p_it, dut.insert_tail_resp_valid);
        expect_resp("insert_after resp_valid", p_ia, dut.insert_after_resp_valid);
        expect_resp("delete_head resp_valid", p_dh, dut.delete_head_resp_valid);
        expect_resp("delete resp_valid", p_del, dut.delete_resp_valid);

        if (go_f) {
            held.erase(h_f);
            n_free++;
            printf("free %u\n", h_f);
        }
        if (dut.alloc_resp_valid) {
            unsigned h = dut.alloc_resp_handle;
            if (in_use(h)) bad("alloc gave a handle in use", h, -1);
            held.insert(h);
            n_alloc++;
            printf("alloc %u\n", h);
            p_al.on = false;
        }
        if (dut.insert_head_resp_valid) {
            unsigned h = dut.insert_head_resp_handle;
            if (in_use(h)) bad("insert_head gave a handle in use", h, -1);
            chain[p_ih.c].insert(chain[p_ih.c].begin(), {h, p_ih.word});
            n_ih++;
            printf("insert_head %u %u\n", p_ih.c, h);
            p_ih.on = false;
        }
        if (dut.insert_tail_resp_valid) {
            unsigned h = dut.insert_tail_resp_handle;
            if (in_use(h)) bad("insert_tail gave a handle in use", h, -1);
            chain[p_it.c].push_back({h, p_it.word});
            n_it++;
            printf("insert_tail %u %u\n", p_it.c, h);
            p_it.on = false;
        }
        if (dut.insert_after_resp_valid) {
            unsigned h = dut.insert_after_resp_handle;
            if (in_use(h)) bad("insert_after gave a handle in use", h, -1);
            int pos = find(p_ia.c, p_ia.arg);
            if (pos < 0) bad("insert_after: the model lost the node", p_ia.arg, -1);
            else chain[p_ia.c].insert(chain[p_ia.c].begin() + pos + 1, {h, p_ia.word});
            n_ia++;
            printf("insert_after %u %u %u\n", p_ia.c, p_ia.arg, h);
            p_ia.on = false;
        }
        if (dut.delete_head_resp_valid) {
            unsigned w = dut.delete_head_resp_data;
            if (w != p_dh.word) bad("delete_head word", w, p_dh.word);
            if (!chain[p_dh.c].empty()) chain[p_dh.c].erase(chain[p_dh.c].begin());
            n_dh++;
            printf("delete_head %u 0x%02x\n", p_dh.c, w);
            p_dh.on = false;
        }
        if (dut.delete_resp_valid) {
            int pos = find(p_del.c, p_del.arg);
            if (pos < 0) bad("delete: the model lost the node", p_del.arg, -1);
            else chain[p_del.c].erase(chain[p_del.c].begin() + pos);
            n_del++;
            printf("delete %u %u\n", p_del.c, p_del.arg);
            p_del.on = false;
        }
    }

    printf("accepted: alloc=%lu free=%lu insert_head=%lu insert_tail=%lu insert_after=%lu "
           "delete_head=%lu delete=%lu; checked next=%lu prev=%lu; cycles walked=%lu\n",
           n_alloc, n_free, n_ih, n_it, n_ia, n_dh, n_del, n_next, n_prev, n_walk);
    if (n_alloc < 1000 || n_ih < 1000 || n_it < 1000 || n_ia < 1000 || n_dh < 1000 || n_del < 1000 ||
        n_next < 5000 || (LC_DOUBLY && n_prev < 5000) || (!LC_DOUBLY && n_walk < 500) || n_wait < 200) {
        printf("FAIL: too few ops were exercised\n");
        return 1;
    }
    if (fails) {
        printf("FAIL %ld\n", fails);
        return 1;
    }
    printf("PASS\n");
    return 0;
}
