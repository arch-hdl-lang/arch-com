#pragma once
#include <array>
#include <cstdint>
#include <deque>
#include <random>

// Sample acceptance before each edge, then compare the previous edge's pop
// against the registered output. Run the same trace on both simulators.
template<class D, class In, class Out>
bool scoreboard(D& d, In& in, Out& out) {
    using Word = std::array<uint32_t, 4>;
    std::array<std::deque<Word>, 256> queues;
    std::mt19937 rng(1219);
    unsigned free = 16384;
    bool due = false;
    Word expected{};
    auto cycle = [&](bool push, unsigned src, bool pop, unsigned dst) {
        Word w{};
        if (rng() % 4) for (auto& limb : w) limb = rng();
        for (int i = 0; i < 4; ++i) in[i] = w[i];
        d.enqueue_valid = push;
        d.enqueue_queue_number = src;
        d.dequeue_valid = pop;
        d.dequeue_queue_number = dst;
        d.clk = 0;
        d.eval();
        if (d.free_count_out != free) return false;
        const bool releasing = pop && !queues[dst].empty();
        if (releasing && !d.enqueue_ready) return false;
        if (!free && !releasing && d.enqueue_ready) return false;
        if (bool(d.dequeue_ready) != !queues[dst].empty()) return false;
        // wait_init has already primed the allocator. Check readiness before
        // masking valid, so a throughput regression cannot hide as backpressure.
        if (free >= 4 && !d.enqueue_ready) return false;
        push &= d.enqueue_ready;
        pop &= d.dequeue_ready;
        d.clk = 1;
        d.eval();
        if (bool(d.dequeue_resp_valid) != due) return false;
        if (due) for (int i = 0; i < 4; ++i) if (expected[i] != out[i]) return false;
        due = pop;
        if (pop) {
            expected = queues[dst].front();
            queues[dst].pop_front();
            ++free;
        }
        if (push) {
            queues[src].push_back(w);
            --free;
        }
        return true;
    };
    // Exercise singleton replacement and every low-stock case through full.
    // A fill timeout makes a stuck independent enqueue a test failure.
    constexpr unsigned qn = 255;
    for (unsigned depth : {1u, 2u, 16380u, 16381u, 16382u, 16383u, 16384u}) {
        for (unsigned i = 0; queues[qn].size() < depth && i < 20000; ++i)
            if (!cycle(true, qn, false, qn)) return false;
        if (queues[qn].size() != depth) return false;
        for (unsigned i = 0; i < 32768; ++i)
            if (!cycle(true, qn, true, qn) || queues[qn].size() != depth) return false;
    }
    // Full with no pop or an empty source must reject the push. Move one
    // word to queue zero, then replace that singleton at the same address
    // every cycle. Each response must forward the previous pending word.
    if (free || !cycle(true, 0, false, qn) || !cycle(true, 0, true, 0)) return false;
    if (!cycle(true, 0, true, qn) || queues[0].size() != 1) return false;
    for (unsigned i = 0; i < 4096; ++i)
        if (!cycle(true, 0, true, 0) || free || queues[0].size() != 1) return false;
    // Alternate bypass hits and SRAM reads on consecutive responses.
    // An idle edge then drains the pending write before a singleton pop.
    for (unsigned i = 0; i < 128; ++i) {
        if (!cycle(true, qn, true, 0) || !cycle(true, 0, true, qn) || free) return false;
    }
    if (!cycle(false, 0, false, 0) || !cycle(true, 0, true, 0) || free) return false;
    if (!cycle(true, qn, true, 0) || free || !queues[0].empty()) return false;
    while (!queues[qn].empty()) if (!cycle(false, 0, true, qn)) return false;
    for (unsigned i = 0; i < 20000 && free; ++i)
        if (!cycle(true, i % 256, false, 0)) return false;
    if (free || !cycle(true, 0, true, 0)) return false;
    for (unsigned i = 0; i < 40000; ++i) {
        unsigned q = rng() % 256;
        unsigned dst = i % 3 ? q : rng() % 256;
        bool push = rng() % 4;
        if (!cycle(push, q, rng() % 4, dst)) return false;
    }
    for (unsigned q = 0; q < 256; ++q)
        while (!queues[q].empty()) if (!cycle(false, 0, true, q)) return false;
    return free == 16384 && cycle(false, 0, false, 0) && cycle(false, 0, false, 0);
}
