# Proving FIFO and arbiter correctness with Lean

Run from the ARCH repository root with Yosys and Lake on PATH. The
[Lean project](../proofs/lean_yosys/lean-toolchain) pins Lean 4.34.1.
The command builds its Lean dependencies automatically. With an installed
`arch` binary outside the checkout, pass
`--lean-project /path/to/arch-com/proofs/lean_yosys` from the matching revision.

Pass the source files needed to elaborate a design. If there are several
FIFOs or arbiters, the CLI lists their names. Use `--top` to select one.
Each proof covers the selected construct's generated RTL in isolation.
The trusted path includes ARCH code generation, Yosys, the SMT import and
Lean's native bit-vector proof evaluation. Replay prints theorem dependencies.

## Arbiters

```sh
cargo build --bin arch
target/debug/arch prove examples/bus_arbiter.arch
target/debug/arch prove examples/nic400/Nic400ArbiterPolicy.arch --out-dir qos-proof
target/debug/arch prove examples/nic400/BusAxi4.arch examples/nic400/Nic400SlavePort.arch \
  --top _arb_Nic400SlavePort_ar_lock
```

The [selection proof](../proofs/lean_yosys/Prove/Arbiter.lean.in) checks that
the ready vector is zero or one-hot, only requesters can win, and any nonempty
request mask produces a valid grant. The encoded winner must identify exactly
the asserted ready bit. On a new decision, the winner must have the smallest
cyclic distance from the scan start among all eligible lanes.

| Policy | Eligibility | Guarantee |
| --- | --- | --- |
| `priority` | Request asserted | Lowest index wins a new decision. A higher index can starve. |
| `round_robin` | Request asserted | Scan from lane zero after reset, then start after the last winner. Grant within N decisions. |
| `nic400_qos_pick` | Request asserted at the highest currently requested QoS | Pick the maximum unsigned four-bit QoS, rotating among ties. Grant within four cycles of continuous eligibility. |

The [NIC400 reference](../proofs/lean_yosys/Prove/Nic400Qos.lean.in) compares
each requesting lane's QoS directly, with lane zero in the low nibble of
`qos_packed`. It does not call the RTL hook. A persistent low-QoS request can
wait indefinitely behind higher-QoS traffic.

The [round-robin proof](../proofs/lean_yosys/Prove/RoundRobin.lean.in) starts
with a sampled reset followed by active cycles. It covers any later window
in which a lane stays eligible. Every missed decision strictly decreases
the distance to that lane. No other request needs to stay fixed. With N
lanes, N arbitration opportunities suffice. For standalone arbiters each
cycle is an opportunity.

For a [generated mutex arbiter](../proofs/lean_yosys/Prove/Lock.lean.in),
an owner that continues requesting without releasing keeps its grant.
A held cycle cannot increase a waiting lane's distance. The bound counts
new decisions and therefore requires enough releases or withdrawals.
For example, Nic400SlavePort has nine synthesized request lanes, so nine
new arbitration opportunities suffice. The proof does not establish that
the surrounding threads release their locks or that downstream AXI
transactions finish.

Supported arbiters have latency 1, a single valid/ready array of 2–64 lanes
sized by a literal or a parameter with a literal default, `clk`, `rst`,
`grant_valid` and `grant_requester`. The supported custom policy is
the four-lane NIC400 hook above. Non-power-of-two scans use SMT unsigned
remainder. Large instances can exhaust proof resources.

Recheck saved artifacts and run the arbiter regression suite with

```sh
(cd qos-proof && yosys -qs arbiter.ys)
(cd proofs/lean_yosys && lake env lean -s131072 ../../qos-proof/Arbiter.lean)
cargo test --test prove_cli arbiter -- --include-ignored --nocapture
```

The suite covers the standalone QoS policy and 18 generated NIC400 locks,
plus built-in priority and round-robin examples. Mutations must yield
concrete counterexamples for multiple grants, incorrect QoS, corrupted
grant history, reversed fixed priority, a stuck pointer and incorrect release.

## FIFOs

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

### What a successful FIFO proof means

ARCH type-checks the source and generates fresh SystemVerilog. Yosys maps the
memory to registers and exports the transition relation. The
[proof template](../proofs/lean_yosys/Prove/Fifo.lean.in) imports it with
`#yosys_import`. Lean uses `bv_decide` to prove reset to zero occupancy and
a transition law for every state satisfying the inductive invariant, every input and every
logical slot. The law checks the full/empty flags, ready/valid behavior,
stalled output stability, retained words and the position of a new word,
including simultaneous push and pop and pointer wraparound.

A run starts with a sampled reset followed by active cycles without further
reset. A transfer occurs when READY and VALID are both high at the relevant rising edge. The
[reusable history theorems](../proofs/lean_yosys/YosysLean/Fifo.lean)
then give, for every finite prefix of the run,

```text
accepted words = delivered words ++ words still in physical FIFO order
```

This equality includes duplicates and allows unlimited stalls. Only
`eventual_delivery` requires fairness. For a single clock, whenever `pop_valid` is high,
the sink must assert `pop_ready` in that cycle or some later cycle. Every fixed accepted
prefix then becomes a prefix of the delivered history, even with continuing
arrivals. There is no latency bound.

### Dual-clock FIFOs

```sh
target/debug/arch prove examples/nic400/Nic400ArCdcFifo.arch
for fifo in examples/nic400/*CdcFifo.arch; do
  target/debug/arch prove "$fifo" || exit 1
done
```

Two distinct clock domains on `wr_clk` and `rd_clk`, in that order, select
the dual-clock proof. Yosys `clk2fflogic` retains both clock levels. Each
step may see a write edge, a read edge, both, or neither. A rising edge
samples the data and handshakes from the preceding state. The proof makes
no frequency or phase assumptions. A common sampled reset clears both
pointers and both stages of each synchronizer. The memory may start arbitrary.

The [crossing proof](../proofs/lean_yosys/Prove/Async.lean.in) checks
that a binary pointer advances exactly on the corresponding handshake and
that exactly one source Gray bit changes per advance, including wraparound.
It checks both synchronizer stages against their destination clock. A slow
receiver can skip source values. Its synchronized pointer may change by
multiple bits between samples.

The invariant orders the modular pointer distances as follows.

```text
read-side occupancy estimate ≤ physical occupancy ≤ write-side occupancy estimate ≤ capacity
```

Each first-stage estimate lies between the corresponding second stage and
physical occupancy. This allows empty to persist after a write and full to
persist after a read. It prevents reads from an empty FIFO and writes to a
full FIFO while preserving the same ordered history theorem.

The [delivery proof](../proofs/lean_yosys/Prove/AsyncProgress.lean.in)
assumes recurring read edges and, whenever data is valid, a current or
future rising read edge with `pop_ready` asserted. Ready pulses between
edges do not count. Two read edges suffice to make a waiting word visible
if it has not already been consumed. Delivery covers already accepted words
even if the write clock stops. Safety requires neither fairness assumption.

### FIFO scope and replay

The backend accepts latency-zero blocking FIFOs with a single `clk` or the
clock pair above, standard `rst`, `push_*` and `pop_*` ports, a UInt type
parameter, literal power-of-two depth 2–256 and width 2–1024. It rejects
LIFOs and OVERFLOW parameters. Large models can exhaust Lean resources.
A timeout or failed tool exits unsuccessfully.

The proof uses ideal digital edges and sampled reset polarity. Single-clock
designs use Yosys `async2sync`. The dual-clock model assumes coherent
sampling and does not address metastability, glitches, physical Gray-bus
skew or reset recovery/removal timing. Physical CDC sign-off is separate.

Use a new output directory to inspect the generated artifacts. By default
they are temporary. To replay after editing the generated RTL, run both
Yosys and Lean so the SMT model reflects the edit.

```sh
target/debug/arch prove tests/axi_dma/Mm2sFifo.arch --width 33 --out-dir fifo-proof
(cd fifo-proof && yosys -qs fifo.ys)
(cd proofs/lean_yosys && lake env lean -s131072 ../../fifo-proof/Fifo.lean)
```

Run the single-clock regressions, all seven NIC400 CDC FIFOs and the
active-high reset example in `examples/async_fifo.arch` with one command.
The negative tests require concrete Lean counterexamples for inverted data,
a bypassed synchronizer stage and a wrong clock.

```sh
cargo test --test prove_cli -- --include-ignored --nocapture
```
