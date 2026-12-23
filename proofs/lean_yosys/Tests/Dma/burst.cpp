// Reachability check for the physical gated-clock top. Sample before the edge.
#include "VAxiDmaTop.h"
#include <cstdint>
#include <cstdio>
#include <cstdlib>

static VAxiDmaTop d;
static void edge() {
    d.clk = 0; d.eval();
    d.clk = 1; d.eval();
}

static void write_reg(unsigned addr, unsigned value) {
    d.s_axil_aw_addr = addr;
    d.s_axil_w_data = value;
    d.s_axil_aw_valid = d.s_axil_w_valid = 1;
    for (int n = 0; n < 16; ++n) {
        edge();
        if (d.s_axil_b_valid) {
            d.s_axil_aw_valid = d.s_axil_w_valid = 0;
            edge();
            return;
        }
    }
    std::abort();
}

static uint32_t payload(unsigned n, unsigned i) {
    return 0xa5a50000u ^ (n << 8) ^ (0x9e3779b9u * i);
}

static void transfer(unsigned n) {
    d.rst = 1;
    d.m_axi_mm2s_r_valid = d.s_axis_s2mm_tvalid = d.m_axi_s2mm_b_valid = 0;
    d.m_axi_s2mm_aw_ready = d.m_axi_mm2s_ar_ready = 0;
    d.m_axis_mm2s_tready = d.m_axi_s2mm_w_ready = 0;
    d.s_axil_b_ready = 1;
    d.s_axil_w_strb = d.s_axis_s2mm_tkeep = 15;
    edge(); edge(); d.rst = 0; edge();
    write_reg(0, 1);
    write_reg(0x30, 1);
    write_reg(0x18, 0x1000);
    write_reg(0x48, 0x2000);
    write_reg(0x28, 4*n);
    write_reg(0x58, 4*n);

    bool ar = false, aw = false, b = false;
    unsigned r = 0, out = 0, in = 0, w = 0;
    for (unsigned k = 0; k < 2000; ++k) {
        auto check = [&](bool ok, const char* why) {
            if (!ok) {
                std::fprintf(stderr, "burst %u cycle %u: %s (R=%u out=%u in=%u W=%u)\n",
                             n, k, why, r, out, in, w);
                std::exit(1);
            }
        };
        d.m_axi_mm2s_ar_ready = k >= 3;
        d.m_axi_s2mm_aw_ready = k >= 7;
        d.m_axi_mm2s_r_valid = ar && r < n;
        d.m_axi_mm2s_r_data = payload(n,r);
        d.m_axi_mm2s_r_last = r+1 == n;
        d.s_axis_s2mm_tvalid = in < n;
        d.s_axis_s2mm_tdata = ~payload(n,in);
        d.s_axis_s2mm_tlast = in+1 == n;
        // Force full FIFOs, then exercise concurrent push/pop and wrap.
        d.m_axis_mm2s_tready = k >= 50 && k%5 != 1;
        d.m_axi_s2mm_w_ready = k >= 55 && k%3 != 2;
        d.m_axi_s2mm_b_valid = w == n && !b;
        d.clk = 0; d.eval();
        if (d.m_axi_mm2s_ar_valid && d.m_axi_mm2s_ar_ready) {
            check(!ar && d.m_axi_mm2s_ar_len+1u == n && d.m_axi_mm2s_ar_addr == 0x1000, "AR");
            ar = true;
        }
        if (d.m_axi_s2mm_aw_valid && d.m_axi_s2mm_aw_ready) {
            check(!aw && d.m_axi_s2mm_aw_len+1u == n && d.m_axi_s2mm_aw_addr == 0x2000, "AW");
            aw = true;
        }
        if (d.m_axis_mm2s_tvalid) {
            check(out < r && d.m_axis_mm2s_tdata == payload(n,out), "read payload");
            check(d.m_axis_mm2s_tlast == (out+1 == n) && d.m_axis_mm2s_tkeep == 15, "TLAST/KEEP");
            out += d.m_axis_mm2s_tready;
        }
        if (d.m_axi_s2mm_w_valid) {
            check(aw && w < in && d.m_axi_s2mm_w_data == ~payload(n,w), "write payload");
            check(d.m_axi_s2mm_w_last == (w+1 == n) && d.m_axi_s2mm_w_strb == 15, "WLAST/STRB");
            w += d.m_axi_s2mm_w_ready;
        }
        r += d.m_axi_mm2s_r_valid && d.m_axi_mm2s_r_ready;
        in += d.s_axis_s2mm_tvalid && d.s_axis_s2mm_tready;
        if (d.m_axi_s2mm_b_valid && d.m_axi_s2mm_b_ready) b = true;
        d.clk = 1; d.eval();
        if (out == n && b) {
            check(r == n && in == n && w == n, "conservation");
            return;
        }
    }
    std::fprintf(stderr, "timeout at %u beats (R=%u out=%u in=%u W=%u)\n", n,r,out,in,w);
    std::exit(1);
}

int main() {
    for (unsigned n = 1; n <= 256; ++n) transfer(n);
    std::puts("PASS: concurrent DMA bursts of 1 through 256 words with stalls");
}
