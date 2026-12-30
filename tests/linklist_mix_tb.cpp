// Reference-model testbench for insert_head, insert_tail and delete_head at
// either latency, on lists that declare nothing else. LM_IH, LM_IT and LM_DH
// are the three latencies (LM_IH 0: the list has no insert_head). The model
// is one deque of words per chain; the run checks every deleted word, the
// cycle of every response, the status outputs, and that one op at most is
// accepted per cycle. The default is LinkMixFast (tests/linklist_mix_fast.arch).

#ifndef LM_HEADER
#define LM_HEADER "VLinkMixFast.h"
#define LM_DUT VLinkMixFast
#define LM_HEADS 1
#define LM_IH 1
#define LM_IT 1
#define LM_DH 1
#endif
#include LM_HEADER
#include <cstdint>
#include <cstdio>
#include <deque>
#include <set>

static const unsigned POOL = 8;
static std::deque<unsigned> chain[LM_HEADS];
static std::set<unsigned> used;
static LM_DUT dut;
static long cyc, fails;
static unsigned long n_ih, n_it, n_dh, n_both;

static uint32_t seed = 0x51A7E5u;
static unsigned rnd() {
    seed ^= seed << 13;
    seed ^= seed >> 17;
    seed ^= seed << 5;
    return seed;
}

static void bad(const char* what, long got, long want) {
    if (fails++ < 20) printf("FAIL cycle %ld: %s is %ld, expected %ld\n", cyc, what, got, want);
}

struct Pending {
    bool on = false;
    long due = 0;
    unsigned c = 0, word = 0;
};
static Pending p_ih, p_it, p_dh;

int main() {
    dut.rst = 1;
    for (int i = 0; i < 3; i++) {
        dut.clk = 0;
        dut.eval();
        dut.clk = 1;
        dut.eval();
    }
    dut.rst = 0;
    for (cyc = 0; cyc < 60000; cyc++) {
        unsigned r = rnd(), q = rnd();
        // Long stretches that fill the pool, then stretches that drain it.
        bool filling = (cyc / 400) % 2 == 0;
        bool ih = LM_IH && ((r & 7) < (filling ? 3u : 1u));
        bool it = ((r >> 3) & 7) < (filling ? 3u : 1u);
        bool dh = ((r >> 6) & 7) < (filling ? 2u : 5u);
        unsigned c_ih = q % LM_HEADS, c_it = (q >> 2) % LM_HEADS, c_dh = (q >> 4) % LM_HEADS;
        unsigned w_ih = (q >> 8) & 0xff, w_it = (q >> 16) & 0xff;
#if LM_IH
        dut.insert_head_req_valid = ih;
        dut.insert_head_req_data = w_ih;
#endif
        dut.insert_tail_req_valid = it;
        dut.insert_tail_req_data = w_it;
        dut.delete_head_req_valid = dh;
#if LM_HEADS > 1
#if LM_IH
        dut.insert_head_req_head_idx = c_ih;
#endif
        dut.insert_tail_req_head_idx = c_it;
        dut.delete_head_req_head_idx = c_dh;
#endif
        dut.clk = 0;
        dut.eval();

        unsigned nodes = 0;
        for (auto& c : chain) nodes += c.size();
        unsigned linking = p_ih.on + p_it.on;
        if (dut.length != nodes + linking) bad("length", dut.length, nodes + linking);
        if (dut.empty != (nodes + linking == 0)) bad("empty", dut.empty, nodes + linking == 0);
        if (dut.full != (nodes + linking == POOL)) bad("full", dut.full, nodes + linking == POOL);

        bool go_ih = false;
#if LM_IH
        go_ih = ih && dut.insert_head_req_ready;
#endif
        bool go_it = it && dut.insert_tail_req_ready, go_dh = dh && dut.delete_head_req_ready;
        if (go_ih + go_it + go_dh > 1) bad("ops accepted in one cycle", go_ih + go_it + go_dh, 1);
        if ((go_ih || go_it || go_dh) && (p_ih.on || p_it.on || p_dh.on))
            bad("an op accepted while one is in flight", 1, 0);
        if ((go_ih || go_it) && nodes + linking == POOL) bad("insert accepted on a full pool", 1, 0);
        if (go_dh && chain[c_dh].empty()) bad("delete_head accepted on an empty chain", 1, 0);
        // With nothing in flight, the op declared first that can run is ready.
        if (!(p_ih.on || p_it.on || p_dh.on)) {
            bool room = nodes < POOL;
            bool want_ih = ih && room, want_it = it && room && !want_ih;
            bool want_dh = dh && !chain[c_dh].empty() && !want_ih && !(it && room);
            if (go_ih != want_ih) bad("insert_head accepted", go_ih, want_ih);
            if (go_it != want_it) bad("insert_tail accepted", go_it, want_it);
            if (go_dh != want_dh) bad("delete_head accepted", go_dh, want_dh);
        }
        if (go_ih && go_it) n_both++;

        if (go_ih) p_ih = {true, cyc + LM_IH - 1, c_ih, w_ih};
        if (go_it) p_it = {true, cyc + LM_IT - 1, c_it, w_it};
        if (go_dh) p_dh = {true, cyc + LM_DH - 1, c_dh, chain[c_dh].empty() ? 0 : chain[c_dh].front()};

        dut.clk = 1;
        dut.eval();
        dut.clk = 0;
        dut.eval();

#if LM_IH
        if ((bool)dut.insert_head_resp_valid != (p_ih.on && p_ih.due == cyc))
            bad("insert_head resp_valid", dut.insert_head_resp_valid, p_ih.on && p_ih.due == cyc);
        if (dut.insert_head_resp_valid) {
            unsigned h = dut.insert_head_resp_handle;
            if (!used.insert(h).second) bad("insert_head gave a handle in use", h, -1);
            chain[p_ih.c].push_front(p_ih.word | (h << 8));
            n_ih++;
            printf("insert_head %u %u\n", p_ih.c, h);
            p_ih.on = false;
        }
#endif
        if ((bool)dut.insert_tail_resp_valid != (p_it.on && p_it.due == cyc))
            bad("insert_tail resp_valid", dut.insert_tail_resp_valid, p_it.on && p_it.due == cyc);
        if (dut.insert_tail_resp_valid) {
            unsigned h = dut.insert_tail_resp_handle;
            if (!used.insert(h).second) bad("insert_tail gave a handle in use", h, -1);
            chain[p_it.c].push_back(p_it.word | (h << 8));
            n_it++;
            printf("insert_tail %u %u\n", p_it.c, h);
            p_it.on = false;
        }
        if ((bool)dut.delete_head_resp_valid != (p_dh.on && p_dh.due == cyc))
            bad("delete_head resp_valid", dut.delete_head_resp_valid, p_dh.on && p_dh.due == cyc);
        if (dut.delete_head_resp_valid) {
            unsigned w = dut.delete_head_resp_data;
            if (chain[p_dh.c].empty()) bad("delete_head on an empty model chain", w, -1);
            else {
                unsigned node = chain[p_dh.c].front();
                if (w != (node & 0xff)) bad("delete_head word", w, node & 0xff);
                used.erase(node >> 8);
                chain[p_dh.c].pop_front();
            }
            n_dh++;
            printf("delete_head %u 0x%02x\n", p_dh.c, w);
            p_dh.on = false;
        }
    }
    printf("accepted: insert_head=%lu insert_tail=%lu delete_head=%lu\n", n_ih, n_it, n_dh);
    if ((LM_IH && n_ih < 2000) || n_it < 2000 || n_dh < 4000) {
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
