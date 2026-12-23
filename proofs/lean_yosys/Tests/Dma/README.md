# AXI DMA data paths

From the repository root, with Yosys and the pinned Lean toolchain installed, run

```sh
./proofs/lean_yosys/Tests/Dma/replay.sh
```

Replay reads the checked-in SystemVerilog directly.
It uses neither the ARCH compiler nor an external SMT solver. All generated
files and the mutated RTL live in a temporary directory.

## End-to-end proof on AxiDmaTop

Run `./proofs/lean_yosys/Tests/Dma/paths.sh` for the top alone. Append
`--verilator` to either script to also run the clocked burst test. The
default replay needs Lean and Yosys. The optional test needs Verilator,
Make and a C++ compiler.

[Top-level RTL](../../../../tests/axi_dma/AxiDmaTop.sv) is flattened with
both actual 16-entry FIFOs. [top.ys](top.ys) checks that the interface
clock directly feeds both FIFO instances before flattening. It lowers
memories to registers and uses the sampled synchronous model with
`async2sync`. [PathQuery.lean](PathQuery.lean) emits a QF_BV induction
obligation. [Path.lean](Path.lean) imports and proves it and exposes the
same definitions through Lean kernel conversion. No FIFO or channel
correctness is postulated. [Trace.lean](Trace.lean) derives the following
results for every finite prefix of a run starting with one sampled reset
and continuing without reset. Start a new history after each reset.

| Path | Accepted input | Delivered output | Compared payload |
| --- | --- | --- | --- |
| MM2S (`w = false`) | AXI R | AXI stream | 32 data bits and RLAST mapped to TLAST |
| S2MM (`w = true`) | AXI stream | AXI W | 32 data bits, full write strobes |

- `ordered_payloads` proves **input history = output history ++ FIFO contents**.
  The FIFO list reads concrete memory slots from the read pointer, modulo 16.
  The one-step proof covers simultaneous transfers, empty, full and wrap.
  `conservation` gives the corresponding natural-number counts. `drained`
  gives exact sequence equality whenever the queue is empty.
- `stall_stability` preserves VALID, output data and the final-beat marker
  throughout backpressure. No eventual READY assumption is used. A permanent
  stall can leave words pending indefinitely.
- `transactions` accounts for AR through accepted RLAST, AW through accepted
  WLAST and WLAST through accepted B. The sum of accepted AWLEN + 1 values
  equals the number of accepted W beats plus the remaining write count.
  `cycle_balance` checks WLAST on precisely the final accepted word.
  `read_transactions` counts the read packets at the stream output, in the
  queue and still awaiting RLAST.
- `read_lengths` additionally assumes an AXI responder that consumes one
  outstanding read credit per accepted beat and marks the final credit
  with RLAST. It equates total requested read words to delivered words,
  buffered words and remaining credits. The early-RLAST test below explains
  why this assumption is needed.

The proof permits all AXI lengths (1–256 words per burst) and unbounded
numbers of transfers. It checks the full-word DMA. S2MM uses the programmed
length for WLAST, ignores input TLAST/TKEEP and drives all four strobes.
Use full input words and frame the stream according to the programmed
lengths. No claim covers partial writes, memory beyond the AXI interface,
response error handling, correctness of descriptor programming or unconditional
progress. MM2S controller DONE can precede draining the stream FIFO.

### RTL regressions

The read FIFO now stores RLAST with each word. Both FIFOs use the interface
clock so idle controllers cannot freeze a pending handshake. Controller
clock enables include reset and active scatter-gather processing. S2MM can
issue AW as soon as data is available. Waiting for all 17 beats of a
17-beat write before draining a 16-entry FIFO caused a permanent stall.

The formal clock model checks the enable equations and assumes ideal
sampled clock edges. It does not model physical clock-gate timing.
[burst.cpp](burst.cpp) exercises the actual gates with both channels
running together at each length from 1 through 256, delaying output READY
and then applying intermittent stalls. The replay also requires Lean to
reject inverted FIFO data, a wrong read pointer, waiting for the entire
write burst and premature WLAST in temporary RTL copies.

## Eventual delivery under fairness

[Delivery.lean](Delivery.lean) proves liveness over the same infinite
`Run` from reset as the safety proofs. Each fairness clause asks an
external pin to be asserted at some cycle at or after the triggering
cycle. There is **no cycle bound**. These clauses allow arbitrarily long
finite stalls and idle sources between transfers. The DMA's own readiness,
state changes and handshakes are proved from the RTL.

| Theorem | Required environment |
| --- | --- |
| `read_beat` | Whenever stream output VALID is high, TREADY eventually goes high. |
| `read_burst`, `read_start` | `ReadFair` adds eventual ARREADY for an offered address and eventual RVALID whenever waiting for read data. `ReadContract` requires correct beat counts and RLAST. |
| `write_burst`, `write_start` | `WriteFair` requires eventual AWREADY in the address phase, eventual WREADY for offered data, eventual stream TVALID when waiting for or sending data with an empty FIFO, and eventual BVALID while waiting for B. |
| `write_beat`, `write_acknowledged` | In addition to `WriteFair`, `Scheduled` requires a future write start when the controller is idle with buffered words. |

Starts are sampled at the idle channel controller after the simple/SG mux.
The burst theorems begin at accepted AXI addresses. Neither assumes future
starts. The per-word write guarantee needs the separate scheduling premise
because the FIFO can accept stream words before any write command exists.

The proof first shows that any finite accepted prefix eventually appears
at the output, even under sustained traffic. Each word then has a later
handshake with the same payload and the same preceding history. This
distinguishes repeated values. For reads the comparison includes TLAST.
Controller DONE follows accepted RLAST and may precede stream delivery.
For writes `write_acknowledged` follows the word through its burst's
first WLAST, the B handshake and DONE. A response does not imply a
successful memory update.

The progress proof uses decreasing read credits and the RTL's remaining
write count. For an empty write FIFO it waits for source data. For a
blocked read it uses stream progress to make room. There is no assumption
that a FIFO eventually empties or that a transfer eventually completes.
Two extra mutations check that replay rejects losing an AR offer when the
start pulse ends and permanently refusing a write response.

## MM2S controller checks

The CLI's `model` command imports the default Yosys state sort. Replay appends
[Mm2s.lean.in](Mm2s.lean.in) to this generated source. The tactic discovers
definitions in the Design namespace so Yosys wire numbering can change.
The proofs use the RTL encoding WAITR = 2.

- Synchronous reset returns the channel to idle. Starting in idle captures
  address and length. ARLEN is the 8-bit count minus one, including wrap to
  255 for a zero input. Address and length hold while AR is blocked.
- AR acceptance enters WAITR. In WAITR, FIFO readiness gates AXI acceptance.
  Data remains stable during stalls provided the responder holds VALID and data.
- On every sample the R and FIFO push handshakes coincide, with equal payloads.
  Induction on arbitrary lists of samples gives equality of the two ordered
  payload histories, including repeated values. Use active samples to exclude
  transfers discarded by a system reset.
- DONE at the next sample is equivalent to an accepted RLAST with reset inactive.

## Boundary tests

The CLI's `query` and `prove` commands use the bit-vector state export.
The trace in [early.inputs](early.inputs) resets the DMA, requests four beats,
accepts AR, then offers RLAST on the first beat with the FIFO ready.
[early.goal](early.goal) negates the predicted ARLEN, handshakes and completion
as a conjunction. Lean proves that query UNSAT. Replay also requires a
counterexample to UNSAT for the trace with DONE asserted, checking reachability.
The responder violates the burst contract. The DMA trusts RLAST and does
not independently enforce the count.

Separately, replay inverts the FIFO payload in a temporary RTL copy and
requires a Lean counterexample. A parse error or timeout fails the test.

Both proof layers rely on the Yosys export, SMT translation and Lean's
native `bv_decide` evaluation. Replay prints the theorem dependencies.
