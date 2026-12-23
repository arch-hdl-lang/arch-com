# Proving FIFO correctness with Lean

Run from the ARCH repository root with Yosys and Lake on PATH. The
[Lean project](../proofs/lean_yosys/lean-toolchain) pins Lean 4.34.1.
The command builds its Lean dependencies automatically. With an installed
`arch` binary outside the checkout, pass
`--lean-project /path/to/arch-com/proofs/lean_yosys` from the matching revision.

```sh
cargo build --bin arch
target/debug/arch prove tests/axi_dma/Mm2sFifo.arch --width 33
target/debug/arch prove tests/axi_dma/S2mmFifo.arch
target/debug/arch prove examples/nic400/IncrHwdataFifo.arch
```

Each command proves one FIFO declaration in isolation. Use `--top NAME` to
select among multiple FIFOs. Width defaults to the declared type. The DMA
read instance in [AxiDmaTop](../tests/axi_dma/AxiDmaTop.arch) overrides it
to carry the 32-bit word and RLAST together. The other examples use 32 bits.
All three have depth 16. The CLI does not infer parent overrides or verify
the surrounding logic. See the separate [DMA](../proofs/lean_yosys/Tests/Dma/README.md)
and [NIC400](../proofs/lean_yosys/README.md#nic400-control-assertions) system proofs.

## What a successful proof means

ARCH type-checks the source and generates fresh SystemVerilog. Yosys maps the
memory to registers and exports the transition relation. The
[proof template](../proofs/lean_yosys/Prove/Fifo.lean.in) imports it with
`#yosys_import`. Lean uses `bv_decide` to prove reset to zero occupancy and
a transition law for every state with legal occupancy, every input and every
logical slot. The law checks the full/empty flags, ready/valid behavior,
stalled output stability, retained words and the position of a new word,
including simultaneous push and pop and pointer wraparound.

A run starts with a sampled reset followed by active cycles without further
reset. A transfer occurs when READY and VALID are both high. The
[reusable history theorems](../proofs/lean_yosys/YosysLean/Fifo.lean)
then give, for every finite prefix of the run,

```text
accepted words = delivered words ++ words still in physical FIFO order
```

This equality includes duplicates and allows unlimited stalls. Only
`eventual_delivery` requires fairness. Whenever `pop_valid` is high, the sink
must assert `pop_ready` in that cycle or some later cycle. Every fixed accepted
prefix then becomes a prefix of the delivered history, even with continuing
arrivals. There is no latency bound.

## Scope and replay

The initial backend accepts single-clock, latency-zero, blocking FIFO declarations
with standard `clk`, `rst`, `push_*` and `pop_*` ports, a UInt type parameter,
literal power-of-two depth 2–256 and width 2–1024. It rejects LIFOs,
OVERFLOW parameters and dual-clock FIFOs. Large models can exhaust Lean
resources. A timeout or failed tool exits unsuccessfully.

The proof uses ideal clock steps and sampled reset polarity. Yosys
`async2sync` models the active-low asynchronous reset of the NIC400 AHB FIFO.
Analog reset timing, metastability and CDC behavior are outside this model.
The trusted path includes ARCH code generation, Yosys, the SMT import and
Lean's native bit-vector proof evaluation. Replay prints theorem dependencies.

Use a new output directory to inspect the generated artifacts. By default
they are temporary. To replay after editing the generated RTL, run both
Yosys and Lean so the SMT model reflects the edit.

```sh
target/debug/arch prove tests/axi_dma/Mm2sFifo.arch --width 33 --out-dir fifo-proof
(cd fifo-proof && yosys -qs fifo.ys)
(cd proofs/lean_yosys && lake env lean -s131072 ../../fifo-proof/Fifo.lean)
```

Run the three configurations, unsupported-input tests and inverted-write
mutation with one command. The mutation must yield a concrete counterexample.

```sh
cargo test --test prove_cli -- --include-ignored --nocapture
```
