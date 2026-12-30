# Proving FIFO, shared queue, pipeline and arbiter correctness with Lean

Run from the ARCH repository root with Yosys and Lake on PATH. The
[Lean project](../proofs/lean_yosys/lean-toolchain) pins Lean 4.34.1.
The command builds its Lean dependencies automatically. With an installed
`arch` binary outside the checkout, pass
`--lean-project /path/to/arch-com/proofs/lean_yosys` from the matching revision.

Pass the source files needed to elaborate a design. If there are several
FIFOs, linklists, pipelines or arbiters, the CLI lists their names. Use `--top` to select one.
By default the proof covers the selected construct in isolation. Use
[`--ram`](#reading-an-arch-ram) to compose a wait pipeline with a RAM or prove the
[banked BufMgr](#banked-bufmgr-shared-queues) or [BufMgrSm](#bufmgrsm-shared-queues) shared queues.
The trusted path includes ARCH code generation, Yosys, the SMT import and
Lean's native bit-vector proof evaluation. Replay prints theorem dependencies.

**Registers without a reset.** A `reset none` register powers up with an
unknown value, and the exported model keeps it as unconstrained state. Every
Yosys script runs `opt -keepdc`. Plain `opt` treats an undefined power-up
value as a don't-care, so it can replace such a register with whichever
constant removes it, or merge two of them, and can choose differently in each
design under comparison.

The [controller proofs](#proving-the-upstream-controllers) quantify over the
state before reset, so their results hold for every power-up value, and a
parent whose cancellation depends on an unreset register is rejected with a
counterexample. They also require all policy state to equal one initial value
after reset. They therefore reject an unreset policy register even when no
output can observe it, and policy extraction reports it as an unsupported
transition. Use `--power-up` to prove separately that
[no output depends on power-up state](#power-up-independence-of-the-controllers).
For a plain module, `arch prove --power-up` runs a
[bounded search](#power-up-search-for-plain-modules) for the same dependence.

The FIFO, arbiter, pipeline, wait-stage and BufMgrSm tests each inject a flag
without reset that is only ever set and gates an output. Every such design is
rejected with the flag kept as a state bit. The dual-clock FIFO path lowers
through `clk2fflogic` without `opt` and rejects the same flag. A custom
`--ram-top` may hold no state at all, and a wait pipeline with an extra
register is refused before any proof runs.

## Combinational equivalence

Compare two clockless ARCH designs with the same external interface. The
module names, port order, hierarchy and internal algorithms may differ.
The following command compares an existing 32-bit parallel prefix adder
with an independent arithmetic implementation, including carry-in and carry-out.

```sh
cargo build --bin arch
target/debug/arch prove-equiv \
  --gold tests/cvdp/brent_kung_adder.arch \
  --gate tests/prove_equiv/comb/add.arch --out-dir comb-proof
(cd proofs/lean_yosys && lake env lean -s131072 ../../comb-proof/Equiv.lean)
```

Mode selection is automatic for clockless modules. Use `--comb` to require
this mode. Each file must contain a self-contained design. ARCH infers the
unique root from module instances. Use `--top Name` if both files have the
same top name and selection is ambiguous. Parameters use their defaults at
the top. The proof covers the resulting concrete widths.

- Match all top-level ports by name, direction, signedness and elaborated
  bit width. Supported ports are Bool, Bit, UInt and SInt. At least one
  output is required. Internal vectors and combinational submodules are
  supported when Yosys can flatten and lower them.
- The compiler rejects clocks, resets, registered outputs and sequential
  bodies. Yosys checks the flattened design for state and driver problems.
  The intended inputs are fully driven, deterministic two-state designs.
  Four-state X/Z semantics, black boxes, buses and unpacked array interfaces
  are outside this check. The Lean importer must support all emitted operations.
- Each `Equiv.output_<port>` theorem compares one output for arbitrary gold
  and gate model states with equal external input values. The aggregate
  `Equiv.combinational` theorem joins every output. No reset, alignment,
  fairness or internal signal matching assumptions are needed.
- A failed proof exits nonzero. Look for `The prover found a counterexample`
  and the associated output. The assignment uses YosysLean state fields
  (possibly split into bits). Use the `declare-fun` comments in the saved
  SMT files to interpret them. An import error or resource limit is
  inconclusive. A successful proof establishes equality of the two imported
  models, so a shared implementation bug can still pass.

### Partitioned combinational proofs and solver-free replay

Use `--partition` to split every output into contiguous slices of up to
four bits. Set `--partition-bits N` to choose another positive width.
For example, compare two BCD adders by proving their uncorrected sums
equal, then checking the carry and two slices of the corrected sum.

```sh
target/debug/arch prove-equiv --partition --partition-bits 2 \
  --gold tests/cvdp/bcd_adder.arch --gate tests/prove_equiv/comb/bcd.arch \
  --cut raw_sum=subtotal --out-dir bcd-proof
(cd proofs/lean_yosys && lake env lean -s131072 -Dsat.solver=/usr/bin/false \
  ../../bcd-proof/Equiv.lean)
```

This borrows [EQY's matched-point approach](https://yosyshq.readthedocs.io/projects/eqy/en/latest/config.html).
Output slicing is automatic. Internal matching is optional: name the pairs
with `--cut`, or let `--auto-cuts` propose them (see below).
Repeat `--cut NAME` or `--cut GOLD=GATE` for distinct, equal-width
internal wires in dependency order. Use simple names visible at the
flattened top. No EQY installation or EQY configuration file is needed.
This mode applies only to the combinational designs described above.

1. Yosys preserves the requested internal wires in the exported models.
   For each boundary Lean checks a local equality using only equal inputs
   and earlier boundaries. The generated `cut_i` theorem applies the
   earlier proofs and needs only input equality.
2. Downstream obligations generalize occurrences of the two unfolded
   boundary expressions to arbitrary equal values. Lean checks the
   implication back to the actual expressions. A boundary that does not
   occur syntactically may give little reduction. An incorrect match or
   loss of a correlation can make a local goal fail even for equivalent
   outputs. Check such counterexamples again without cuts.
3. The Lean lemma `cover` uses each slice's actual offset and length to
   prove equality of every bit, including a shorter final slice. The
   generated `Equiv.combinational` theorem conjoins every output equality.
   No internal equality is a premise of this theorem.

`Generate.lean` runs Lean's proof-producing bit-vector tactic and saves
binary LRAT certificates for goals that need SAT. The CLI runs a second
Lean process on `Equiv.lean` before reporting success. This file uses
`bv_check` for certificate replay. Goals closed by simplification or
normalization need no certificate. Keep both SMT files and the
`part_*.lrat` files beside `Equiv.lean`. The example disables the solver
during replay. Changing a model or certificate can invalidate replay.

The proof covers the imported two-state RTL models. ARCH emission, Yosys
lowering, model import and interface selection remain trusted. Lean's
native evaluation of the certificate checker is also trusted, as shown
by `#print axioms`. The external SAT solver's answer alone cannot establish
equivalence. The regression suite corrupts certificates and duplicates
a slice in the composition while leaving all local proofs intact.

### Automatic boundary discovery

Add `--auto-cuts` to `--partition` to let the compiler propose internal
boundaries. No mapping is needed. Explicit `--cut` pairs are kept, come
first, and are never proposed again.

```sh
target/debug/arch prove-equiv --partition --partition-bits 2 --auto-cuts \
  --gold tests/cvdp/bcd_adder.arch --gate tests/prove_equiv/comb/bcd.arch \
  --out-dir bcd-auto
```

This finds and proves `raw_sum=subtotal`, the pair the manual example names.
Discovery only chooses which equalities Lean is asked to prove. A name, a
simulation result, a structural match or a solver verdict is never a premise.
`Equiv.combinational` still assumes equal external inputs and nothing else.

**How candidates are chosen.** Yosys flattens each design before any
optimization and before names are hidden. The compiler reads that netlist and
considers every named internal wire that is visible at the flattened top.

1. It drops wires that are constants or input bits, aliases of an output or
   of another wire, and wires that reach no output.
2. It evaluates the remaining wires and all outputs with Yosys `eval` on 64
   fixed input vectors: all zeros, all ones and 62 from a fixed generator.
   Wires that are constant or undefined on these vectors are dropped.
3. A gold wire and a gate wire can pair only if they have the same width and
   the same value on every vector. A shared name breaks ties inside such a
   class and has no other effect. A same-name pair with different values is
   recorded as rejected.
4. Pairs are ranked by equal input support, then by the size of the logic
   cone they hide, then by fanout. At most 16 pairs are kept, and at most 64
   wires per design are simulated.
5. Pairs are ordered so that each one follows every pair in its cone in
   either design. Overlapping or mutually dependent pairs cannot be ordered,
   so the lower-ranked one is dropped.

If the outputs differ on a simulated vector, no boundary is proposed and Lean
checks the full cones.

**How candidates are proved.** Each attempt exports both models again with
exactly the current boundaries kept, generates the complete partitioned proof
and runs Lean. At most four attempts are made, and the last never uses a
discovered boundary.

- A candidate whose equality Lean refutes or does not prove is dropped. This
  is never reported as a design mismatch.
- If every boundary is proved and an output obligation still fails, the
  abstraction may have lost a correlation. The boundaries that occur in the
  failed obligations are dropped and the proof is retried, ending with the
  full cones.
- Success is the final attempt only: a clean `Generate.lean`, then the replay
  of `Equiv.lean`, both against the final exported models and containing only
  the boundaries that remain.
- If the final attempt fails with a counterexample, the compiler maps Lean's
  assignment to input ports and evaluates both original designs on it. It
  prints `NOT EQUIVALENT: outputs differ on inputs ...` only when the outputs
  really differ. Otherwise it prints `INCONCLUSIVE`, which also covers solver
  timeouts, resource limits and unsupported operations. Both exit nonzero.

`The prover found a counterexample` is printed only for the final attempt.
Rejected candidates appear as `Auto-cuts: dropped ...` lines, so that string
still means the designs or an explicit cut failed.

**Files in the output directory.** `auto_cuts.json` lists the candidates in
proof order, every rejected wire or pair with its reason, each attempt, the
accepted boundaries and whether each one occurred in a later obligation, and
the verdict. It holds no times or paths, so two runs give identical bytes.
`auto_cuts_timing.json` holds discovery, generation and replay times.
`attempt_N.log` is Lean's report for attempt N. The `discover_*` files are the
Yosys scripts and netlists used for discovery.

**Limits.** Only wires with a simple name at the flattened top can be
boundaries. Anonymous nets, such as the partial sums of an unrolled loop, are
not candidates, so a design without named intermediate values gets no cuts.
A wire that Yosys `eval` reports with undefined bits is never a candidate.
Sixty-four vectors can miss a rare difference between two wires. Lean then
rejects the pair, at the cost of one extra attempt. Each boundary is proved at
its full width, without slicing.

### Regressions and benchmark

```sh
cargo test --test prove_equiv_cli combinational -- --include-ignored
python3 scripts/bench_comb_equiv.py /tmp/comb-results --repeat 5
```

Use a fresh output directory on macOS or Linux. The [benchmark](../scripts/bench_comb_equiv.py)
first runs the CLI on every [fixture and mutation](../tests/prove_equiv/comb/cases.json).
It then starts both measured paths from the same generated SystemVerilog
with identical Yosys lowering. One path exports both SMT models and checks
the generated file in a fresh Lean process. The other constructs a flattened
Yosys equivalence miter and runs `sat -prove trigger 0`. The benchmark checks
both verdicts against the expected outcome and rejects tool failures.
Timing excludes ARCH compilation, Lake builds and the initial CLI run.
Measurements include process startup. The import-only control measures Lean
loading YosysLean without a circuit. It is never subtracted from timings.

The script prints CSV medians and saves all samples in `results.json`,
along with scripts, models and diagnostic logs in each case directory.
The combined Lean time is the median of paired export plus Lean times.
Peak RSS uses the larger of the two measured child processes for that path.
It does not sum subprocesses or measure private memory alone.

### Local benchmark results

On an Apple M4 (macOS arm64, Lean 4.34.1, Yosys 0.67+post
`b8e7da6f40ae`), both engines proved all five pairs and found counterexamples
for all five single-edit mutants. Times below are medians of five runs in
milliseconds, starting from identical SystemVerilog. Lean includes SMT export.

| Existing design | Mutation | Lean | SAT | Lean mutant | SAT mutant |
|---|---|---:|---:|---:|---:|
| 3-bit population count | Replace XOR with OR | 673.02 | 9.0 | 663.79 | 8.91 |
| 6-bit Gray encoder | Replace XOR with OR | 675.57 | 9.41 | 661.53 | 9.41 |
| 8-input priority encoder | Return 6 for bit 7 | 701.28 | 10.87 | 676.42 | 10.77 |
| 8-bit barrel shifter | Shift right by 3 instead of 4 | 699.38 | 11.92 | 673.4 | 11.01 |
| 32-bit Brent–Kung adder | Take carry from bit 31 | 1329.07 | 68.5 | 1247.94 | 62.98 |

A fresh Lean process importing only YosysLean took a median 522 ms.
Median peak RSS across individual cases ranged from 1,333 to 1,379 MiB
for the Lean path and 15 to 27 MiB for Yosys SAT. These small designs
favor native SAT for quick checks. The Lean path also produces a theorem
that other Lean proofs can use. Startup, file caching and machine load
matter here, so the ratios do not predict large-design performance.

### Partition benchmark

```sh
cargo build --bin arch
python3 scripts/bench_comb_equiv.py /tmp/comb-partitions --partition-bits 2 --repeat 3
```

This adds the BCD pair with `--cut raw_sum=subtotal` and a mutation
that changes the correction from 6 to 5. The other five pairs use
automatic output slicing alone. Yosys SAT checks the entire miter
without assuming any cut. Each successful Lean trial exports the SMT
models, generates and checks the proofs, then replays them with the
SAT solver disabled. A failing trial stops at generation. The script
checks for an actual counterexample from both tools, records per-run
measurements in `results.json`, and prints CSV.

Median wall time in milliseconds over three runs on arm64 macOS,
Lean 4.34.1 and Yosys 0.67+post (b8e7da6f). The Lean total includes
export, generation and replay. Each column has its own median.

| Design | LRAT files | Generate | Replay | Lean total | SAT | Lean mutant incl. export | SAT mutant |
|---|---:|---:|---:|---:|---:|---:|---:|
| Population count | 1 | 1008 | 982 | 2031 | 14 | 1055 | 14 |
| Gray encoder | 3 | 1193 | 1034 | 2253 | 15 | 1158 | 12 |
| Priority encoder | 2 | 1069 | 892 | 1925 | 13 | 969 | 13 |
| Barrel shifter | 4 | 1361 | 1086 | 2460 | 16 | 1219 | 15 |
| Brent–Kung adder | 17 | 5957 | 4472 | 10933 | 85 | 6265 | 83 |
| BCD adder | 4 | 1323 | 1024 | 2371 | 16 | 1276 | 15 |

Both tools accepted all six pairs and rejected all six mutants. Loading
YosysLean alone took 810 ms in this run. Small slices can repeat work
on shared logic such as the carry chain. Yosys SAT was faster across
the suite. Use partitioning for local proof obligations and replayable
evidence. The earlier unpartitioned table came from a separate run.

### Automatic cut benchmark

```sh
cargo build --bin arch
python3 scripts/bench_comb_equiv.py /tmp/comb-auto --auto-cuts --partition-bits 4 --repeat 3 --budget 60
python3 scripts/bench_comb_equiv.py /tmp/comb-auto-2 --auto-cuts --partition-bits 2 --repeat 3 \
  --budget 60 --only bcd --only barrel16
```

With `--auto-cuts` the script times four flows on each pair and mutant in
[auto_cases.json](../tests/prove_equiv/comb/auto_cases.json). Three are whole
`arch prove-equiv` commands: discovered cuts, slices alone at the same width,
and the unpartitioned proof. Each includes ARCH compilation, the Lake
up-to-date check, discovery, every failed attempt, the final proof and the
replay. The fourth is Yosys SAT on a miter built from the same generated RTL
with the unpartitioned lowering. SAT keeps no internal wire and assumes no
internal equality. Its time excludes ARCH compilation. Each flow runs in its
own process group and is killed at the budget. Peak RSS is the largest
process in the flow. The script fails on a wrong verdict and records
`timeout` or `inconclusive` otherwise.

Median wall time in milliseconds over three runs on arm64 macOS, Lean
4.34.1 and Yosys 0.67+post (b8e7da6f), with 4-bit slices and a 60 s budget.
The first five rows are equivalent pairs.

**This run shared the machine with unrelated proof jobs** (load average
about 60). Loading YosysLean alone took 2.2 to 2.5 s, against about 0.5 s on
an idle machine, so the Lean times are several times higher than they would
be alone. The flows of each row are interleaved, so they saw similar load.
Compare within a row, and rerun the commands above for absolute numbers.

| Case | Cuts proposed / accepted / used | Auto cuts | Slices | Lean | SAT |
|---|---:|---:|---:|---:|---:|
| BCD adder | 1 / 1 / 1 | 7400 | 7148 | 4100 | 28 |
| 16-bit barrel shifter | 4 / 4 / 4 | 9212 | 9505 | 4387 | 85 |
| 32-bit Brent–Kung adder | 0 | 13772 | 13760 | 3937 | 163 |
| 256-way 4-bit mux (1024-bit input) | 0 | 46369 | 45112 | 40299 | 1363 |
| 255-bit population count | 0 | inconclusive, 32046 | inconclusive, 31263 | inconclusive, 19018 | timeout |
| BCD, wrong carry-in (upstream) | 0 | 2720 | 2578 | 2533 | 28 |
| BCD, wrong correction (downstream) | 0 | 2621 | 2476 | 2313 | 27 |
| Shifter, first stage shifts by 2 (upstream) | 0 | 5690 | 4905 | 5131 | 67 |
| Shifter, rotate lanes swapped (downstream) | 0 | 4978 | 3862 | 3244 | 50 |
| Shifter, rotate wrong for one input word (upstream) | 4 / 0 / 0, 3 attempts | 10941 | 2816 | 2197 | 51 |
| Shifter, output select wrong for one input word (downstream) | 4 / 0 / 0, 2 attempts | 6001 | 2722 | 2098 | 51 |
| Adder, carry from bit 31 | 0 | 8010 | 7489 | 4411 | 138 |
| Mux, select bit dropped | 0 | 13914 | 13420 | 26968 | 1263 |
| Population count, input dropped | 0 | 13285 | 11141 | 8390 | 831 |

Every flow gave the expected verdict on every pair it finished, and all four
rejected all nine mutants. For the mutants, the automatic flow confirmed each
difference by evaluating both designs on concrete inputs.

- **Where cuts were found.** The BCD pair gives `raw_sum=subtotal`. The
  shifter pair gives the two shift and two rotate results, although the gate
  swaps the names `shifted_left` and `shifted_right`. Discovery took 90 to
  613 ms. For the two pairs with cuts, the equal runs spent 3.7 s and 4.3 s
  generating proofs and 3.3 s and 4.5 s replaying them, with 3 certificates
  (20 kB) and 8 certificates (234 kB). Slices alone used 2 certificates
  (38 kB) and 4 certificates (537 kB).
- **Zero accepted cuts.** The adder, mux and population-count golds expose no
  named internal value that the gate also computes, so these rows measure
  slices alone plus discovery. The population count is inconclusive in every
  Lean flow because one SAT call exceeds Lean's 10 s solver limit, and Yosys
  SAT did not finish within 60 s either. No engine proved this pair, so
  calling it equivalent rests on reading the two sources and on the 64
  simulated vectors.
- **Cost.** Automatic cuts were not clearly faster than slices alone. They
  were 0.3 s slower on BCD and 0.3 s faster on the shifter, which is within
  the noise of this run. Each cut is a full-width obligation, and at this
  size it costs about what it saves downstream. The unpartitioned proof was
  faster than both on the pairs with cuts, and Yosys SAT was faster than
  every Lean flow by one to two orders of magnitude.
- **Rare mutants.** Two shifter mutants differ only when `data_in` is
  `16'hBEEF`, which the 64 vectors miss. Upstream of the boundaries, Lean
  refuted both rotate candidates, then the two shift cuts failed to carry the
  outputs, and the full-cone attempt found the difference. Downstream, all
  four cuts were proved, the outputs failed, and the full-cone attempt found
  the difference. These cost two extra attempts and one extra attempt, and
  were the slowest automatic rows relative to slices alone.

With 2-bit slices, in a separate run under lighter load (YosysLean import
about 1.5 s), the two pairs with cuts took 4943 ms (BCD) and 12147 ms
(shifter) with automatic cuts, 4818 ms and 11147 ms with slices alone,
2317 ms and 4608 ms unpartitioned, and 33 ms and 71 ms in Yosys SAT.

## Clock gating

`arch prove-equiv --gating` checks that a design with `clkgate` cells
behaves like the same design without them. The gated design is `--gate`,
one file or a directory of ARCH sources.

```sh
target/debug/arch prove-equiv --gating --gate tests/axi_dma --top AxiDmaTop \
  --invariant tests/prove_equiv/AxiDmaGating.lean
target/debug/arch prove-equiv --gating \
  --gold tests/prove_equiv/UngatedAcc.arch --gate tests/prove_equiv/GatedAcc.arch
cargo test --test prove_equiv_cli gating -- --include-ignored
```

**Which reference.** Without `--gold` the reference is the emitted RTL with
every `clkgate` body replaced by a wire. Use this when gating is meant to be
invisible, as in the [AXI DMA](../tests/axi_dma/AxiDmaTop.arch), whose two
channel clocks stop while the channel is halted. With `--gold` the reference
is a second design with the same top, ports and register names. Use this when
the gate replaces a clock enable, as in
[GatedAcc](../tests/prove_equiv/GatedAcc.arch) against
[UngatedAcc](../tests/prove_equiv/UngatedAcc.arch). Removing that gate would
change behaviour, and the comparison without `--gold` is rejected.

**Clock model.** Both models are exported with Yosys `clk2fflogic`, as for
[dual-clock FIFOs](#dual-clock-fifos). The clock is an input sampled like
any other. Between two samples it may rise, fall or hold, and all other
inputs may change. The latch in a gate and the net it drives are ordinary
logic, so an enable that changes while the clock is high and produces an
extra edge is visible to the proof.

**Theorems.** [Gating.lean.in](../proofs/lean_yosys/Prove/Gating.lean.in)
proves four bit-level obligations and composes them by induction.

| Theorem | Statement |
|---|---|
| `Gating.step` | If inputs and all commonly named registers are equal and the invariant holds, the registers are equal after one sample |
| `Gating.observe` | Equal inputs and registers give equal outputs |
| `Gating.holds` | The gated design preserves the invariant |
| `Gating.reset` | A rising clock edge with reset asserted before and after establishes the invariant from any state |
| `Gating.equivalence` | From equal register contents that satisfy the invariant, every output agrees at every sample of every run |

Memories are expanded to registers. A register without a reset, such as FIFO
storage, is never made equal by reset, so the result starts from equal
register contents instead of from reset. The gate latches are not compared.

**Invariant.** The step covers every state, reachable or not. A design
usually needs a fact that ties its enable to the state of the gated logic.
Pass it with `--invariant` as one Lean proposition over `s : Gate.State`,
naming flattened nets as `Gate.«n_<path>»`. The text is emitted inside
parentheses it cannot close, so it stays a single term, and `sorry`,
strings and block comments are refused. An enum state is compared by its
encoding. For the DMA the
[invariant](../tests/prove_equiv/AxiDmaGating.lean) says that a
scatter-gather engine is outside Idle only while its channel is marked
active. Without it the proof fails, and an invariant that the design does
not preserve fails `Gating.holds`.

**What is rejected.** The regression changes the DMA enable in four ways and
each fails `Gating.step` with a counterexample: reset removed from the
enable, either start term removed (a start pulse fires into a stopped
clock) and the active flag removed. Removing reset also fails
`Gating.reset`, and removing the active flag also fails `Gating.holds`.
The tests assert which theorems fail. The accumulator regression rejects an
enable without reset, an enable that stops needed updates and `kind and` in
place of `kind latch`. In the DMA an AND gate whose enable depends on
registers it clocks is a combinational loop through the clock, and the
export fails before any proof. A design with no `clkgate`, or one whose
gates clock no register, is refused, since the comparison would be vacuous.

**Gating by path.** [Nic400GatedGpv](../examples/nic400/Nic400GatedGpv.arch)
wires the NIC-400 C-channel controller's `clk_en` into the GPV register
block. The controller puts the whole block to sleep, and the same `clk_en`
isolates the AXI handshakes so that a request arriving during sleep waits for
the wake. While the block is awake its read path and write path have
separate gates, and each clock runs only in a cycle where that path accepts
a request or releases a response.

```sh
dir=$(mktemp -d)
cp examples/nic400/{Nic400GatedGpv,Nic400GpvIcg,Nic400GpvPaths,Nic400GpvRegs,Nic400CChannelClockGate,BusCChannel,BusAxi4}.arch "$dir"
target/debug/arch prove-equiv --gating --gate "$dir" --top Nic400GatedGpv \
  --invariant tests/prove_equiv/Nic400GatedGpv.lean
```

The [invariant](../tests/prove_equiv/Nic400GatedGpv.lean) says that the
block holds no response while the controller is Gated. The regression
rejects a read enable that ignores a held response, a write enable that
ignores the request, an enable without reset, the two enables swapped and
a request that is not isolated during sleep. Each fails `Gating.step`. A
controller that may sleep with a write response held fails `Gating.holds`
instead: the step still follows from the invariant, but the design no
longer keeps it.

**Other gates in the repository.** The
[APB history register](../tests/cvdp/APBGlobalHistoryRegister.arch) stops
its interface clock from an input pin, which is meant to change behaviour,
so the comparison without a reference fails `Gating.step` with a
counterexample. The E203 clock controller and the RDC fixtures have no
register behind a gate or no reset input, and the two example cells have no
module, so they are refused.

**The other two forms of the DMA.** In the
[multi-channel form](../tests/axi_dma_multi/AxiDmaTop.arch) both
controllers report not halted in every named state, so on a run from reset
neither clock ever stops. The read controller keeps three states in two
bits, and the unused encoding is the only one that reports halted. The
[invariant](../tests/prove_equiv/AxiDmaMultiGating.lean) excludes it. With
it the design is proved over 567 gated register cells. Both enables include
`rst`, as in the single-channel form. With `rst` taken out, `Gating.reset`
fails with a counterexample and the other three theorems pass: a read controller that
powers up in the unused encoding keeps its clock off, and reset cannot reach
it. Without the invariant `Gating.step` fails.

In the [thread form](../tests/axi_dma_thread/AxiDmaTop.arch) the
controllers never report halted, so both enables are constant and the
design is proved with no invariant, over 597 gated register cells.

In both forms the FIFO storage sits on the gated clocks, which makes the
step about six hundred register equalities. Each run takes twenty to
thirty minutes.

**Limits.** The top needs one clock and one reset input. The result starts
from equal register contents. It does not show that reset drives the two
designs to equal contents, so a gated register that reset cannot reach is
caught only when that changes a later step or the invariant, as it does in
the regressions. The count of gated register cells is for the whole
design, not per gate. A clock derived without a `clkgate` is kept in both
models, and its registers are not counted. A failed step
prints the solver's assignment to model fields without naming the register
that differs, and the [reachability search](#when-a-proof-fails-checking-the-obligation-from-reset)
does not run for this mode. Timing, glitch width and the cell library's own
gate are outside the model. The DMA proof takes about two minutes.

## When a proof fails: checking the obligation from reset

A failed bit-vector obligation makes Lean print one assignment to the fields
of an imported RTL state. That state satisfies the theorem's hypotheses but
need not be reachable, and it is only one of many. After such a failure
`arch prove` and `arch prove-equiv` ask a sharper question: does the failed
obligation break on a run from reset?

The failed theorem is restated in Lean at the end of a run of `k` steps of
the same imported model, for each `k` up to the search depth. The run asserts
reset in cycle 0, releases it afterwards and leaves every other input free,
which is the `Run` convention of the model. Lean instantiates the theorem's
own statement, hypotheses included, so nothing is translated and no second
copy of the obligation exists. Depths 1 to 4 are decided first, and deeper
ones only for an obligation that held so far.

Each failed obligation gets one `TRACE` line:

- **the obligation fails N cycles after reset**, with the smallest such N.
  The run is replayed through `yosys-smtbmc` with z3 to write a VCD
  waveform. Without `--out-dir` the waveform is copied to a kept temporary
  directory, because the proof directory is removed. The replay pins each
  state field Lean assigned by its index in the model, so it also covers
  state that Yosys adds without a public net. No waveform is written when
  the model holds a memory. Check a run against any interface assumption
  the proof makes elsewhere.
- **the obligation holds at every cycle from 1 to N**. The state Lean
  reported is not reached within that depth. This usually means the proof
  needs a stronger invariant. A failure may still lie deeper.

A real defect is found even when the state Lean first reported is
unreachable. Changing a counter increment from 1 to 2 fails `GateTop.advance`
with a reported state holding an odd count, which that design never
produces. The check from reset finds the failure two cycles in.

Whenever a waveform is written, the run up to the failing cycle is also
printed under the verdict, one row per signal and one column per cycle. The
inputs of the top module come first, without its clock. Below the `--` line
are the signals Lean named in its counterexample, then the other signals at
the top of the design. The last column is the cycle the verdict names:

```text
TRACE GateTop.advance: the obligation fails 2 cycles after reset, waveform .../trace0.vcd
  ...
  The run up to that cycle, one column per cycle, inputs first:
    cycle                     0       1       2
    in_valid                  1       1       1
    pause                     1       0       1
    rst                       1       0       0
    --
    phase                     3       0       2
    worker.capture_valid_r    0       0       1
    worker.capture_word     0x0     0x0  0xffff
    out_valid                 0       0       0
```

The values are read from the waveform. Cycle 0 holds arbitrary power-on
values, and an input the failure does not depend on holds whatever the solver
chose. A value of at most four bits is decimal, a wider one hexadecimal. A
signal inside an instance is named by its path. A RAM word is named by its
index, and neighbouring words that hold the same values in every printed cycle
share one row, such as `ram.mem[0..15]`. The table shows the last 12
cycles and at most 32 signals, and its last line says what was left to the
waveform. A register that a Yosys pass keeps under a generated name, as in a
dual-clock FIFO, shows under its own net name among the other signals.
When several theorems fail on a run that prints the same, the table appears
under the first of them and each later verdict names that theorem instead.
Each verdict keeps its own waveform.

Only a step obligation is restated: a theorem that destructures a state `s`,
or `s` and its successor `t`. For any other failed theorem, or when Lean
cannot decide the restated one, the reported state itself is searched for
with `yosys-smtbmc`:

- **reached N cycles after reset**, with a waveform.
- **matches only cycle 0**, where registers hold arbitrary power-on values.
- **not reached within N cycles**, which is inconclusive.
- **no search**, with the reason. The assignment must map completely to
  public nets of one model.

A model with no reset input and no run from reset in its proof, such as a
stand-alone RAM, is handled on its own. When the failed theorem assumes
nothing of its states but one step between them, the reported states are
replayed from power-up with nothing assumed:

- **fails one step after a power-up state** (or **in a power-up state** for a
  theorem over one state), with a waveform and the printed run. Cycle 0 is
  the state Lean reported. Other variables of the theorem, such as an
  address, are listed under the run.

If the model cannot power up in that state, the verdict is **no search** with
that reason.

A verdict with no run to print names the state Lean reported, one row per
signal and one column per state:

```
TRACE Pipe.transition: the obligation holds at every cycle from 1 to 20 after reset.
  The state Lean reported is therefore not reached within that depth. ...
  The state Lean reported, by signal name:
                         before  after
    addr_in                 0x0      -
    mem_valid                 1      -
    rst                       0      0
    --
    fetch_valid_r             0      0
    dataaccess_fsm_busy       1      0
    dataaccess_valid_r        0      1
    - where Lean gave no value
```

Inputs come first. `before` and `after` are the two states of a step theorem;
a theorem over one state has a single `value` column, and one that does not
order its two states keeps Lean's own marks. Lean reports only the fields the
failure depends on, so a cell it left out shows `-`. Part of a wider net is
named with its bits, as in `req_valid[2]`. Where `clk2fflogic` keeps the last
value of a net as state, as in a dual-clock FIFO, the row carries Yosys's
name for it, `wr_ptr_bin#sampled`. A variable of the theorem that is not a
state field is listed after the table as Lean printed it. The table shows
at most 32 rows and says how many fields it left out. It is omitted when
Lean marks the counterexample as potentially spurious.

Measured by mutating the RTL of these constructs. Other proof modes were
not measured with this check:

| Proof | Result |
|---|---|
| Stalled and CPU pipelines | fails on a run, with waveform |
| `prove-equiv` controller tops | fails on a run, with waveform |
| Round-robin arbiter | fails on a run, with waveform |
| Single-clock FIFO | fails on a run, with waveform |
| Dual-clock FIFO, QoS arbiter | fails on a run, with waveform |
| BufMgr and BufMgrSm equivalence | no check: Lean marks the failure as potentially spurious |
| Fixed-rate FP32 equivalence | no check: failure gives no bit-level assignment |

`--trace-depth N` sets the bound (default 20) and `--no-trace` skips the
check. At most four failed obligations are checked per run. Finding a
failure adds a few seconds. Confirming that an obligation holds for 20
cycles took about 35 seconds on the controller proof. Each of the two Lean
runs stops after 120 seconds, so a failed proof can take up to four minutes
longer. If the deeper run does not finish, the verdict covers cycles 1 to 4
only. A passing proof runs no check.

A cycle here is one step of the imported model. For a dual-clock or
asynchronous-reset design the model takes its clocks as free inputs, so a
step is not one clock period. An obligation about the reset step, such as
`init`, can only fail at cycle 1, because reset is off afterwards. Several
counterexamples inside one theorem give one verdict.

## Transaction equivalence across stalls, waits and flushes

Use `--transactions` for registered UInt transport pipelines. Each side gets
its own ARCH elaboration, Yosys transition system, clock schedule and input
trace. A side may stall or wait while its peer continues. For example,
[StalledPipe](../tests/pipeline_stalled.arch) and
[WaitControl](../tests/pipeline_wait_control.arch) both copy 16-bit words.
WaitControl also waits for a permit in Buffer and an acknowledgement in
Commit. [WaitChain](../tests/pipeline_wait_chain.arch) uses four stages,
including a `do ... until` loop.

```sh
cargo build --bin arch
target/debug/arch prove-equiv --transactions \
  --gold tests/pipeline_stalled.arch --gate tests/pipeline_wait_control.arch \
  --out-dir transaction-proof
target/debug/arch prove-equiv --transactions \
  --gold tests/pipeline_wait_chain.arch --gate tests/pipeline_wait_control.arch
cargo test --test prove_equiv_cli transaction -- --include-ignored
```

Supply one concrete pipeline per file with one clock, one reset, one
UInt input and output of the same width (2–1024 bits), a Bool valid output
and Bool inputs for validity and controls. The names may differ between
designs. The first stage directly captures the word and drives `valid_r`
from a Bool input. If `in_valid` is declared it must be that input.
Subsequent stages copy the previous register and can use the [wait and
stall controls](#stalls-flushes-and-fairness) supported by the transport
proof. The final stage directly exposes its register and valid bit.
Arithmetic, request/response transformations, forwarding and extra outputs
are outside this mode. Omit `--top` for different pipeline names.

### Shared flush contract

Both runs start with a reset edge and keep reset inactive afterwards.
An input is accepted when valid and the first stage can advance. Retirement
requires a valid, advancing final stage. Lean numbers each acceptance from
zero on each side. The common policy is a function `Nat → Bool` selecting
which acceptance IDs to cancel. No list of pins or stage correspondence
is needed. The two designs can have different depths and schedules.

For each side ARCH derives the control predicates from its own `flush`
directives. The generated `controller` premise constrains the environment
on each edge, using the candidate **before** the flush takes effect.

1. A stage that advances considers its incoming word. A blocked stage
   considers the word it holds, even while waiting. Empty candidates
   impose no constraint.
2. A flush may only target a selected ID. A selected word can travel
   through earlier stages or be canceled there.
3. At the last stage with a flush directive, a selected candidate must
   see a flush. Lean proves subsequent stages preserve that decision.
   If either pipeline has no flush directives the policy must be empty.

For example, two copies of 42 accepted on edges 1 and 4 match copies
accepted on edges 3 and 9. If the policy selects ID 1, one pipeline
can cancel it while blocked in Buffer and the other as it enters Commit.
Both must deliver ID 0 under fair progress. Driving the same pulse on the
same edge could instead hit different IDs.

### What the comparison proves

The existing `arch prove` transition proofs check each imported RTL model
against its source-derived stage equations with `bv_decide`. The combined
Lean proof uses these equations and induction over arbitrary histories.
The shared theorems derive agreement on canceled IDs. They do not take
that agreement as a premise.

- `shared_prefix` proves that for matching accepted words both output
  histories are prefixes of the same ordered list after removing selected
  IDs. This needs no fairness, even if one side has yet to flush a word.
- `flush_account` partitions requested IDs into outstanding and canceled
  IDs. `shared_cancellations` proves equality of canceled IDs up to order
  once neither side holds any selected words. Other traffic can remain.
- `shared_outcome` proves that each matched ID eventually has cancellation
  count one if selected and zero otherwise, even under continuous traffic.
  `shared_equivalence` proves matching canceled IDs and equal output
  histories after a finite batch drains. These two progress results require
  each pipeline's `FairRun` (fair advances) or `FairGuards` (phase completion
  or flush and fair stall release). There is no fixed latency bound.

The standalone results are conditional on runs satisfying the contract. They do
not prove that an upstream controller implements it or that every policy
is realizable with coupled control signals. Acceptance under identical pin
drives and cycle-by-cycle ready timing are outside the comparison.

The mutation test keeps the ARCH contracts fixed and changes the emitted
candidate RTL for payload routing, stall propagation, flush targeting,
wait completion and valid signaling. It requires a Lean counterexample
for every mutant. To replay after editing `gate.sv`, run from the repo root

```sh
(cd transaction-proof && yosys -qs gate.ys)
(cd proofs/lean_yosys && lake env lean -s131072 ../../transaction-proof/Equiv.lean)
```

### Proving the upstream controllers

Pass both ARCH parents to prove the actual controllers implement a common
ingress policy. By default, ARCH extracts the policy from the gold parent.
The parents can accept on different cycles and use different stall logic.

```sh
cargo build --bin arch
target/debug/arch prove-equiv \
  --gold tests/pipeline_stalled.arch --gate tests/pipeline_wait_control.arch \
  --gold-top tests/prove_equiv/StalledController.arch \
  --gate-top tests/prove_equiv/WaitController.arch --out-dir controller-proof
```

If each file contains a pipeline followed by its controller module, use
`arch prove-equiv --gold Gold.arch --gate Gate.arch` directly. Both forms
select transaction comparison automatically. For bare pipelines,
`--transactions` retains the conditional controller premises described above.

**Extraction.** The compiler follows the first stage's single flush input
through the gold instance to a named parent signal. It finds a direct
`in_ready = ready_now;` assignment and a let binding for
`in_valid and ready_now` (either operand order). The local names may vary.
In a copy of the parent, it replaces that handshake with true, removes the
pipeline instance and exposes only the flush decision as output. Yosys
removes unrelated logic, including wait tracking that only affects readiness.
Remaining dependencies on external stall or control pins fail the model check.
The saved `policy.sv` and `policy.ys` show the specialization and pruning.

The resulting machine takes one logical step per **accepted word** after
synchronous reset, including for discarded words. The physical gold and gate
models keep their original control logic. Lean checks both against this
candidate, including during bubbles and stalls. Extraction can fail on an
unsupported handshake shape or state encoding even for equivalent designs.

**Independent policy correctness.** Equivalence alone can miss a shared bug.
For the example, the specification says to discard exactly IDs 1, 5, 9 and
so on starting at ID 0. Run the separate [Lean theorem](../tests/prove_equiv/PeriodicCorrect.lean)
on the saved proof from the repository root.

```sh
cat controller-proof/Equiv.lean tests/prove_equiv/PeriodicCorrect.lean > controller-proof/Periodic.lean
(cd proofs/lean_yosys && lake env lean -s131072 ../../controller-proof/Periodic.lean)
cargo test --test prove_equiv_cli transaction_controller -- --include-ignored
```

`Periodic.policy_correct` proves the decision for every preceding word list
and current payload by induction on the accepted history. `Periodic.gold_correct`
and `Periodic.gate_correct` apply it to the actual kill pins on every active
cycle without fairness. This example-specific theorem runs separately from
the generic CLI. Changing both parents to discard ID 2 modulo 4 preserves
equivalence but fails the independent check.

**Payload-dependent intent.** [DuplicateCorrect.lean](../tests/prove_equiv/DuplicateCorrect.lean)
does the same for controllers that cancel consecutive duplicates.
`Duplicate.policy_correct` proves that a word is canceled exactly when the
most recent accepted word exists and equals it, for arbitrary payload
histories, and `Duplicate.gold_correct` and `Duplicate.gate_correct` carry
that to both kill pins without fairness. Its lemmas describe the extracted
policy by its decisions only and never name a state component, because
extraction may order the policy registers differently between designs. When
both parents treat the reset value of the stored word as an accepted zero,
equivalence still passes and the check reports the counterexample `w = 0`
for the first word.

The same file then states the result on the external output stream.
`Duplicate.dedup` removes each word that repeats its predecessor and is
defined without reference to the policy. `Duplicate.survivors_correct` proves
that the survivors used by the generic proof equal `dedup` of the accepted
history. `Duplicate.gold_output` and `Duplicate.gate_output` conclude that
every retirement history of either parent is a prefix of the deduplicated
accepted history under any stall or wait schedule, without fairness, and
equals it once nothing is pending. The parents instantiate an identity
transport, so retired words are compared with accepted words directly.

**Optional ARCH reference.** Pass `--policy tests/prove_equiv/PeriodicPolicy.arch`
to use a separately authored [reference](../tests/prove_equiv/PeriodicPolicy.arch)
instead of extracting the gold policy. This also supports different handshake
expressions in the gold parent.

[DuplicatePolicy](../tests/prove_equiv/DuplicatePolicy.arch) shows why
an ARCH reference is useful. With inputs `[7, 7, 9, 7]`, it cancels only
ID 1. With `[7, 9, 9, 7]`, it cancels only ID 2. The regression adapts both
parents to this policy and stores the previous word inverted on one side.
Changing just the reference also fails even when the implementations agree.

**Reference interface.** For `--policy`, supply one concrete flat module with `clk`,
active-high synchronous `rst`, `data_in: in UInt<W>` matching the pipeline
and `discard: out Bool`. Use combinational logic and optional rising-edge
registers of type Bool, Bit or literal-width UInt with deterministic reset.
Each extracted or explicit reference register needs a same-width register, typed let or wire
in each parent named `policy_<name>` or, by default, `<name>`. For example,
`let policy_previous: UInt<16> = ~stored;` decodes an inverted register.
Lean checks these projections. The backend requires Yosys to preserve
the reference registers and expose their next-state equations.

[StalledController](../tests/prove_equiv/StalledController.arch) computes
readiness from the stall inputs. [WaitController](../tests/prove_equiv/WaitController.arch)
also tracks Capture validity and Buffer and Commit wait state. Both
parents allow concurrent words. The proof checks the state tracking at
reset and at every transition against the actual instance registers.

For each parent, Yosys flattens the emitted module and pipeline together.
Lean projects the instance pins and registers into the standalone pipeline
state. It checks the transition, clock and reset wiring, input and output
handshakes, payloads, state updates and flush equations using `bv_decide`.
Lean imports the extracted or supplied policy as a fifth model, `policy.smt2`. `Reference.faithful`
checks the extracted step function against its transition relation and
discard output for all states. Each top's `refinesRTL` proves reset,
one reference step per acceptance, unchanged projected state otherwise
and the actual cancellation decision. Each top’s `cancellation` theorem relates
the physical kill to its accepted history. Induction over accepted words proves
`implementsPolicy` and `refines` separately for each top. No controller, wiring or matching
cancellation premise is needed in the combined theorems.

- `Controlled.prefix_equivalence` compares external retirement histories
  with the expected survivors of equal accepted input histories. It needs
  the top transitions and reset convention, with no fairness premise.
- `Controlled.outcome` proves the cancellation count for each matched
  acceptance ID under fair progress, including continuous traffic.
- `Controlled.equivalence` proves identical canceled IDs and equal external
  output sequences after fair drain of equal finite input batches.

**Supported controller interface.** Each parent file defines one concrete
module with one direct pipeline instance, rising-edge `clk`, active-high
synchronous `rst`, matching UInt `data_in` and `data_out`, Bool
`in_valid`, `in_ready`, `out_valid`, `out_ready` and optional Bool control
inputs. The pipeline clock is named `clk`. Optional registers named `shadow_<net>` declare
induction goals equating their values to pipeline nets. Only the first
stage may receive a flush, and the proof checks that the remaining flush
conditions stay inactive. For later cancellation points use the conditional
standalone comparison above. Time-dependent decisions and arbitrary
protocol interfaces are outside this ingress contract.

The regression mutates reset, counting during stalls, phase selection,
extra flushes, wait tracking, readiness and output validity. With Icarus
Verilog installed it also exercises 128 accepted words per side, including
repeated payloads, and checks 96 retirements under varying stalls and waits.
Rebuild the saved SMT models and replay Lean from the repository root
with the following commands. Regenerate the proof after ARCH source changes.

```sh
(cd controller-proof && yosys -qs gold.ys && yosys -qs gate.ys && \
  yosys -qs gold_top.ys && yosys -qs gate_top.ys && yosys -qs policy.ys)
(cd proofs/lean_yosys && lake env lean -s131072 ../../controller-proof/Equiv.lean)
```

### Power-up independence of the controllers

`--power-up` runs a separate check on the two controller tops and nothing
else. It asks whether any register value from before reset can reach an
output. It does not compare gold with gate and needs no policy.

```sh
target/debug/arch prove-equiv --power-up \
  --gold tests/pipeline_stalled.arch --gate tests/pipeline_wait_control.arch \
  --gold-top tests/prove_equiv/StalledController.arch \
  --gate-top tests/prove_equiv/WaitController.arch --out-dir power-up-proof
```

**Theorem.** For each top, `GoldPower.independent` and `GatePower.independent`
take two runs `x` and `y` of the same flattened model. `Pair x y` requires
only that both follow the transition relation, that every input pin including
the reset has the same value in both runs on every cycle, and that the reset is at
its asserted level on the first N cycles. The states at cycle 0 are unrelated and arbitrary.
The conclusion holds on every cycle from N on: every output of the top and
the first-stage flush pin of the pipeline instance are equal, except that
`data_out` is only required to be equal whenever `out_valid` is high. There is no fairness premise, and
reset may be asserted again later.

**Reset length.** `--reset-cycles N` (default 1, at most 8) sets N. A design
whose state settles only on the second edge fails with the default and passes
with `--reset-cycles 2`. The refinement theorems of the previous section are
unchanged. Their `Run` leaves the state before its single reset edge free, so
they already cover longer resets, but they still require the policy state to
reach its reset value on one edge.

**Port names and outputs.** The top's own ports need no fixed names. The
clock and the reset are found by type, and the top must have exactly one
`Clock` input and one `Reset` input. Other inputs are Bool, Bit or UInt.
Every output must be Bool, Bit or a UInt of literal width, and every output
is compared, so a top may have outputs beyond the handshake. An output is
compared on every cycle unless it is paired with a valid:
`--power-up-when OUT=VALID` (repeatable, applied to both tops) compares
`OUT` only while the Bool output `VALID` is high. `VALID` must itself be
compared on every cycle. `data_out` is paired with `out_valid` when a top has
both names and no flag names `data_out`; a payload output under another name
is compared on every cycle until it is paired. The final report lists, per
top, what was compared and how. The ports of the pipeline itself keep the
fixed names of the previous section.

**Reset kind and level.** The reset port of the top may be any
`Reset<Sync|Async, High|Low>`. The declared level sets the value the premise
holds `rst` at, so an active-low top is held at 0. For `Reset<Async, ...>` the
proof is over the clocked model that Yosys `async2sync` builds: `rst` is
sampled once per cycle and a register under reset shows its reset value in
that same cycle. Assertion between clock edges, glitches on `rst` and release
timing (recovery and removal) are not modelled. Yosys moves each
asynchronously reset register to a generated net; the lemmas and reports
still use the source name, read back from the reset mux that drives it.
Only `--power-up` accepts these tops. The refinement proof of the previous
section still requires `Reset<Sync>`, so such a top can pass this check and
still be refused there.

**Generated relation.** Lean proves the theorem by induction with a relation
between the register states of the two runs. The compiler lists every
register Yosys kept in the flattened top, including those of the pipeline
instance, and requires each to be equal. The one exception is a parent
register declared with `guard`:

```arch
reg seen: Bool reset rst => false;
reg previous: UInt<16> guard seen reset none;
```

Here `previous` only has to be equal while `seen` is set in either run. The
annotation is read from the ARCH source; it does not appear in the emitted
SystemVerilog. A `reset none` register without `guard` must be equal
outright, so it is rejected unless reset happens to overwrite it. Pipeline
stage registers cannot carry a guard. The pipelines in the regression reset all of them.

The relation is only a proof device. `Pair`, `independent` and the output
clauses never mention it, so a wrong or missing `guard` can make the check
fail but cannot make it pass. Three groups of `bv_decide` lemmas carry the
proof, and a failure names the group and register:

| Lemma | Meaning of a failure |
|---|---|
| `settle_<reg>` | the register can still differ after N reset edges |
| `keep_<reg>` | a later step can make it differ, so the relation is not inductive |
| `observe` | an output reads state the relation leaves free, for example a guarded register while its guard is clear |

A failed lemma refutes the generated relation. Lean prints the two states
involved. It is not always a real dependence on power-up state:
an unreset register that is masked before use, or that nothing reads, is
rejected until it carries a `guard` that the proof can check.
The command exits nonzero and lists every failed lemma of both tops, for
example `NOT PROVED GatePower.settle_seen_n`.

**Searching for a real difference.** For each top with a failed lemma the
command then looks for a run in which a compared output really differs. It
instantiates the flattened top twice on shared inputs, leaves both power-up
states free, holds reset high for the first N cycles and low afterwards, and
asks `yosys-smtbmc` with z3 for the first later cycle that breaks one clause of
the property. The clauses are generated from the same list as the Lean
statement.

```text
IMPACT Gold: transport.kill_a of StalledController differs in cycle 1, waveform power-up-proof/gold_impact.vcd
IMPACT Gold: at the ports, out_valid differs in cycle 4, waveform power-up-proof/gold_impact_port.vcd
```

In the waveform the two copies are `a` and `b`. When the internal kill pin
differs first, a second search compares only the ports. The other outcomes are
`no compared output ... differs within D cycles after reset`, which is bounded
and inconclusive and is what an unguarded but masked register gives, and
`no search, <reason>`. The search is a diagnostic: it never changes the
verdict or the exit status. `--trace-depth D` sets the bound after reset
(default 20) and `--no-trace` skips it. It does not say which register caused
the difference; the failed lemma names the candidates.

**With the refinement proof.** The two checks are independent, and a design
should pass both. Refinement still requires the projected policy state to
equal its reset value after one edge, so it rejects a guarded policy register
as written. Decode it through its guard to satisfy both proofs:

```arch
let policy_previous: UInt<16> = seen ? previous : 0;
```

The regression covers an unreset `seen` flag in both tops and in inverted
form (rejected), a guarded and an unguarded unreset `previous`, a guard that
does not cover the read, an unreset flag under a two-edge reset, a free register that corrupts `data_out` only while
it is valid or only while it is invalid, and a two-edge reset. It also
replays saved proofs with the `data_out` clause removed, with its
`out_valid` qualification removed and with the guard mask removed, and
checks that each change flips the result. A further test renames the clock,
reset and outputs of both tops, releases the renamed reset in a saved proof
(rejected), exports the guarded word as an extra output with and without its
pairing (proved, rejected with the output named), and checks the rejected
pairings and a second reset input.

```sh
cargo test --test prove_equiv_cli power_up -- --include-ignored
(cd proofs/lean_yosys && lake env lean -s131072 ../../power-up-proof/PowerUp.lean)
```

## Power-up search for plain modules

`arch prove --power-up` searches one module for an output that depends on
power-up state. It is a bounded search with Yosys and z3. It does not use Lean
and it is not a proof: finding nothing only covers the searched depth.

```sh
target/debug/arch prove --power-up tests/prove_power_up/SmallCache.arch \
  --valid entry=hit --trace-depth 8
```

```text
POWER-UP SmallCache: two copies receive the same inputs from different power-up states. Reset rst is high in the first 1 cycle(s), counted from 0, and low afterwards.
POWER-UP SmallCache: comparing 4 output(s), of which entry while hit is high.
POWER-UP SmallCache: no compared output differs within 8 cycles after reset. This search is bounded. It is not a proof.
```

The command builds every given file, flattens the selected module and
instantiates it twice on shared inputs. Registers and memories start
unconstrained in both copies. An `init` value is not a reset, so it is
ignored here. Reset holds for the first `--reset-cycles` edges
(default 1) and stays released afterwards. Each output must then be equal in
the two copies. `--trace-depth` sets how many cycles after reset are searched
(default 20). Pass `--top` when the input holds several modules; instances of
modules from the other files are included.

When an output differs the command names it with the cycle and a waveform,
removes it from the comparison and searches again, for at most eight outputs.
It then exits with an error:

```text
POWER-UP SmallCache: data while ready is high differs in cycle 1, waveform kept/smallcache_powerup0.vcd
Error: 1 output(s) of SmallCache depend on power-up state; no other differs within 8 cycles after reset
```

In the waveform the two copies are `gold` and `gate`. Without `--out-dir`
the waveform is copied to a kept temporary directory.

**Which outputs count, and when.** An output is compared in every cycle
unless it has a qualifier:

- `--valid PORT=SIGNAL` compares `PORT` only while `SIGNAL` is high.
  `PORT=!SIGNAL` compares it while `SIGNAL` is low. `SIGNAL` is a one-bit port
  or internal signal of the selected module, read from the first copy.
- A registered output declared with `guard g` is compared only while `g` is
  high. `--valid` for the same port replaces this.

A `guard` on an internal register does not qualify any output. A data output
that is driven straight from unreset storage, such as `entry` above, differs
at once unless it is qualified.

**Input assumptions.** Every `assume name: expr;` of the top module
constrains the inputs of both copies in each cycle outside reset, and the
report lists the names. An assumption inside an instantiated module is not
used, because it speaks about signals that the design around it drives; the
report lists those as `not assuming Module.name`. Without one the search is free to drive any input
sequence. `tests/prove_power_up/TwoSlotQueue.arch` passes only because it
assumes that the environment never pops while empty. The assertions of the
design itself are ignored.

An assumption is one condition on the current cycle, optionally written
`a |-> b`. A rule over several cycles keeps its history in a
[`ghost` block](ARCH_HDL_Specification.md), which the search keeps in both
copies although synthesis skips it.
`tests/prove_power_up/GhostRule.arch` reads an unreset register only after
the first write, and its ghost register records that a write happened. The
command refuses an assumption with `|=>` or `$past` instead of dropping it.

**A clean result is checked for being empty.** Before comparing, the command
asks for one run that satisfies the assumptions up to the last searched cycle,
and one run in which each qualifier holds. If there is none it stops with
`no run of M satisfies its assumptions` or `S is never high within the
searched depth`, because nothing would have been compared.

**Limits.**

- The module needs exactly one `Clock` input and one `Reset` input. Every
  register steps on the rising edge of that clock in the model, so the command
  refuses a design with a register on the falling edge and any input module
  that has a clock output. A clock derived in another way is not detected and
  is not modelled correctly.
- The search stops after 60 seconds per run. An exhausted search over even a
  small memory grows quickly with depth, so lower `--trace-depth` for
  memories. Building the model stops after 300 seconds, which large memories
  reach.
- Reset is not asserted again after it is released.
- Qualifiers come from the command line or a registered output's `guard`.
  There is no per-element guard, so the qualifier for a memory read has to be
  a signal that already exists in the design.

`cargo test --release --test prove_cli power_up -- --include-ignored` runs the
regressions. They mutate the cache to return its entry on a miss and remove
the queue's assumption, and require both to be reported.

## A FIFO and a linked-list queue deliver the same stream

```sh
target/debug/arch prove-equiv --gold tests/fifo_queue.arch --gate tests/linklist_queue.arch
cargo test --test prove_equiv_cli queue_stream -- --include-ignored
```

When one file holds a single-clock `fifo` and the other a linklist queue of
the shape described below, `prove-equiv` compares the words they deliver. The
two are not compared cycle by cycle: the FIFO pops in the cycle of its
handshake and the linklist answers a delete two cycles later.

**Events.**

| | accepted word | delivered word |
|---|---|---|
| `fifo` | `push_data` when `push_valid && push_ready` | `pop_data` when `pop_valid && pop_ready` |
| linklist | `insert_tail_req_data` when `insert_tail_req_valid && insert_tail_req_ready` | `delete_head_resp_data` when `delete_head_resp_valid` |

**Theorem.** Take any run of the FIFO from reset and any run of the linklist
from reset. `QueueStream.same_stream` states: if the two accepted streams
agree, then the two delivered streams agree. Two streams agree when, for any
two cycle counts, the words one has produced so far are a prefix of the words
the other has produced so far. `QueueStream.same_word` reads this by
position: the k-th delivered word is the same on both sides once both have
delivered it.

The two runs have separate cycle counts and are unrelated except through that
hypothesis. Nothing is assumed about inputs matching in any cycle, about when
either side is offered words, or about when either sink takes them.

Linklist responses are counted from the second cycle after reset.
`no_early_response` states that the first cycle carries none, so no delivery
is left out.

Three further statements:

- `same_contents`: after equal accepted lists, delivered words followed by
  stored words are equal on both sides.
- `drained`: after equal accepted lists, two empty queues have delivered equal
  lists.
- `fifo_catches_up`: if the FIFO's sink is fair and the FIFO has accepted what
  the linklist accepted, the FIFO eventually delivers everything the linklist
  has delivered.

**How it is proved.** The generated file `Equiv.lean` holds the FIFO proof
and the linklist proof that `arch prove` produces, each against its own
exported model, followed by
[QueueStream.lean.in](../proofs/lean_yosys/Prove/QueueStream.lean.in). Both
proofs end in `accepted = delivered ++ stored`. The comparison is
`YosysLean.Fifo.agree_delivered`: two lists that are each a prefix of agreeing
lists agree. It adds no solver obligation, and its strength is that of the
two per-design theorems. Depth does not enter the statement, so the two
depths may differ. The word widths must be equal.

**Not claimed.** The reverse of `fifo_catches_up` is not proved, because the
linklist has no fairness theorem. No statement relates the two designs'
ready signals, status flags, latency or throughput.

**Regression.** Four RTL changes on each side are rejected with a
counterexample in that side's step law: on the FIFO an inverted word, accepting when full, swapped
neighbours at the output and a read pointer that does not advance; on the
linklist an inverted word, the old free-count update, a wrong successor and
`full` tied low. The `full` change changes no delivered word. It is rejected by
the linklist's status conjunct, and with that conjunct removed the stream
theorem still checks on the changed RTL. A ninth change makes the linklist
raise `delete_head_resp_valid` in the cycle after reset; only
`no_early_response` rejects it. Five changes to the statement are
also rejected: dropping the hypothesis on accepted words, counting an offered
word as accepted on either side, counting a valid FIFO word as delivered
without `pop_ready`, and reading the linklist response inverted.

The proof takes about 3 seconds for the two depth-4 fixtures, and about 10
seconds for `tests/axi_dma/S2mmFifo.arch` (depth 16) against
`tests/cvdp/hw_task_queue.arch` (depth 8), both 32 bits wide.

## Latency-aligned FP32 pipelines

Give `arch prove-equiv` two ARCH files to compare fixed-rate data streams.
The directory form below still selects BufMgr. Run from the repository root.

```sh
cargo build --bin arch
target/debug/arch prove-equiv \
  --gold tests/formal/pipelined_fma_equiv.arch \
  --gate tests/formal/pipelined_fma_wrong_latency_refutes.arch \
  --gate-staged-ops --out-dir fma-proof
target/debug/arch prove-equiv \
  --gold tests/fp_v1/FpPipe.arch --gate tests/prove_equiv/FpPipe3.arch
cargo test --test prove_equiv_cli -- --include-ignored
```

Each side has one independent top. Omit `--top` when the names differ.
The default emission uses the compiler's ordinary combinational operators
and output registers. `--gate-staged-ops` uses the same lowering as
`arch build --staged-ops` on the candidate and requires at least one staged
operator. Both sides use the default RISC-V FP profile.

| Comparison | Output | Reference cycle | Candidate cycle |
|---|---|---|---|
| FMA cascade and staged FMA | `y` | k + 6 | k + 6 |
| FMA output registers | `z` | k + 6 | k + 5 |
| FpPipe and FpPipe3 | `y_out` | k + 2 | k + 3 |

The second FMA fixture intentionally fails its own **same-cycle** assertion
between `y` and `z`. This command compares corresponding output ports across
two designs at the offsets above. It never assumes the fixtures' assertions.
For `FpPipe`, the multiply samples both operands at k and the add samples
`b_in` again at k + 1. The third stage delays the completed sum by one cycle.

### Proof contract

[`Equiv.latency`](../proofs/lean_yosys/Prove/Latency.lean.in) proves
bit-for-bit equality at the aligned cycles for **every** natural number k,
including NaN encodings and signed zeros. Both traces satisfy their own
imported transition relation on every edge. Reset stays inactive, initial
register contents are arbitrary, and corresponding inputs match each cycle
but may change freely between cycles. The first comparison is after each
pipeline fills. Reset behavior, pre-fill outputs and IEEE arithmetic
correctness in isolation are outside this theorem.

Use one unparameterized `pipeline` or registered-output `module` per file,
with rising-edge `clk`, active-high synchronous `rst` and matching FP32 data
ports. Every edge carries a sample. Stalls, waits, flushes, forwarding and
user submodules are unsupported. For pipelines the comparison offset is the
stage count. For modules each output uses its own declared register latency.
The command reads these offsets before lowering, then checks the resulting
RTL independently. Both designs must use the intended latency convention.

The Lean tactic follows register equations backwards from each output,
proves reset and valid mux selections, and matches arithmetic expressions
using congruence. It caches proofs for shared subexpressions. Different
algebraic implementations may require additional lemmas. Failure to align
produces no bit-level assignment, so it does not establish a reachable
counterexample and no [trace search](#when-a-proof-fails-checking-the-obligation-from-reset) runs. The proof relies on the
compiler, Yosys and SMT import for correspondence to the source. The
FP32 regression checks for a kernel proof without native evaluation or
`sorryAx`.

With a fresh `--out-dir`, both SV files, Yosys scripts, SMT models and
`Equiv.lean` are retained. Replay the first example's models with
`(cd proofs/lean_yosys && lake env lean -s131072 ../../fma-proof/Equiv.lean)`.
Rerun the CLI after any source changes. The tests also compare a five-cycle
reference to a six-cycle staged FMA, then corrupt a staged exponent register.
Other mutations skip a stage or change operands in the add and both FMA ports.

## Sequential equivalence for BufMgr

Compare two ARCH source directories from the repository root.

```sh
cargo build --bin arch
target/debug/arch prove-equiv \
  --gold tests/prove_equiv/read_first --gate tests/buf_mgr \
  --top BufMgr --backend lean --out-dir equiv-proof
cargo test --test prove_equiv_cli -- --include-ignored
```

The [gold fixture](../tests/prove_equiv/read_first) contains the six ARCH
sources from `tests/buf_mgr` at `308722cc5` (#1222). The
[gate design](../tests/buf_mgr) introduced in `f544e6e6c` (#1223) delays
writes and forwards matching reads. Each directory contributes its immediate
`.arch` files in sorted order. Both sides are compiled independently with
the current compiler. Replay needs neither Git history nor generated SV in
the source directories.

The first profile supports these two implementations of the 256-queue,
16,384-slot BufMgr with their default parameters and exact ports. It uses
their internal signal names, memory layout and allocator equations. The
gold DataMem must declare `write: read_first;`. Lean checks that the gate
DataMem never reads and writes the same address on one edge. A different
architecture can require a new profile even when its outputs match.

### Theorem and assumptions

[`Equiv.sequential`](../proofs/lean_yosys/Prove/BufMgrEquiv.lean.in)
quantifies over two traces satisfying their own imported RTL transition
relations. Both take a synchronous reset on the first edge and leave reset
inactive thereafter. Drive identical request valids, queue numbers and
enqueue data each cycle. Clock edges advance the models in lockstep.
No fairness, initial SRAM equality or minimum free space is assumed.

On every cycle after the reset edge, **including setup**, the two traces agree on
`init_done`, `free_count_out`, `enqueue_ready`, `dequeue_ready` and
`dequeue_resp_valid`. They agree on all 128 bits of `dequeue_data` whenever
the response is valid. The theorem leaves invalid payloads unconstrained.

1. Each side proves its [control equations](../proofs/lean_yosys/Prove/BufMgrControl.lean.in)
   from its own Yosys model. Induction relates every queue count, the free
   count and the prefetch pipeline, establishing equal acceptance each cycle.
2. The [history proof](../proofs/lean_yosys/Prove/PoolHistory.lean.in)
   gives each response a per-queue ordinal. Equal accepted histories and
   occupancy imply equal response ordinals even for repeated payloads.
3. The gold response's originating enqueue determines the gate response
   at that same ordinal. The fixed two-cycle response latency aligns both
   responses in time.

Omit `--out-dir` for temporary files. A fresh output directory retains
`gold` and `gate` SV, Yosys scripts and SMT models plus `Equiv.lean`.
To recheck the retained models after the first build, run
`(cd proofs/lean_yosys && lake env lean -s131072 ../../equiv-proof/Equiv.lean)`.
The trust boundary is the same as for `arch prove` above.

The regression mutates forwarded data, pending write validity, enqueue
readiness and the reference free count during setup. Each mutation must
reach Lean and fail a bit-vector proof. A failed proof may involve an
unreachable state or an abstract memory read. It does not by itself
establish a reachable counterexample.
The [check from reset](#when-a-proof-fails-checking-the-obligation-from-reset)
is not run for these failures, because Lean marks them as potentially spurious.

## Banked BufMgr shared queues

Run from the repository root. Use a fresh output directory or omit
`--out-dir` for a temporary proof.

```sh
cargo build --bin arch
target/debug/arch prove tests/buf_mgr/*.arch --top BufMgr --ram DataMem --out-dir banked-proof
cargo test --test prove_cli buf_mgr_banked -- --include-ignored
target/debug/arch sim tests/buf_mgr/*.arch --tb tests/buf_mgr/buf_mgr_tb.cpp
verilator --cc --exe --build --top-module BufMgr --Mdir /tmp/bufmgr-vl tests/buf_mgr/*.sv "$PWD/tests/buf_mgr/buf_mgr_vl_tb.cpp"
/tmp/bufmgr-vl/VBufMgr
```

This profile verifies the default [BufMgr](../tests/buf_mgr/buf_mgr.arch)
with 256 queues sharing 16,384 slots. The CLI flattens the parent, setup
counter, three queue metadata files, 128-bit data RAM, 14-bit link RAM and
both 8,192-entry free-list banks. The link RAM must have a **one-cycle**
synchronous read. The payload RAM and both free-list banks retain their
two-cycle reads. DataMem needs one read and one write per cycle at
different addresses. Its mixed-port collision policy can be unspecified.
`Pool.collision_free` checks the flattened DataMem enables and addresses
in every state, independently of reset, queue occupancy or traffic.
The profile relies on these instance names, dimensions and internal signals.
It emits `buf.sv`, `buf.ys`, `buf.smt2` and `BufMgr.lean`.

### Using the handshake

- Assert synchronous reset on the first rising edge, then keep reset inactive.
  The next 16,384 edges populate the two banks and clear all queue counts.
  Initial memory contents are arbitrary. `init_done` marks completion of setup.
  Wait for `enqueue_ready` before counting a transfer. The first slot takes
  three more cycles to reach the prefetch buffer.
- A transfer occurs on a rising edge with both valid and ready high. Retry
  rejected requests. Enqueue and dequeue can transfer together. An empty
  queue cannot pop a word arriving on that edge. At full capacity,
  `enqueue_ready` is true exactly when a dequeue transfers on that edge.
  This introduces a combinational path from the dequeue request to enqueue
  readiness. Drive valid independently of ready to avoid feedback.
- Every nonempty queue is ready to pop, including the queue selected on
  the preceding edge. The registered successor bypasses the head file
  while the file is updated. If a push replaces the last word on a pop,
  the allocated slot becomes the new head. Each accepted pop at cycle
  `j` produces a valid response at `j+2`. The consumer must sample every
  valid response because the interface has no response backpressure.
- **Fairness** applies only to eventual delivery. For each nonempty cycle
  of queue `q`, the environment must present a valid dequeue request for
  `q` then or later. A queue that the environment ignores forever can
  retain its words forever.

### Sustained same-queue throughput

[`Pool.sustained`](../proofs/lean_yosys/Prove/BufMgrRate.lean.in) proves one
accepted enqueue and one accepted dequeue per cycle for a burst of any
length, with a valid response every cycle starting two cycles later.
After the reset and setup sequence above, the selected queue must start
nonempty. Assert both valid signals and select that queue throughout the
burst. Payloads may vary or repeat. **Zero free slots are sufficient.**
The proof derives readiness and preserves the initial queue depth and free
count. It needs no assumption about prefetch state or earlier traffic.

When the prefetch buffer has a slot, the enqueue takes it and the departing
head returns to the free ring. Otherwise an accepted pop can supply the
enqueue directly. In that case the old head becomes the destination tail,
with no free-ring insertion or removal.

Each accepted enqueue puts the allocated address and payload in a one-entry
pending-write buffer. On the next edge the buffer commits to DataMem, even
if no new enqueue arrives. A pop matching the pending address suppresses
the SRAM read and forwards the pending word through two response stages.
A simultaneous enqueue replaces the buffer after the pop samples it. Thus
repeated singleton exchanges return the preceding word on each response.
A singleton pop also skips the unused successor read.

Lean models the logical word at an address as the pending payload on a hit
and the SRAM contents otherwise. `Pool.storageStep` proves the update and
the outgoing read against that model at arbitrary addresses. The history
and throughput proofs use the same logical memory.

`Pool.full_exchange` also covers different source and destination queues.
At full occupancy it proves the ready condition, unchanged full occupancy
on an exchange, the new word in the reused slot, and the old word on the
response two cycles later. If no pop is accepted, a full pool rejects the
enqueue. An enqueue without a pop can still wait for prefetch when stock
is low. The independent `Pool.enqueue_ready` bound for four or more free
slots after priming continues to hold.

These are cycle-level guarantees. Physical timing closure depends on the
memory implementation and the path from the selected head to the write port.

### Proof coverage

[BufMgr.lean.in](../proofs/lean_yosys/Prove/BufMgr.lean.in) imports all seven
memories as SMT arrays. Lean represents each as a total function and checks
updates at symbolic addresses. The proof tracks the logical head through
the registered successor bypass and checks the four prefetched slots and in-flight
bank reads against the free ring. `Pool.allocator_ready` proves that with
a free slot and no reset, enqueue is ready now or within three more edges.

Both sizes use [the same history proof](../proofs/lean_yosys/Prove/PoolHistory.lean.in).
For arbitrary execution lengths, free slots plus the sum of all queue counts
equals the pool capacity. Distinct queues cannot own the same slot. For
each queue, accepted words equal the ordered responses followed by the
words still queued. Responses are attributed to their pop cycle, so the
identity includes the corresponding responses two cycles later. Ghost
ordinals distinguish identical words. Every output has a unique input
origin, and under fairness every accepted ordinal produces exactly one
matching response. These claims concern accepted requests only.

The mutation regression requires proof failure for incorrect bank selection,
a flipped payload MSB, a corrupted successor pointer, a reintroduced
same-queue stall, a disabled successor bypass, reduced prefetch depth
and an incorrect count increment. Further mutations disable direct allocation,
corrupt the reused address, recycle a reused slot twice, drop a pending
write, forward the wrong word, misalign the bypass or enable a conflicting
SRAM read even when the response mux masks it. Because `bv_decide` treats symbolic memory
reads as opaque, a failed proof can report a potentially spurious counterexample.
The regression tests rejection and does not claim a reachable trace for every
mutation. The native and Verilator testbenches independently check all four
payload limbs against the same per-queue reference model. Each simulator
runs 32,768 consecutive paired transfers at each of depths 1, 2 and
16,380 through 16,384. With the pool full, it also moves one word to
another queue and replaces that singleton 4,096 times. It then alternates
forwarded and SRAM responses, drains a pending write across an idle cycle,
empties the pool and tests randomized traffic.

## BufMgrSm shared queues

Run from the repository root with a fresh output directory.

```sh
cargo build --bin arch
target/debug/arch prove tests/buf_mgr_sm/*.arch --top BufMgrSm --ram DataMemSm --out-dir pool-proof
cargo test --test prove_cli buf_mgr_sm -- --include-ignored
target/debug/arch sim tests/buf_mgr_sm/*.arch --tb tests/buf_mgr_sm/buf_mgr_sm_tb.cpp
```

This profile targets the [small buffer manager](../tests/buf_mgr_sm/buf_mgr_sm.arch)
with four queues and sixteen shared 32-bit words. The CLI flattens the actual
parent and all three latency-one SRAMs. `--ram` names the payload store
(`dmem`). The next-pointer store (`nptr`) and circular free list (`flist`)
are part of the same proof. It depends on the default sizes, instance names,
and internal state of this implementation.

### Interface and assumptions

- Sample synchronous reset on the first edge and keep it inactive thereafter.
  Setup writes the sixteen free slots in order. No transfer is accepted during
  those sixteen cycles. Arbitrary initial SRAM contents are allowed.
- Enqueue and dequeue each transfer on `valid && ready`. The new
  `enqueue_ready` and `dequeue_ready` outputs describe capacity and the
  selected queue **before** the edge. Retry a rejected request. A full pool
  blocks enqueue even on a pop edge. An empty queue blocks dequeue even on
  a push edge. Both transfers can otherwise happen together on the same queue.
- Each successful dequeue at cycle `k` produces a valid response at `k+2`
  for that request's queue. There is no response backpressure pin. The
  consumer must sample every valid response.
- Only eventual delivery requires fairness. For the queue being proved, at
  every nonempty cycle there must be a current or later dequeue request for
  that queue. No deadline, fairness of enqueues or fairness of other queues
  is assumed. A permanently unserviced queue can retain its data indefinitely.

### What Lean checks

[The RTL lemmas](../proofs/lean_yosys/Prove/BufMgrSm.lean.in) use
`bv_decide` for reset, setup and arbitrary active edges. The logical SRAM
view includes forwarding while an allocated slot is still in flight.
[The history proofs](../proofs/lean_yosys/Prove/PoolHistory.lean.in)
then induct over the actual transition relation for arbitrary execution lengths.

- `Pool.capacity` and `Pool.layout` prove that the free count plus the four
  occupancies equals 16, live slots are distinct and disjoint from free
  slots, and head, tail and every interior link match the queue order.
- `Pool.conservation` proves that each queue's accepted payload history is
  its response history followed by the payloads still stored in that queue.
  A prefix ending before `k` counts responses for dequeues before `k`,
  including their two-cycle delay. `Pool.occupancy` is the count identity.
- `Pool.response`, `Pool.origin` and `Pool.payload` connect the output pins
  to accepted transactions. `Pool.fifo_order` and `Pool.exactly_once` use
  the queue number and acceptance ordinal as a ghost ID, so repeated words
  remain distinct. Safety holds without fairness.

The previous response path sampled the live SRAM output when the delayed
valid bit arrived. Two consecutive dequeues could therefore report the second
word twice. The current design registers the matching reply, forwards pending
writes and accounts for queue ownership at acceptance. The testbench checks
this case, singleton replacement, full and empty requests and 20,000
deterministic randomized cycles. The proof regression mutates the response
timing, data write, link address, slot recycling and response validity.

To replay a saved proof after an RTL edit, rerun both commands below.
For ARCH source edits rerun `arch prove` to emit fresh RTL.

```sh
(cd pool-proof && yosys -qs buf.ys)
(cd proofs/lean_yosys && lake env lean -s131072 ../../pool-proof/BufMgrSm.lean)
```

## Pipelines

```sh
cargo build --bin arch
target/debug/arch prove examples/simple_pipeline.arch
target/debug/arch prove examples/cpu_pipeline.arch --defs examples/cpu_pipeline.defs.lean
target/debug/arch prove tests/cvdp/pipelined_adder_32bit.arch \
  --defs tests/cvdp/pipelined_adder_32bit.defs.lean
target/debug/arch prove tests/pipeline_stalled.arch --out-dir pipe-proof
```

The [generated proof](../proofs/lean_yosys/Prove/Pipeline.lean.in) uses
`bv_decide` to check reset and every stage's update against the Yosys
transition relation for arbitrary register and input values. The
[history proof](../proofs/lean_yosys/YosysLean/Pipeline.lean) composes the
stages and inducts over cycles. For every finite prefix after a reset edge,
while reset remains inactive, it proves

- `conservation` gives **accepted = retired + pending + flushed** by count.
- `balance` also accounts for every payload with multiplicity, including repeats.
- `ordered_payloads` says retired words followed by pending words (oldest
  first) form an ordered subsequence of the accepted words.
- `lossless` gives exact list equality if no valid word was flushed.

Acceptance samples a valid source when the first stage can advance.
Retirement samples a valid last stage when it can advance. A blocked
stage holds its word and sends a bubble. Backpressure propagates upstream.
A flush cancels the target's **next** occupant. For example, if the stage
holds A and advances while B arrives, A moves on and B is canceled. If
stalled, the same flush cancels A instead. An empty slot costs nothing.
A word can be accepted and immediately flushed. The history counts each
cancellation from the stage equations, independently of any count deficit.
These safety results require no fairness or input stability. A permanent stall can
prevent delivery. Invalid data bits, including erasure on `clear`, are outside
the payload guarantee.

| Pipeline | Payload contract |
| --- | --- |
| Registered copies, including `SimplePipe` and `StalledPipe` | Every bit from the UInt input through the output, plus any direct final valid assignment |
| Any pipeline without wait stages, with `--defs FILE` | Whatever `FILE` defines as the word in each stage. See below |

#### Describing a computing pipeline with `--defs`

A pipeline whose stages compute has no payload the CLI can infer, and
without `--defs` it is refused. `--defs FILE` passes Lean definitions kept
beside the design that say which word each stage holds. The compiler knows
no design by name. For an `n`-stage pipeline the file defines, over the
imported `State` and its `n_<signal>` accessors:

| Name | Type | Meaning |
| --- | --- | --- |
| `Word` | a type | The word a transaction carries |
| `source` | `State → Packet Word` | The word offered to the first stage and whether it is valid |
| `data0` .. `data{n-1}` | `State → Word` | The word stage `i` holds, expressed in the final word's terms |
| `datapath` | `State → State → Prop` | Extra facts about one clock step, proved with the stage links (`True` if none) |
| `stall{i}` (optional) | `State → Bool` | Stage `i`'s own stall condition, when the source expression is outside what the CLI translates |

Helper definitions are allowed. The same four theorems are then proved
about that word. Lean checks each definition against the RTL, so a file
that misdescribes a stage fails, as the test does with a sum that is off
by one. **The file is part of the claim.** The `PROVED` line names it,
and a definition that says little (a one-bit `Word`, a `datapath` of
`True`) proves correspondingly little.

The file may hold only `def` and `abbrev` declarations, each starting its
own line. Proof text, `sorry`, axioms, attributes, notation, macros,
options, strings and block comments are rejected before Lean runs. The
definitions are emitted inside their own namespace, so a helper cannot
replace a name the generic proof uses. After Lean succeeds, the axioms it
reports are checked against a fixed list.

Two files ship as examples:

| File | Word |
| --- | --- |
| [cpu_pipeline.defs.lean](../examples/cpu_pipeline.defs.lean) | PC, destination and write intent through writeback. `datapath` adds decode operand capture, forwarding, addition, writeback data and suppression of invalid writes. `stall1` is the load-use hazard |
| [pipelined_adder_32bit.defs.lean](../tests/cvdp/pipelined_adder_32bit.defs.lean) | For each `start`, the full 33-bit unsigned sum including carry, reconstructed at each stage from partial bytes and remaining operands. `datapath` says `done` agrees with final validity |

The CPU file follows the example's hazard and ALU equations. It does not
establish ISA correctness or model an external register file. Without
`--defs` the CLI infers a chain of one direct register copy per stage,
with a direct final output. Widths can be literal or a constant parameter
with a literal default (2–1024 bits). The first stage can assign `valid_r`
explicitly, otherwise every advancing cycle accepts a word. Stall, flush
and valid conditions support Bool inputs, literals and `not`, `and`, `or`.
Use one rising-edge clock and one reset. Forward directives and additional
payload transformations need separate contracts.

### Exactly once with ghost transaction IDs

Every supported pipeline proof assigns each accepted transaction its
zero-based post-reset acceptance cycle as a Lean `Nat`. At most one
transaction enters per edge, so IDs are unique, can have gaps and never
wrap. No ID port or hardware register is added.

The [ghost proof](../proofs/lean_yosys/YosysLean/Ghost.lean) derives a
shadow register for each stage from the same `Link` facts checked against
the RTL. A stall holds the ID. An advance copies the entering ID. A flush
records the candidate ID only if valid. This distinguishes a stalled
occupant from its replacement on a simultaneous transfer and flush.

- `ghost_conservation` proves that for each ID and every prefix, the sum
  of its retirement, cancellation and pending counts is one if accepted
  in that prefix and zero otherwise. This excludes duplication, invention,
  disappearance and both retiring and flushing an ID. It requires no fairness.
- `ghost_order` proves that retired IDs followed by pending IDs are a
  subsequence of accepted IDs, even when all payloads are equal.
- `ghost_erasure` maps IDs back to their source payloads in retirement,
  pending and cancellation lists for the registered payload contracts.
  For workers and request/response designs, it checks completion validity.
  The [request/response proof](#request-wait-and-writeback) also connects
  the request and sampled response to that same ID. Standalone workers
  have no request/reply pair and retain separate register checks.
- `exactly_once` adds progress under the applicable fairness assumptions
  below. For every accepted ID there is a finite prefix after which its
  retirement count plus cancellation count remains one forever and its
  pending count remains zero. This allows valid cancellations. For workers
  and request/response pipelines only retirement is possible.

The [repeated-value regression](../proofs/lean_yosys/GhostRegression.lean)
accepts four copies of 7. ID 0 retires as ID 1 is flushed on entry. ID 2
stalls and is flushed in place. ID 5 retires. Assigning every transaction
ID 0 leaves the payloads unchanged but gives four outcomes to ID 0.
The CLI regression also mutates the generated WaitControl proof to reuse
ID 0 and checks that Lean rejects it.

```sh
target/debug/arch prove tests/pipeline_wait_control.arch --out-dir ghost-proof
(cd proofs/lean_yosys && lake env lean GhostRegression.lean)
```

### Delivery under fairness

For the registered pipelines above, `eventual_delivery` proves that every
finite prefix of accepted words eventually appears as a prefix of retired
words. New arrivals can continue indefinitely. Two hypotheses matter.

- For each occupied stage at cycle i, some cycle j ≥ i has its effective
  stall deasserted. This includes downstream backpressure. A ready pulse
  that leaves another stall asserted need not unblock the stage.
- No valid transaction is canceled during the run. Flushes targeting
  empty slots are harmless. With cancellations the unconditional safety
  results still apply.

Lean proves each stage eventually transfers its input prefix, then composes
these results. There is no fixed cycle bound. The fairness requirement is
automatic for stages that never stall.

### Variable-latency wait stages

```sh
target/debug/arch prove tests/pipeline_wait_stage.arch --out-dir wait-proof
target/debug/arch prove tests/pipeline_log_wait.arch
target/debug/arch prove tests/pipeline_multi_wait.arch
target/debug/arch prove tests/pipeline_wait_worker.arch
target/debug/arch prove tests/pipeline_wait_back_to_back.arch
```

Each top-level `wait until` or `do ... until` in the waiting stage has its
own numbered phase. Zero means idle. The [machine proof](../proofs/lean_yosys/Prove/WaitMachine.lean.in)
checks reset, legal phase encodings, exact transitions and register updates
against generated RTL. It covers both ways of reaching the next wait.

- On dispatch, the first guard is tested immediately. A true guard skips
  the first `do` body and runs the statements following that wait. A false
  guard runs the body and enters phase one.
- In a numbered phase, a `do` body runs on each edge, including the edge
  on which the guard succeeds. Intervening assignments run on success.
  The next phase tests its own guard on a later edge. Assignments read
  pre-edge values and the last enabled write to a register wins.

**Fairness.** For every cycle i in a nonzero phase p, the guard for p must
be true at some cycle j ≥ i. Guards can pulse on different cycles. There
is no latency bound and no readiness obligation during idle cycles.
In `MultiWait`, for example, `permit`, `issue_ready` and `mem_valid` can each
arrive separately. A pulse of `mem_valid` before the response phase does
not discharge a later wait for data.

The [progress proof](../proofs/lean_yosys/YosysLean/Pipeline.lean) uses the
finite number of remaining phase encodings. While a guard is false the
phase holds. Once it succeeds, the FSM returns to idle or advances to a
strictly higher phase. This proves eventual completion even if each wait
takes an arbitrarily long finite time. For pipelines with one waiting stage, `starvation` proves
that if a pending guard stays false forever, retirement remains behind
the accepted count at that point. Safety and starvation require no
fairness. All results assume reset at the start and no later reset.

#### Request, wait and writeback

The [three-stage proof](../proofs/lean_yosys/Prove/WaitPipeline.lean.in)
infers a registered UInt request, one waiting stage with a final UInt
input capture, and registered writeback with direct data and optional
valid outputs. Request and response widths may differ.

When Fetch holds A, the idle FSM can dispatch A and accept B on one
edge. B stays in Fetch until A completes. DataAccess clears its output valid bit
while waiting. The proof checks that Writeback sees a bubble on those edges.

- `dispatch_order` gives accepted addresses as dispatched addresses
  followed by any address still in Fetch.
- `outstanding` counts one outstanding request across the entire sequence
  of waits, regardless of the number of completed intermediate phases.
- `ordered_payloads` gives sampled responses as retired words followed by
  pending valid words. `conservation` accounts for every accepted request.
- `response_delivery` proves retirement of sampled data without fairness.
  Under the fairness assumption, `eventual_delivery` proves that each
  accepted prefix dispatches in order, receives one response per request
  and has those responses retired in order.

The [payload provenance proof](../proofs/lean_yosys/Prove/Provenance.lean.in)
uses one ghost ID throughout. The table shows a possible delayed reply
in `WaitPipe`. Cycle numbers start immediately after the reset edge.

| Cycle | Event | Ghost ID | Payload |
| --- | --- | --- | --- |
| 0 | Accept A | 0 | Address A |
| 1 | Dispatch A and accept B | 0 and 1 | Address A enters service, address B enters Fetch |
| 2 | Wait | 0 | Fetch holds address B |
| 3 | Sample A when ready | 0 | Reply R |
| 4 | Transfer A to writeback | 0 | Reply R |
| 5 | Retire A | 0 | Output R |

For an acceptance at cycle i, internal dispatch at j and final sample at k,
the following statements hold without fairness.

- `request_provenance` proves i < j and equality of the dispatched address
  with the address accepted at i. Dispatch is the first free edge after i.
- `sample_owner` traces the service ID through every busy cycle from
  dispatch to completion. The immediate path has j = k. If j < k,
  `delayed_reply` proves that Fetch now holds ID j and the address
  accepted at j, even if the addresses are equal.
- `response_provenance` proves that sampling a given ID at k is equivalent
  to retiring that ID at k + 2. The output equals the response input
  sampled at k, even if that input changes on both subsequent edges.
- `payload_provenance` traces every valid output back to both input
  payloads and excludes spurious initial outputs. `unique_dispatch`,
  `unique_sample` and `unique_delivery` rule out duplicates for each ID.

With per-phase fairness, `end_to_end` proves that all three events exist
exactly once for every accepted ID, with both payload equalities. No
assumption requires distinct addresses, distinct replies or stable
response data outside the sample edge.

The examples have no external request port or response ID. Dispatch means
entry to the wait stage, which can precede an intermediate handshake
such as `issue_ready`. The proof cannot determine whether external memory
returned the correct value. `response_contract` makes that dependency
explicit. If the environment satisfies a relation `spec` between the
dispatched address and the reply sampled for that service interval, Lean
proves the same relation between the accepted address and retired data.
For example, a read-only memory could use `fun addr data => data = rom addr`.

Replay the single-phase, logged, mixed-width and multi-phase cases with
their RTL mutation checks.

```sh
cargo test --test prove_cli pipeline_wait_delivery_and_mutations -- --ignored
cargo test --test prove_cli pipeline_multi_wait_and_mutations -- --ignored
```

#### Reading an ARCH RAM

Pass the parent, pipeline and RAM sources. Use `--top` to select the ARCH
module and `--ram` to select the latency-one RAM.

```sh
target/debug/arch prove tests/pipeline_buffered_read.arch \
  tests/pipeline_multi_wait.arch tests/buf_mgr_sm/data_mem_sm.arch \
  --top BufferedRead --ram DataMemSm --out-dir buffered-proof
target/debug/arch prove tests/pipeline_byte_read.arch \
  tests/pipeline_wait_stage.arch examples/single_port_ram.arch \
  --top ByteRead --ram SimpleMem
cargo test --test prove_cli pipeline_arch_ram_modules_and_source_mutations -- --ignored
cargo test --test integration_test pipeline_buffered_read
```

[BufferedRead](../tests/pipeline_buffered_read.arch) wires MultiWait to
the dual-port DataMemSm. [ByteRead](../tests/pipeline_byte_read.arch)
shares one SimpleMem port between writes and WaitPipe reads. Each pipeline
exports the registered fetch address, fetch `valid_r`, wait-stage `fsm_busy`
and writeback `valid_r` through ordinary output ports.

The compiler emits the selected module as `top.sv` and flattens it with
its children. Lean projects the child state using the actual instance
names. This path requires no wrapper or Yosys `expose`. Look for
`verified ARCH module BufferedRead` in the result. The proof applies to
the emitted RTL with the module's default parameters.

- Use the external pin names and widths shown in the examples. Instance
  and internal wire names are free. The parent must be combinational with
  one direct three-stage request/wait/writeback pipeline and one direct RAM,
  both using default parameters.
- Without `--top`, the CLI selects a unique parent containing both
  components. Multiple matches require an explicit module name. If a
  pipeline parent exists but none connects the requested RAM, the CLI
  reports an error. This mode does not search nested hierarchies.
- With only standalone components, or with `--top` naming the pipeline,
  the CLI generates a synthesizable `RamTop`. Use `--ram-top` to supply
  a SystemVerilog wrapper instead. This option is incompatible with
  selecting an ARCH parent.

```sh
target/debug/arch prove tests/pipeline_multi_wait.arch \
  tests/buf_mgr_sm/data_mem_sm.arch --ram DataMemSm --out-dir memory-proof
target/debug/arch prove tests/pipeline_wait_stage.arch \
  examples/single_port_ram.arch --ram SimpleMem
# Check an independently written wrapper with the same interface.
target/debug/arch prove tests/pipeline_multi_wait.arch \
  tests/buf_mgr_sm/data_mem_sm.arch --ram DataMemSm \
  --ram-top tests/pipeline_ram_top.sv --out-dir custom-proof
cargo test --test prove_cli pipeline_ -- --ignored
```

For the SystemVerilog wrapper mode, start with the generated `top.sv` or the
[MultiWait example](../tests/pipeline_ram_top.sv) and supply it with
`--ram-top`. Use the same external pins and two direct instances named
`pipe` and `ram`. Keep the wrapper combinational. The proof covers the
selected wrapper only. It does not discover connections in an arbitrary SoC.

In wrapper mode, the Yosys script `top.ys` exposes four pipeline signals as ports
before elaborating the wrapper (registered address, fetch valid, wait busy
and writeback valid). Use the resulting self-contained `linked.v` for
simulation or synthesis. The [simulation regression](../tests/pipeline_ram_read.sv)
runs this flattened design.

- Both components use `clk`. Assert active-high `rst` on the first edge
  and deassert it thereafter. Each post-reset edge with `accept` high
  accepts `addr_in`, a RAM-width word index, zero-extended into the pipeline.
  There is no input-valid pin. `valid` qualifies `data_out` at retirement.
- A registered request dispatches when occupied and not busy. Dispatch
  enables the RAM read. The reply is zero-extended into the pipeline.
  The parent passes through the wait controls (`ctrl_*`) and gates the
  final response signal with busy to prevent same-edge completion.
- A write commits when `wr_en && wr_ready` holds. Retry a blocked write.
  A single-port read blocks every write on that edge. A simple dual-port
  read blocks a write only at the same address.
- RAM contents at the first post-reset edge are arbitrary. The proof
  covers all such images without certifying an initializer.

[Top.components and Top.pins](../proofs/lean_yosys/Prove/RamTop.lean.in)
use `bv_decide` to check the flattened transition against both independent
component models and prove the pin equations, including clocks and reset.
`Top.connected` derives the [component contract](../proofs/lean_yosys/Prove/Memory.lean.in)
from the top transition and reset sequence. Request provenance establishes
address range. No separate wiring, collision or response timing premises
are required.

`Top.writes` reconstructs memory from the initial image and accepted external
writes. `Top.read_correct` proves that each retirement returns the word at
the original request address **immediately before dispatch**. A later write
cannot change a pending reply. The simulation reads 0x1234, overwrites the
word with 0x5678 during the wait and checks both successive results.

`Top.exactly_once` proves one dispatch, one later sample and one correct
retirement per accepted ghost ID. Only progress requires fairness
(`Pipe.FairRun`). Every pending wait phase must eventually observe its
guard true. There is no fixed response deadline.

Supported RAMs have one clock in the same domain, latency 1, single-port
`no_change` or `simple_dual` mode, a literal power-of-two DEPTH from 4 to
256, explicit enables, full-width literal addresses and UInt data of at
least two bits. The pipeline must accommodate the address and data widths.
File initialization is unsupported. Replay a wrapper edit as follows.
Rerun `arch prove` for component changes because the generated Lean state
projections depend on Yosys field numbering.

```sh
(cd memory-proof && yosys -qs pipeline.ys && yosys -qs ram.ys && yosys -qs top.ys)
(cd proofs/lean_yosys && lake env lean -s131072 ../../memory-proof/Pipeline.lean)
```

#### Standalone worker

The [worker proof](../proofs/lean_yosys/Prove/WaitWorker.lean.in) counts a
new iteration on every idle edge. Retirement uses the internal valid
bit qualified by idle. A sticky user flag such as `out_done` is not a
completion pulse. Lean checks the flag and counter equations separately.
`conservation` accounts for accepted iterations as retired, waiting or
complete and pending retirement. Under fairness every accepted prefix
eventually retires. These workers have no response payload stream.

#### Multiple waiting stages

```sh
target/debug/arch prove tests/pipeline_wait_chain.arch --out-dir chain-proof
target/debug/arch prove tests/pipeline_wait_control.arch --out-dir control-proof
cargo test --test integration_test pipeline_wait_
cargo test --test prove_cli pipeline_wait_control -- --ignored
```

The [chain proof](../proofs/lean_yosys/Prove/WaitChain.lean.in) handles
two or more independently waiting stages. They can be adjacent, separated
by ordinary register stages, or at either end of the pipeline. Each stage
copies a UInt payload from the preceding stage, or from the source port
at entry. A waiting stage must capture that copy as its first sequential
assignment, before any waits. It may also update counters and flags. A
plain first stage can assign `valid_r` to insert bubbles. Otherwise each
unblocked input edge accepts a word. The final output is a direct copy
with an optional valid pin. Retirement requires a valid final word and an
unstalled final stage. For example, use `stall when not out_ready` on the
final stage to model output backpressure.

A busy stage owns its word, even while its output valid bit is clear.
A completed word remains in the stage if the next stage stalls. For example,
in [WaitChain](../tests/pipeline_wait_chain.arch), Commit can be waiting
for acknowledgement of A while Decode finishes B and Capture holds C.
Decode must hold B until Commit can accept it. Once B moves on, Decode
can accept C on the same edge.

#### Stalls, flushes and fairness

[WaitControl](../tests/pipeline_wait_control.arch) adds two waiting stages
to [StalledPipe](../tests/pipeline_stalled.arch). Both stage-local and
pipeline-wide stalls block new transfers. A busy wait can still finish
while blocked. A flush cancels the would-be next occupant of the target.
If stalled, that is the held word, including a busy wait. If advancing,
the old word can depart and the incoming word is canceled. A flush of
an empty slot costs nothing. The `clear` modifier also resets registers
with declared reset values.

For every post-reset prefix, without any fairness assumption,

- `conservation` counts accepted words as retired plus pending plus canceled.
- `ordered_payloads` proves retired words followed by pending words form
  an ordered subsequence of inputs. The permutation in `balance` also
  accounts for all canceled payloads, including repeated values.
- `exact_history` gives list equality when the prefix has no cancellations.

`FairGuards` makes two progress assumptions explicit.

1. Each pending phase eventually sees its guard true or its stage flushed.
2. Whenever the downstream stages are simultaneously free infinitely often,
   the local explicit stall must be clear on infinitely many such edges.
   At the output this includes global stalls and output backpressure.
   Independent pulses can miss each other forever, so just releasing
   each stall separately is insufficient.

Lean derives recurring advances from the output back to the input.
Wait guards need never coincide. Under these assumptions,
`delivery_or_flush` proves that for each accepted value at cycle i,
the same value appears in a retirement or cancellation at some j ≥ i.
The separate [ghost ID proof](#exactly-once-with-ghost-transaction-ids)
strengthens this to one outcome per transaction under the same assumptions.
`eventual_delivery` proves the stronger ordered prefix guarantee for
every accepted occurrence when no words are canceled. Flush signals may
still fire on empty slots. Pipelines without flush directives discharge
the no-cancellation premise automatically.

The simulation regression uses the same three-word sequence on the
native simulator and Verilator. The Lean regressions also exercise
a variant of `SimplePipe` with two waiting stages and a chain with
three waiting stages separated in part by a plain register.

All wait contracts support Bool input guards with literals, `not`, `and` and
`or`. Stage actions support direct register assignments, decimal and
Boolean literals, copies, wrapping addition and subtraction and explicit
truncation of sums and differences to the register width. Use literal
resets and direct worker outputs. Diagnostic logs are ignored. Nested
control flow is unsupported. The standalone worker and single waiting
stage contracts still exclude extra stalls and flushes.

### Pipeline replay

Replay a saved proof after an RTL edit or run the pipeline regressions
including deliberate duplication, flush, ordering and payload faults.

```sh
(cd pipe-proof && yosys -qs pipeline.ys)
(cd proofs/lean_yosys && lake env lean -s131072 ../../pipe-proof/Pipeline.lean)
cargo test --test prove_cli pipeline_ -- --ignored --nocapture
```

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

## Linked-list queues

```sh
target/debug/arch prove tests/linklist_queue.arch --out-dir queue-proof
target/debug/arch prove tests/linklist_queue6.arch
target/debug/arch prove tests/cvdp/hw_task_queue.arch
target/debug/arch prove examples/pkt_queue.arch --top TaskQueue
target/debug/arch prove tests/linklist_multi_queue.arch
target/debug/arch prove tests/linklist_stack.arch
cargo test --test prove_cli linklist -- --include-ignored
```

A `linklist` with exactly `op insert_tail` then `op delete_head` is a queue
whose words sit in a shared pool and are chained through `_next_mem`. The
proof covers `kind singly` with `track tail: true`, one head, a literal
`DEPTH` from 2 to 128, a `UInt` payload of 1 to 64 bits, a synchronous reset,
two-cycle ops and the `empty`, `full` and `length` ports. The same queue with
`op alloc` and `op free` before the two queue ops is proved under a condition
on its requests, described [below](#queues-that-share-the-pool-with-alloc-and-free).
With `NUM_HEADS` the op pair is several queues on one pool, described under
[Several queues on one pool](#several-queues-on-one-pool). Exactly
`op insert_head` then `op delete_head` is a stack, described under
[A stack](#a-stack). Other op sets and doubly linked and circular kinds are
refused before any tool runs.

**What is proved.** An insert is counted in the cycle its request is
accepted, and a delete in the cycle its response is valid.

- **Order and payload.** `Linklist.ordered_payloads` states that the accepted
  insert words equal the delete responses followed by the words still stored,
  in order, for every run from reset.
- **Conservation.** `Linklist.conservation` gives the same statement for
  counts.
- **Status and handshakes.** `Linklist.status` states that at most `DEPTH`
  words are stored, `length` equals that number, `full` and `empty` match it,
  an insert is ready exactly when no insert is busy and a slot is free, and a
  delete is ready exactly when no delete is busy and a word is stored.
- **Latency.** `Linklist.responses` states that each accepted request is
  answered two cycles later.

**Stored words.** The stored words are the linked nodes followed by an insert
that holds a slot but is not linked yet. The linked nodes are the list reached
by following `_next_mem` from the head, once per linked word.

The proof has two parts.

- **One clock step, by the solver.** `Linklist.transfer` states what one step
  does to each register, to the link and the word of one arbitrary slot, and
  to one arbitrary free-list entry. `Linklist.clear` states that reset leaves
  every slot on the free list once. Neither names the other slots, so the
  goals grow with the size of the memories and not with the number of pairs
  of slots.
- **The list, by induction in Lean.** The invariant `Linklist.Inv` states that
  the free entries, the linked nodes and a slot awaiting its link form one
  list in which no handle occurs twice and every handle is below `DEPTH`, that
  the tail register names the last linked node, and that a busy delete holds
  the head and its word. One step moves slots between the three groups, so
  the new list is a rearrangement of the old one and has no repeats either.
  Writing the successor of the tail appends one node, because the tail occurs
  once among the linked nodes. This part is the same text at every depth.

One step is lifted to runs by the same history lemmas as the FIFO proof.

**Depth.** Any literal `DEPTH` from 2 to 128 is accepted, a power of two or
not. The free-list pointers wrap at `DEPTH`, so the solver invariant
`Linklist.Safe` states that both pointers are below `DEPTH` and that the write
pointer is the read pointer plus the free count wrapped at `DEPTH`. A handle at
or above `DEPTH` names no slot, so the step facts about a slot hold for
handles below `DEPTH`, and the list invariant keeps every free entry, linked
node and slot awaiting its link below `DEPTH`. With six slots the pointers as
they were before they wrapped at `DEPTH` are rejected: the step obligation
fails with a counterexample. A depth of 2 has one-bit handles, which Yosys
exports as `Bool`; the proof converts them, and a one-bit payload likewise.

Measured one proof at a time on one machine, CPU time and peak memory for the
whole `arch prove` run:

| `DEPTH` | payload bits | CPU time | peak memory |
|---|---|---|---|
| 2 | 1 | 5 s | 1.5 GB |
| 2 | 8 | 5 s | 1.5 GB |
| 3 | 8 | 5 s | 1.5 GB |
| 4 | 8 | 5 s | 1.5 GB |
| 6 | 8 | 6 s | 1.5 GB |
| 7 | 8 | 6 s | 1.5 GB |
| 8 | 8 | 7 s | 1.5 GB |
| 16 | 8 | 9 s | 1.6 GB |
| 16 | 64 | 11 s | 1.7 GB |
| 32 | 8 | 18 s | 1.8 GB |
| 37 | 64 | 32 s | 2.0 GB |
| 63 | 64 | 62 s | 2.6 GB |
| 64 | 8 | 49 s | 2.5 GB |
| 64 | 64 | 62 s | 2.7 GB |
| 100 | 8 | 131 s | 3.6 GB |
| 127 | 64 | 227 s | 4.5 GB |
| 128 | 8 | 187 s | 3.2 GB |
| 128 | 64 | 201 s | 5.1 GB |

These runs shared the machine with other jobs (load average 30 to 70). A run
of the proof as it stood one change earlier, with two fewer facts in the step
statement and the machine less loaded, took 4 s at depth 16, 36 s at depth
64, and at depth 128 100 s with 8-bit words and 153 s with 64-bit words.

Lean runs with a 512 MB stack, which depth 128 needs: it fails with 128 MB.
The step obligation has a 600 s solver budget. Depths above 128 were not
measured and are refused before any tool runs.

An earlier form of this proof named the i-th node for every i and stated that
all pairs of slots differ. Its cost grew with the square of the depth: 17 s at
depth 8, 140 s and 3.8 GB at depth 16, and no result at depth 20 within 120 s
of solver time.

**The payload type.** Yosys does not read `parameter type`, so the proof
replaces the payload type name in the emitted text with its width. Nothing
else in the module changes, and `linklist.sv` in the output directory is the
text that was proved.

**Overlap.** The two ops may overlap in every phase. This proof found that
the emitted RTL lost an insert accepted in the cycle a delete finished,
because both controllers assigned the free count, and that a delete accepted
while the first node was being linked read a stale head. On that RTL the step
obligation fails four cycles after reset, with a waveform. The queue shape
now uses one update for the free count, decides whether an insert is first
when it links, and lets a delete read the node being linked. `req_ready` is
unchanged. `arch sim` applies the same handling, and
[linklist_queue_tb.cpp](../tests/linklist_queue_tb.cpp) checks both cases and
20,000 random cycles against a reference queue.

The regression restores the old free-count update, removes the head
forwarding, ignores the finishing delete when deciding whether an insert is
first, freezes the tail, inverts the stored word, frees a linked slot, follows
the wrong link, writes a new link into a slot that is not the tail, resets
the free list to one slot repeated, ties `full` low and adds a flag without
reset. Each is rejected with a counterexample, at depth 4 and at depth 6.

**Scope.** This is one proof run per depth, with the same proof text, and
not one theorem for all depths: the solver still reads the memories of the
depth at hand. There is no fairness theorem: nothing is proved about a delete
eventually being requested. Linklists with any other op set keep their
sequential controllers and are not covered. Their controllers share the free
count and head registers in the same way, so overlapping ops on them are
unverified.

### Queues that share the pool with `alloc` and `free`

```sh
target/debug/arch prove tests/linklist_alloc_queue.arch --out-dir pool-proof
cargo test --test prove_cli linklist_pool -- --include-ignored
```

A `linklist` with exactly `op alloc`, `op free`, `op insert_tail` and
`op delete_head`, in that order, is the same queue with a second user of its
pool: `alloc` takes a slot by handle without linking it and `free` returns
one. The other conditions are those of the queue above, with one-cycle
`alloc` and `free` and a literal `DEPTH` from 2 to 128. `read_data`,
`write_data` and the other ops are still refused: `write_data` can change a
stored word, which the payload theorem does not model.

**The held handles.** Which handles are held is not RTL state. The proof
follows it in `Linklist.allocated`, a list of handles: an accepted `alloc`
request appends the slot at the front of the free list, and a `free` request
removes the handle it names. The theorems below are stated against that
list.

**What the surroundings must do.** Unlike the two-op queue, this proof holds
only for runs whose requests meet `Linklist.Env` in every cycle. `arch prove`
prints the condition in its `PROVED` line. In each cycle:

- At most one of these happens: an `alloc` is accepted, a `free` is
  requested, an insert is accepted, a delete finishes (the cycle after it is
  accepted). Each of the four writes the free count and a free-list pointer,
  and the emitted controllers do not combine their writes.
- While exactly one word is stored (`length == 1`), an insert and a delete
  are not accepted in the same cycle, and a delete is not accepted in the
  cycle after an insert is accepted. In the first case the delete removes the
  node the insert links behind, and in the second the insert is the first
  node and the head register is still being written.
- A `free` names a handle that is held: one that is in `Linklist.allocated`.
  The RTL acts on `free_req_valid` alone, whatever the handle and whether or
  not `free_req_ready` is high; for a held handle it is always high.

`Linklist.Env` is the conjunction of the first two items, a Bool over the
request pins named `Linklist.Quiet`, and the third.

The condition is stricter than ready/valid: `delete_head_req_ready` is high
in both cycles the second item excludes. Each clause of `Linklist.Quiet` is
necessary for this proof: with any one removed, the step obligation fails
with a counterexample. For the third item the solver sees the held handles
only as a count, so the regression checks the weaker form of it: with a
`free` allowed while no handle is held, the step obligation fails with a
counterexample. That the freed handle is one of the held ones is a premise
of the list induction, which prints no counterexample. The earlier form of
this proof, which gave the solver the held set as a bit mask, did fail with
a counterexample at depths 3 and 4 when a `free` could name a handle that was
not held.

Everything else may overlap: an `alloc` or `free` with the acceptance of a
delete or the second cycle of an insert, and an insert with a delete when the
list holds no word or more than one. Runs that break the condition are
outside the theorem, and the emitted RTL is wrong on some of them: it loses
words, returns a slot twice, or miscounts. That is a limit of the RTL,
measured with a reference model in both simulators, not of the proof.

**What is proved,** for every run from reset that meets the condition:

- **Order, payload, conservation and latency.** `Linklist.ordered_payloads`,
  `Linklist.conservation` and `Linklist.responses`, as for the queue above.
  The stored words are the list's words only.
- **Status.** `Linklist.status` states that `length` is the number of stored
  words and `empty` is `length == 0`, whatever is held; that `full` is high
  exactly when the stored words and the held handles together fill the pool;
  that `alloc` is ready exactly when they do not, and an insert exactly when
  they do not and no insert is busy; that a delete is ready exactly when no
  delete is busy and a word is stored; and that `free` is ready exactly when
  a slot is in use.
- **Held handles.** `Linklist.held_handles` states that the count used in
  `status` is the length of `Linklist.allocated`, that every held handle is
  below `DEPTH`, and that the free entries, the linked nodes, a slot awaiting
  its link and the held handles form one list in which no handle occurs
  twice. So a held handle is never a list node and is never held twice.
- **Allocation.** `Linklist.allocation` states that an accepted `alloc` is
  answered in the next cycle with a handle below `DEPTH` that was not held,
  and that it is held from then on.

**How it is proved.** In two parts, as for the queue above. The solver proves
`Linklist.transfer`, what one step does to each register, to one arbitrary
slot and to one arbitrary free-list entry, with the held handles given only
as a count. The list invariant `Linklist.Inv` and its induction are written
in Lean and are the same text at every depth; a `free` moves one handle from
the held list to the back of the free list, and an `alloc` moves the front
of the free list to the held list.

**The defect this proof was written for.** Before the list's nodes were
counted apart from the pool, `empty`, `length`, the delete ready and the test
for the first node all read the free count, which also counts held handles.
With requests fully spaced, which meets the condition above, `alloc`, then
`insert_tail(x)`, then `delete_head` returned a word other than `x` and put
the held slot back on the free list. Each of those four reads, put back alone
in the emitted text, makes an obligation fail with a counterexample: the
three status reads fail `Linklist.flags`, and the first-node test and the
delete guard fail the step obligation. Further mutations
cover the pool side: `full` computed from the list alone, an `alloc` that
answers with the head, a `free` that returns the head, an inverted word and
a wrong successor.

**Depth.** Measured one proof at a time, wall time, CPU time and peak memory
for the whole `arch prove` run. The machine was running other jobs (load
average 60 to 75), so the wall times are high:

| `DEPTH` | payload bits | wall time | CPU time | peak memory |
|---|---|---|---|---|
| 2 | 1 | 6 s | 5 s | 1.5 GB |
| 3 | 8 | 8 s | 6 s | 1.5 GB |
| 4 | 8 | 8 s | 6 s | 1.5 GB |
| 6 | 8 | 11 s | 7 s | 1.5 GB |
| 7 | 8 | 13 s | 7 s | 1.5 GB |
| 8 | 32 | 14 s | 7 s | 1.5 GB |
| 16 | 8 | 18 s | 11 s | 1.6 GB |
| 32 | 8 | 27 s | 20 s | 1.8 GB |
| 37 | 64 | 24 s | 26 s | 2.1 GB |
| 64 | 8 | 51 s | 45 s | 2.6 GB |
| 100 | 8 | 257 s | 140 s | 3.8 GB |
| 127 | 64 | 335 s | 243 s | 5.2 GB |
| 128 | 8 | 328 s | 230 s | 4.7 GB |
| 128 | 64 | 466 s | 254 s | 4.9 GB |

The step obligation has a 600 s solver budget. The largest run above took
466 s of wall time for the whole proof under that load, so on a machine
loaded more heavily the budget can run out at depths near 128. Depths above
128 were not measured and are refused before any tool runs.

An earlier form of this proof named the i-th node for every i, stated that
all pairs of slot owners differ, and gave the solver the held handles as a
bit mask. Its cost grew with the square of the depth: 316 s of wall time at
depth 12 and 1306 s at depth 16, where it used more than half of the solver
budget, so its limit was 12.

**Not covered.** Overlapping requests outside the condition, the six-op
example `examples/linklist_basic.arch`, doubly linked lists and
`insert_head`, `insert_after`, `delete`, `next` and `prev`. `prove-equiv`
does not compare this shape with a FIFO, because a FIFO has no counterpart of
the condition.

### Several queues on one pool

```sh
target/debug/arch prove tests/linklist_multi_queue.arch --out-dir multi-proof
cargo test --test prove_cli linklist_multi -- --include-ignored
```

With `param NUM_HEADS: const = K;` the two ops each take a `req_head_idx`,
and the linklist is K queues that share one node pool and one free list. The
proof covers the same shape as above with a literal `NUM_HEADS` of 2, 4 or 8.
`empty`, `full` and `length` describe the pool, not one queue.

**What is proved.** The statements name one queue `a`, and hold for every `a`.

- **Order and payload per queue.** `Linklist.ordered_payloads` states that
  the words accepted with `req_head_idx == a` equal the responses to the
  deletes accepted with `req_head_idx == a`, followed by the words queue `a`
  still stores, in order. A delete response carries no queue number, so the
  statement takes the queue from the request and the word from the response
  two cycles later.
- **Conservation per queue.** `Linklist.conservation` gives the same
  statement for counts. Queue `a` stores its linked nodes, counted by its
  length register, plus an insert for `a` that is not linked yet.
- **Pool status and handshakes.** `Linklist.status` states that at most
  `DEPTH` words are stored in all queues together, `length` equals that
  number, `full` and `empty` match it, and the length registers of all queues
  plus an insert not yet linked add up to it. An insert is ready exactly when
  no insert is busy and a slot is free. A delete is ready exactly when no
  delete is busy and the queue it names has a linked node.
- **Latency.** `Linklist.responses` states that each accepted request is
  answered two cycles later.

The delete ready reads the length register, which counts linked nodes. A
word accepted into an empty queue in cycle k is linked in cycle k+1, so a
delete for that queue is ready from cycle k+2. The single queue above
differs: there a delete may be accepted while the first node is being linked.

**How.** The proof text is
[LinklistMulti.lean.in](../proofs/lean_yosys/Prove/LinklistMulti.lean.in), with
the same two parts as the single queue.

- `Linklist.transfer` states one step for the registers of one arbitrary
  queue `a`, one arbitrary slot and one arbitrary free-list entry.
  `Linklist.Safe` adds that the length registers, an insert not yet linked
  and the free count add up to `DEPTH`.
- `Linklist.Inv` is stated per queue instead of over one list: the free
  entries and a slot awaiting its link have no repeats, the nodes of each
  queue have no repeats, no node is free or awaiting its link, and no node
  belongs to two queues. The last fact is what makes a link written for one
  queue leave the walk of every other queue unchanged.

The solver goals grow with the number of queues, because each length, head
and tail register is read once per queue. The list part is the same text for
every depth and every number of queues.

Measured one proof at a time on a machine shared with other jobs (load
average about 20), CPU time and peak memory for the whole `arch prove` run:

| `DEPTH` | payload bits | `NUM_HEADS` | CPU time | peak memory |
|---|---|---|---|---|
| 2 | 1 | 2 | 8 s | 1.5 GB |
| 3 | 8 | 2 | 8 s | 1.5 GB |
| 4 | 8 | 2 | 7 s | 1.5 GB |
| 6 | 8 | 4 | 11 s | 1.6 GB |
| 7 | 8 | 8 | 14 s | 1.6 GB |
| 8 | 8 | 4 | 10 s | 1.6 GB |
| 16 | 8 | 2 | 13 s | 1.7 GB |
| 16 | 32 | 4 | 15 s | 1.7 GB |
| 32 | 8 | 8 | 37 s | 2.2 GB |
| 64 | 8 | 2 | 47 s | 2.6 GB |
| 64 | 64 | 4 | 33 s | 2.9 GB |
| 128 | 8 | 2 | 111 s | 4.6 GB |
| 128 | 64 | 8 | 174 s | 5.1 GB |

The depth limit is the same as for the single queue, 2 to 128. More than
eight queues were not measured and are refused.

**Overlap.** Before this proof the emitted RTL for several queues was wrong
when the two ops overlapped. Both controllers assigned the free count, so an
insert accepted in the cycle a delete finished kept its slot but the count
did not move. Both assigned the length register of one queue, so an insert
linking in the cycle a delete on the same queue finished was not counted, and
its word could not be deleted. An insert decided whether it was the first
node of its queue when it was accepted, so an insert accepted while the last
node of its queue was being deleted linked behind a freed node. `arch sim`
ran the controllers one after the other and differed from the SV; it also
executed a delete that had not been ready. The emitted RTL now has one update
for the free count and one write per head and length register, and decides
whether an insert is first when it links. `req_ready` is unchanged. `arch sim`
applies the same handling.
[linklist_multi_queue_tb.cpp](../tests/linklist_multi_queue_tb.cpp) checks
each case and 20,000 random cycles on two queues against one reference queue
per head, in `arch sim` and in Verilator.

The regression runs twenty changes to the emitted RTL at depth 4 with two
queues and at depth 6 with four. It restores the old free-count update and
the old length writes, ignores the finishing delete when deciding whether an
insert is first, drops the head write of a first node, serves an insert, a
delete or its word on a queue the request did not name, takes the delete
ready from the pool, freezes the tail or moves another queue's tail, inverts
the stored word, frees a linked slot, follows the wrong link, advances
another queue's head, writes a new link into a slot that is not the tail,
resets the free list to one slot repeated, resets a length to one and ties
`full` low. Each is rejected with a counterexample. The emitted RTL of the
compiler before this change, taken as a whole, is rejected too; that was
checked once by hand and is not a test, because the test rewrites the
current text.

**`NUM_HEADS` that is not a power of two** is refused. A request may then
name a queue past the last one, and the emitted RTL does not define what that
does: it indexes outside the head registers.

**Scope.** As for the single queue, this is one proof run per depth and
number of queues, and there is no fairness theorem. Nothing is proved about
one queue being served while another holds every slot. Multi-head lists
that are doubly linked, have no `track tail`, or declare other ops
(`insert_head`, `insert_after`, `delete`, `alloc`, `free`) are refused, and
their emitted RTL keeps the previous controllers.

### A stack

```sh
target/debug/arch prove tests/linklist_stack.arch --out-dir stack-proof
cargo test --test prove_cli linklist_stack -- --include-ignored
```

A single-head `kind singly` linklist with exactly `op insert_head` then
`op delete_head`, both with `latency: 2`, is a stack. The proof covers a
literal `DEPTH` from 2 to 128, a `UInt` payload of 1 to 64 bits, a
synchronous reset and the `empty`, `full` and `length` ports. `track tail`
may be present or absent; a stack writes its tail register and never reads
it.

**The order of overlapping ops.** In a queue, every order of an overlapping
insert and delete gives the same word stream. In a stack it does not, so the
order is part of the specification (ARCH specification §12.4): each op takes
effect in the cycle its request is accepted, and when both are accepted in
one cycle the delete goes first.

**What is proved.**

- **Last in, first out.** `Linklist.model` builds a stack from the port
  history alone: in each cycle an accepted delete removes the top word, then
  an accepted insert puts its `req_data` on top. `Linklist.last_in_first_out`
  states that for a delete accepted in cycle k, that stack is not empty in
  cycle k and its top word is `delete_head_resp_data` in cycle k+2. No
  internal signal appears in the statement.
- **Conservation.** `Linklist.conservation` states that the slots in use are
  the words of that stack plus the slot of a delete whose response is not out
  yet.
- **Status and handshakes.** `Linklist.status` states that at most `DEPTH`
  slots are in use, `length` equals that number and `full` and `empty` match
  it. An insert is ready exactly when no insert is busy and a slot is free. A
  delete is ready exactly when no delete is busy and a slot is in use.
- **Latency.** `Linklist.responses` states that each accepted request is
  answered two cycles later.

**How.** The proof text is
[LinklistStack.lean.in](../proofs/lean_yosys/Prove/LinklistStack.lean.in). It
has the two parts of the queue proof. `Linklist.transfer` states one step for
the registers, one arbitrary slot and one arbitrary free-list entry, and the
solver proves it. The list part is the same text for every depth: the nodes
are the walk from the head over the link memory, a node that links goes in
front of that walk, and a finishing delete drops its first node. The stack
of the statement is the word of an insert not yet linked followed by the
words of the walk, without the node a busy delete holds.

Measured as for the queues, CPU time and peak memory for the whole
`arch prove` run:

| `DEPTH` | payload bits | CPU time | peak memory |
|---|---|---|---|
| 2 | 1 | 4 s | 1.5 GB |
| 3 | 8 | 4 s | 1.5 GB |
| 8 | 8 | 5 s | 1.5 GB |
| 16 | 32 | 7 s | 1.6 GB |
| 32 | 8 | 12 s | 1.9 GB |
| 64 | 64 | 47 s | 2.7 GB |
| 128 | 8 | 121 s | 5.2 GB |
| 128 | 64 | 113 s | 5.2 GB |

**Overlap.** Before this proof the emitted RTL for this op pair was wrong in
three overlaps. A delete accepted in the cycle an insert linked its node read
the old head; one cycle later it advanced the head past the node below, and
the new node was no longer in the list. An insert and a delete finishing in
the same cycle both wrote the head, and the new node was linked above the
node being freed. Both controllers assigned the free count. `arch sim` ran
the controllers one after the other and returned other words than the SV. The
emitted RTL now gives the delete the node that is being linked, links a new
node above the successor of a node deleted in the same cycle, and writes the
head and the free count once. `req_ready` is unchanged. `arch sim` applies
the same handling. [linklist_stack_tb.cpp](../tests/linklist_stack_tb.cpp)
checks each case and 20,000 random cycles against a reference stack, in
`arch sim` and in Verilator.

The regression runs twenty-one changes to the emitted RTL at depth 4 and at
depth 6. It removes each of the three pieces of overlap handling, restores
the old free-count update, drops one side of the count, breaks the link, the
head write, the response word, the held slot, the data write and the free
list pointers, changes each ready and the accept condition, drops the
response, shifts `empty`, and resets the count or the free list wrongly. Each
is rejected with a counterexample. The emitted RTL of the compiler before
this change, taken as a whole, is rejected with a counterexample too; that
was checked once by hand.

The statement was changed twice by hand as well. With the insert placed
before the delete of the same cycle, and with the words leaving in arrival
order, the proof of `Linklist.model_eq` fails. That is a failed proof, not a
counterexample; the testbench is what shows the order on the RTL.

**Scope.** One proof run per depth. `insert_head` at `latency: 1`, on a
multi-head or doubly linked list, or next to any other op is refused, and
that RTL keeps the previous controllers. `prove-equiv` does not compare a
stack with a FIFO.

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

## Running the proof tests

The tests that run Yosys and Lean are `#[ignore]`d, so a plain `cargo test`
passes on a machine without those tools. `scripts/run_prove_tests.sh` runs
them. It needs `cargo`, `lake`, `yosys`, `yosys-smtbmc` and `z3` on PATH and
fails if one is missing.

```sh
scripts/run_prove_tests.sh quick   # one proof-and-mutation test per kind of design
scripts/run_prove_tests.sh full    # everything except the two 20-30 minute tests
scripts/run_prove_tests.sh all     # everything; needs about 18 GiB of memory
```

The script builds the Lean library once, builds the two test binaries once,
then runs each test as its own process, `JOBS` at a time (default 2), and
prints the time and peak memory of each. One Lean proof uses one core and
about 2 to 2.7 GiB. A few equivalence tests start up to six proofs at once on
their own threads; the script runs those one at a time. A single test can
still be run directly with `cargo test --test prove_cli <name> --
--include-ignored`.

In CI the same script runs from `.github/workflows/prove-tests.yml`, which is
separate from the required `cargo test` gate and is not a required check:

| Tier | When |
|---|---|
| `quick` | Pull requests and pushes to `main` that touch `src/prove.rs`, `src/prove/**`, `src/codegen/**`, `proofs/lean_yosys/**`, the two test files, `tests/prove_equiv/**`, the script or the workflow |
| `full` | Nightly, and on manual dispatch |

The `quick` tier takes about 5 minutes and `full` about 27. The two tests
that only `all` runs (`gating_axi_dma_multi`, `gating_axi_dma_thread`) take
over 20 minutes each and 12 to 18 GiB, and are run locally.

The workflow pins Yosys and z3 to one dated OSS CAD Suite release and Lean to
`proofs/lean_yosys/lean-toolchain`. To move either pin, change it in the
workflow or the toolchain file and run the `full` tier by manual dispatch.
