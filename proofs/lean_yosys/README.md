# YosysLean

Import a flattened Yosys `write_smt2` model as executable Lean 4 definitions
and prove properties about its signals or transition relation. Copy this
directory alone. The importer and its BSmtLib parser are written in Lean.
There are no Lake package downloads, ARCH dependencies or solver calls
during import.

## Standalone CLI

Copy `proofs/lean_yosys` including `vendor/` and `lean-toolchain` to any
directory and run the commands there. Install elan and the pinned Lean
toolchain. Lake builds the CLI on first use. No Rust, ARCH compiler or
external SMT solver is required. Only the Verilog export step needs Yosys.
The repository-specific NIC400 RTL regeneration scripts require the full
checkout and additional tools.

### From Verilog to a checked Lean model

```sh
yosys -p 'read_verilog -sv Tests/counter.sv; prep -flatten -top Counter; write_smt2 Counter.smt2'
lake exe yosyslean model Counter.smt2 -o Counter.lean
lake env lean Counter.lean
```

If you already have a flattened model, skip the first command. To try
the bundled model without installing Yosys, run
`lake exe yosyslean model Tests/counter.smt2`. Use the default state
encoding and lower memories before export. See [Scope and trust](#scope-and-trust)
for supported operations.

The model command checks the import and prints the types of `Design.State`
and `Design.s_t`. To prove that the counter initializes to zero, append
this to the generated `Counter.lean` and rerun `lake env lean Counter.lean`.

```lean
open Design in
example (s : State) : s_i s ↔ n_count s = 0 := by
  simp [s_i, n_count, YosysLean.equalBits]
```

### From an assertion query to a Lean proof

```sh
lake exe yosyslean query Tests/Queries/SRem.smt2
lake exe yosyslean prove Tests/Queries/SRem.smt2 -o Proof.lean
lake env lean Proof.lean
```

`query` type-checks the proposition without proving it. `prove` attempts
to prove the assertions jointly unsatisfiable with a 30-second solver
timeout and prints the theorem dependencies. A successful model import
alone proves no assertions. A failed proof does not establish satisfiability.

All three commands check the input even when you omit `-o`. With `-o`,
the CLI writes a new Lean source file only on success and refuses to
overwrite an existing file. It uses the same import commands as the Lean
API below. Keep the SMT file available when rechecking the Lean source.
Putting both files in the same directory makes the reference relative.
Otherwise the source records an absolute path. Rename the generated
`Design` namespace when combining multiple models.

Run `lake exe yosyslean --help` for usage or `./Tests/cli.sh` for the
standalone CLI regression tests.

## Lean API quick start

Install Lean via elan. This project pins Lean 4.34.1. After installing the
toolchain, the included examples and standard tests work offline.

```sh
lake build
lake env lean Tests/Counter.lean
./test.sh
./test.sh --z3   # optional, requires z3 on PATH
```

Save the following as `Example.lean` beside `lakefile.toml` and run
`lake env lean Example.lean`.

```lean
import YosysLean

namespace MyCounter
#yosys_import "Tests/counter.smt2"

#check n_count
#check s_t
#eval n_count ⟨false, false, 7, true⟩

example (s : State) : s_i s ↔ n_count s = 0 := by
  simp [s_i, n_count, YosysLean.equalBits]
end MyCounter
```

To generate a new model from Verilog, run the following with Yosys installed.
Change the input path and top name for your design.

```sh
yosys -p 'read_verilog -sv Tests/counter.sv; prep -flatten -top Counter; write_smt2 my.smt2'
```

Use `#yosys_import "my.smt2"` in a fresh namespace for each model.
Paths are relative to the importing Lean source. Rerun Lean after changing
an SMT file. Lake may reuse a cached importing module if only its external
SMT file changed. The test script invokes Lean directly on each test.

## Proving an SMT query UNSAT

For a standalone SMT-LIB script containing a single check-sat, use the
following in a Lean file at the package root.

```lean
import YosysLean

namespace Special
set_option maxRecDepth 16384
set_option maxHeartbeats 8000000
#smt_import "Tests/Queries/special.miter.smt2"
#smt_prove_unsat
#check smtUnsat
#print axioms smtUnsat
end Special
```

Run `lake env lean -s65536 Tests/Queries/special.miter.lean` for the
included example. The stack setting accommodates deeply nested lets.
Use a separate namespace per query. As with Yosys models, rerun Lean
directly if only the imported file changes.

- `#smt_import` emits a proposition named `smtQuery`. It universally
  quantifies the declared constants and states that the conjunction of
  all assertions is false. For example, asserting A and then asserting
  (not B) gives the obligation that A implies B. A lone assertion of B
  instead asks whether B is impossible.
- `#smt_prove_unsat` simplifies the proposition and uses Lean's
  `bv_decide`. On success it declares `smtUnsat : smtQuery`. An error
  is not a SAT verdict. Use `theorem myProof : smtQuery := by ...` to
  supply a different proof.
- The parser accepts optional QF_BV logic, simple set-info metadata,
  declare-const, nullary declare-fun, nonrecursive define-fun,
  simultaneous let bindings, decimal indexed literals, assertions and
  one final check-sat. Metadata such as :status supplies no proof.
  The query translator also handles bvredand and bvredor. Incremental
  commands, quantifiers, arrays and uninterpreted functions are unsupported.
  See below for floating-point queries.

The importer and proof command are Lean code. Lean's standard bv_decide
can invoke its bundled SAT solver and check LRAT certificates using native
evaluation. The nine archived proofs report a native bv_decide axiom.
These results therefore rely on native execution in addition to the
translation boundary. No Z3 result is used to construct a Lean proof.

### Binary32 floating-point queries

```lean
import YosysLean
set_option maxRecDepth 16384
set_option maxHeartbeats 8000000
#smt_import "Tests/FPBV/unit_equal_exponents-direct.smt2"
#smt_prove_unsat 30
#print axioms smtUnsat
```

The optional number is the SAT solver timeout in seconds (default 10).
Lean preprocessing and certificate checking take additional time.

With `QF_FPBV` or the archived spelling `QF_BVFP`, the importer supports
`(_ FloatingPoint 8 24)`, Float32 and nullary aliases. It accepts the
one-argument binary32 reinterpretation `((_ to_fp 8 24) bits)`, the
`fp` constructor, signed zeros and infinities, NaN, ite, core equality,
distinct, fp.eq, fp.lt, fp.leq, fp.gt, fp.geq, fp.isNaN, fp.isInfinite,
fp.isZero, fp.isPositive, fp.isNegative, fp.isNormal, fp.isSubnormal,
fp.neg and fp.abs. The arithmetic operators fp.fma, fp.add, fp.sub and
fp.mul accept literal RNE, RNA, RTZ, RTP and RTN or their long names.
Other formats, symbolic rounding modes, numeric conversions, division, square root
and fp.to_ieee_bv are outside this fragment.

[FP32.lean](YosysLean/FP32.lean) represents values by 32-bit words while
the importer checks that floating-point and bit-vector sorts stay distinct.
Core equality identifies all NaN encodings and distinguishes signed zeros.
fp.eq treats NaNs as unordered and the zeros as equal, as specified by
[SMT-LIB FloatingPoint](https://smt-lib.org/theories-FloatingPoint.shtml).
The FMA model adds the exact product and addend in a signed 560-bit
accumulator in units of 2^-298, then rounds once using guard and sticky bits.
This model is a tested implementation, with no formal proof
of correspondence to IEEE-754 or the SMT-LIB standard.

Tests/FPBV includes the original direct and Yosys FMA queries from
`output/review/fma-smt-size/` and all twelve files from its partitions
directory. The default suite imports both full queries and proves all
six restricted cases in both encodings. These conditions do not cover
all inputs. Both unrestricted proofs timed out at 60 seconds per solver
during development. Run `./test.sh --full` to retry both and the inexact flag. This command
returns failure if any proof fails. A timeout yields no theorem.

`./test.sh --z3` checks that all twelve partition domains are satisfiable
after removing the disagreement assertion. It also compares Lean FMA with
Z3 on 2,197 edge triples and 2,048 deterministic pseudorandom triples for
each of the five rounding modes. The SAT control
in Tests/FPBV/Sat.smt2 distinguishes fused arithmetic from a separately
rounded multiply and add.

The Riscv_flag files in Tests/FPBV are unchanged copies from
`proofs/lean_fp_equiv/evidence/checked_add_flags_2026-11-14/queries/`.
They compare the four flags of the checked FP32 adder with floating-point
predicates for overflow, underflow, invalid and inexact, respectively.
The first three passed with native bv_decide checking. Inexact imported
successfully but its proof timed out at 90 seconds. The default suite checks
import only for these three unresolved queries (inexact and both full FMAs).

### Archived bit-vector query fixtures

Tests/Queries contains unchanged copies from
`proofs/lean_fp_equiv/evidence/`. The first six rows use query.smt2
in the indicated carcara_2026-10-11 subdirectory. The last row uses
carcara_exhaustive_2026-10-12.

| Fixture | Original location | Obligation |
|---|---|---|
| Normalizer | symbolic_normalizer_expanded | normalization coverage for a |
| low | symbolic_low_expanded_qfbv | finite-46-gap-low |
| mid | symbolic_mid_expanded_qfbv | finite-23-gap-49 |
| normal | symbolic_normal_expanded_qfbv | finite-0-gap-0 |
| normal_low | symbolic_normal_low_audit_retry | finite-0-gap-low |
| symbolic_low_qfbv, symbolic_refined_eager_v2 | same names | two additional finite-46-gap-low encodings |
| special.miter, zero_product.miter | direct_bv/*.miter.smt2 | FMA special cases and zero product |

The fixtures include related encodings of the same case. They do not
establish exhaustive partition coverage, a correct FP-to-BV reduction, or
full IEEE-754 FMA correctness. Tests/Queries/Controls.lean includes the
known satisfiable extract_bug.smt2 (Sat.smt2), scoping and rejection tests.
With `--z3`, Tests/Domains.lean checks the assumptions of each pinned
fixture separately by omitting the final disagreement assertion. This
independent non-vacuity check is specific to these files.

## Generated Yosys API

| Yosys name | Lean name | Meaning |
|---|---|---|
| M_s | State | Structure of raw accessor results in declaration order |
| M_is | State.s_is | Initial-step indicator |
| M#17 | State.v17 or v17 | Raw field or derived function |
| M_n count | n_count | Named signal, applied to a State |
| M_i, M_t | s_i, s_t | Initial predicate and two-state transition |
| M_h, M_u, M_a | s_h, s_u, s_a | Hierarchy constraint, assumptions, assertions |

Each `define-fun` becomes a Lean definition. Bool and BitVec 1 stay distinct.
References to earlier definitions preserve the expression graph. Evaluation
can still recompute shared calls. For split ports, use the declaration
comments to construct a state and verify the named inputs as in
[Tests/FP32.lean](Tests/FP32.lean). The importer does not infer a port
packer. State represents all raw observations, including inputs. For trace
proofs explicitly impose initial conditions, initial-step flags, assumptions,
hierarchy constraints and transitions as appropriate.

## Scope and trust

For `#yosys_import`, the supported format is a single default Yosys state sort, unary state
accessors, and one- or two-state definitions over Booleans and fixed-width
bit-vectors. Supported terms include binary and hex literals, Boolean
connectives, binary equality and distinctness, ite, concatenation, extraction,
extensions, bitwise logic, add, subtract, multiply, signed and unsigned remainder (`bvsrem`, `bvurem`), negation, shifts and
signed and unsigned comparisons. See [Translate.lean](YosysLean/Translate.lean)
for exact arities. Flatten the hierarchy before export. For large memories,
omit `memory_map` and use Yosys's default array encoding. Arrays must have
bit-vector addresses and bit-vector words. The importer supports `select`,
`store`, array `ite` and extensional equality. Arrays become Lean functions.
Use a `noncomputable section` for definitions over these models because
memory equality uses classical decidability. See [the memory test](Tests/Checks.lean)
for a symbolic read-after-write proof. Array support is specific to
`#yosys_import`. The assertion query commands still reject arrays.

Division, let bindings, quantifiers, SMT floating-point sorts, solver
scripts and alternative state encodings are outside this subset. Unsupported
operations raise import errors. This is an importer for well-formed Yosys
models, not an SMT-LIB conformance checker.

Lean checks the types of generated definitions and proofs about them.
The parser, operator mapping, state representation and Yosys synthesis
remain trust boundaries. There is no general translation-correctness
theorem. FP32 circuits here use bit-vector operations.

## Evidence and provenance

- [Canon.lean](Tests/Canon.lean) proves that every NaN maps to 0x7fc00000
  and all other 32-bit patterns pass through.
- [Counter.lean](Tests/Counter.lean) proves the initial value and enabled
  wrapping increment, including the disabled hold case.
- [Fma.lean](Tests/Fma.lean) proves reconstruction of input a.
  [FP32.lean](Tests/FP32.lean) checks input packing and selected arithmetic
  results. Its optional Z3 run checks 12 inputs each for add, multiply and
  fused multiply-add. For each input it requires SAT, then UNSAT for
  disagreement with Lean. These are concrete translation checks, not
  universal IEEE arithmetic proofs.
- [Checks.lean](Tests/Checks.lean) exercises operator boundaries and rejection.
- Tests/Fma.smt2 is an unchanged copy of the existing ARCH review artifact
  output/review/fma-smt-size/yosys.smt2. The canon, add and mul fixtures
  were exported with Yosys 0.67+post from the same directory's F32Fma.sv
  (SHA-256 de06350aea9e7e250dfbe8f8e9ebc94dea3181962e548a7bf5f4c87c5d00ed95).
  The Demo wrappers drive y with arch_f32_canon(a), arch_f32_add(a,b) or
  arch_f32_mul(a,b) using 32-bit ports. Passes were read_verilog -sv,
  hierarchy -top Demo, proc, flatten, opt_clean and write_smt2.
  The source snapshot is unnecessary for replay. Re-exporting with a new
  Yosys version may change field ordering or node numbers.

The project license is included in LICENSE. See [vendor/README.md](vendor/README.md)
for BSmtLib's upstream revision and separate licenses.

## NIC400 control assertions

### Protocol properties on generated RTL

Run from the repository root with the same tools as the transition replay.

```sh
./proofs/lean_yosys/Tests/Nic400/protocol.sh
```

### End-to-end Nic400Fabric proofs

The default replay also checks the composed fabric. To run just this part
from the repository root, use

```sh
./proofs/lean_yosys/Tests/Nic400/protocol.sh --fabric-only
```

[FabricQuery.lean](Tests/Nic400/FabricQuery.lean) builds a single induction
obligation from the flattened top, including the master ports, slave ports,
arbiters, interconnect wiring and default responder. This uses the default
3×4 design, 32-bit addresses and data, eight IDs per master and two bits
of master prefix. Destination 4 denotes the internal DECERR path.
[Fabric.lean](Tests/Nic400/Fabric.lean) imports this SMT query and exposes
its checked theorem. [FabricTrace.lean](Tests/Nic400/FabricTrace.lean)
applies that theorem to each successive pair of states in a run starting
with one sampled reset followed by uninterrupted operation. There is no
trace length bound. The script also asks Z3 to reach all 30 combinations
of master, destination and direction using short reset traces with ID 1.

* `route` and `route_iff` connect accepted AR/AW requests to the decoded
  port in the same cycle. External transfers preserve the extended ID,
  address, length, size, burst, lock, cache, protection, QoS and region.
* `conservation` proves accepted requests equal retired transactions plus
  the physical busy bit at every prefix for each (master, ID, direction).
  Retirement means accepted RLAST or B. `serialized` requires a retirement
  strictly between successive issues of the same key, even across slaves.
  Other IDs and directions may complete independently. Separate read and
  write bitmaps prevent same-cycle ID reuse and can reduce throughput.
* `provenance` and `pending_unique` trace each accepted response beat to
  a unique pending issue at the returning port, with matching ID, response,
  read data and LAST where applicable. Default reads return zero and both
  default channels return DECERR. `LegalSources` requires external targets
  to return only their own outstanding extended IDs. The default responder's
  history is derived from RTL.
* `every_write_beat` connects accepted W beats to an earlier AW and checks
  external data, strobes and LAST. The master holds AW ownership through
  WLAST because W carries no ID. `write_transaction` places accepted W beats
  between the dispatch and B retirement, including the final beat.
* `eventual_delivery` starts at **acceptance**. Under `Fair`, each destination
  repeatedly has a cycle with master READY and no competing return for that
  master. This is stronger than recurring READY because return arbitration
  has fixed priority. An external target eventually offers the matching
  final read beat or, after WLAST, the matching B. The master eventually
  offers WLAST and external WREADY recurs. These offers must persist until
  accepted. `Echo` requires the first external B transfer for that master
  and destination after WLAST to carry the dispatched ID. Default response
  progress follows from RTL, including a decreasing read burst counter.

The claims cover handshakes on Nic400Fabric. They exclude optional wrappers
and bridges, admission fairness, memory semantics, validation of WLAST
against AWLEN, and general AXI compliance. The proofs rely on ARCH, sv2v,
Yosys, the SMT translation and Lean's native `bv_decide` evaluation.
Replay prints theorem dependencies and independently cross-checks the
one-step obligation with Z3. The fabric import uses a large Lean thread
stack for the flattened combinational expressions.

### Individual module proofs

The module checks cover four modules at their default parameters.
[Protocol.lean](Tests/Nic400/Protocol.lean) builds independent contracts over
the flattened implementation at default parameters, without generated SVA.
The script runs Yosys driver checks, maps memories to registers, applies
`async2sync`, and exports the bit-vector transition relation with all ports.
Reset is sampled active low. Pulses between samples are outside this model.

Each safety query asks for a consecutive state pair violating the contract.
`invariant` checks reset, release from reset, and a step from an invariant
state with reset inactive at both samples. The step proves the next invariant
and the guarantee. `Progress` and `Order` use invariants established by
`Address` and `Queue`. These are induction obligations over arbitrary
state pairs. The one-step safety queries require no eventual readiness.

| Query | Scope and guarantee |
| --- | --- |
| Address | Nic400Read2x2, both masters and both slaves. Each eight-bit grant vector is one-hot or zero and grants only requests. A pending request is served or retained. The source handshake matches the decoded destination handshake with the master prefix, ID and all AR fields preserved. Masters must hold VALID and payload while stalled. The same stability is proved at the slave interface. |
| Progress | Under those same assumptions, a pending requester losing a ready cycle wins the following grant. Acceptance on that next cycle also requires READY. |
| Responses | Return arbitration selects one slave per master, preserves the selected beat and holds it under backpressure. Slaves must hold stalled responses stable. Both slaves may target the same master. |
| SameID | For each master and each of eight IDs, reset clears the busy bit. An AR handshake sets it, an accepted matching RLAST clears it, and a busy ID cannot be reissued. |
| Reads | All three Nic400DefaultSlave lanes. An accepted AR starts at beat zero with the captured ID and length. No later AR is accepted until the last beat retires. Each accepted beat advances the counter or ends the burst. RLAST, DECERR, zero data and stability under stalls are checked. |
| Writes | All three default-slave lanes. One AW is accounted for through WLAST and the corresponding B handshake, including simultaneous events and ID replacement. A stalled B holds its ID and DECERR. A new B becomes valid only after a WLAST handshake. AWLEN versus WLAST is outside this check. |
| WritePort | Nic400SlavePort. Shared AW, W and B transfers, payload integrity, grant ownership, phase changes and response routing. |
| Queue | IncrHwdataFifo. Reset empties the FIFO, occupancy stays in 0–16, handshakes advance the respective pointers, and only a push can update the tail word. A valid pop sees the head, stable during a stall. |
| Order | Every live 32-bit word retains its data and its rank relative to the head, moving one place forward on pop. Only rank zero retires. A push adds one new tail, including simultaneous push/pop and wraparound. |

Z3 proposes reset traces. Lean checks the entire trace with concrete state
literals by proving the negation of the trace unsatisfiable. The eight witnesses cover contention, a stalled burst, FIFO wraparound,
competing responses served separately, a stalled response with a new
competitor, same-ID reuse after retirement, a delayed write response and
overlapping writes on different lanes.
Replay fails if a requested scenario cannot be reached.

#### Arbitrary-length read histories

The same command checks the connection from the freshly generated
Nic400Read2x2 model to [History.lean](Tests/Nic400/History.lean).
[Protocol.lean](Tests/Nic400/Protocol.lean) generates a SameID query with
a symbolic master, slave and three-bit ID. It includes reset release,
preservation of address and response invariants, exclusion of ID reuse,
the busy-bit update, dispatch, arbitration and response forwarding.
[SameID.lean](Tests/Nic400/SameID.lean) names the query's SMT definitions
and reuses the imported UNSAT theorem by Lean definitional equality.
The kernel checks the conversion. No second RTL encoding is needed.

[Refinement.lean](Tests/Nic400/Refinement.lean) checks the issue and retire
predicates against the named AR and R ports. It derives the initial state
and step rules from the imported theorem and constructs a History by
induction on the number of cycles. For either master and any fixed ID,
every finite prefix since reset satisfies all four results.

| Theorem | Guarantee |
| --- | --- |
| balance | AR handshakes equal accepted RLAST beats plus the final busy bit. |
| serialized | Between any two AR handshakes there is a strictly intervening RLAST handshake, even across destinations. |
| unique_pending | Each RLAST handshake has exactly one unmatched request. No new request with that ID is accepted on the same cycle. |
| transaction_order | Completed tags form exactly the prefix of accepted tags of length equal to the RLAST count. The remaining suffix has zero or one element. |

Sample 0 has reset asserted. The next n samples are events with reset
inactive. A final inactive sample exposes the registers after event n.
Each adjacent pair satisfies the imported transition relation. Masters
must keep stalled AR requests stable. Before each matching RLAST handshake
there must have been more matching AR handshakes than prior completions.
This assumption uses only interface counts. The proof derives the busy
bit and address invariant internally.

Tags may identify individual acceptance cycles. The R channel has no
sequence number, so the observer attributes each completion to the unique
pending request for its master and ID. The balance and serialization
statements are independent of this attribution. Ordering is per master
and ID. Different IDs may complete out of order.

#### Fair delivery and payload provenance

[Delivery.lean](Tests/Nic400/Delivery.lean) uses the same imported theorem
on an infinite stream starting in reset and then remaining out of reset.
Every finite prefix satisfies the read history assumptions above. Both
slaves must keep RVALID and the complete beat stable while stalled.
The proof checks the symbolic selectors against the named RTL ports.

| Theorem | Guarantee |
| --- | --- |
| provenance | Each master R handshake has exactly one corresponding slave handshake for the same master and ID. RDATA, RRESP and RLAST match bit for bit. |
| two_ready | From any offered beat, two distinct samples of the target master's RREADY suffice for transfer of that exact beat. They can be arbitrarily far apart. |
| eventual_beat | If the master asserts RREADY infinitely often, every offered beat eventually transfers. |
| request_origin | Under source legality, each accepted beat comes from the slave selected by address bit 28 for the unique pending request. Its earlier AR handshake carried the original 32-bit address and extended ID. |
| eventual_delivery | With source legality and fairness, each accepted AR eventually has its own accepted RLAST from that destination. |

Source legality concerns each slave in isolation. A transferred beat must
belong to an earlier AR handshake on that slave with the same extended ID,
with no intervening accepted LAST for that ID on that slave. Lean rules
out an intervening completion from the other slave using serialization.

Fairness requires recurring master RREADY and an eventual matching final
beat **offered** by the slave after each dispatch. An offered beat need
not yet be accepted. If the first ready opportunity goes to a competitor,
the RTL grants the waiting source next and holds that choice through stalls.
There is no cycle deadline. These proofs start at AR acceptance and do
not establish acceptance of a perpetually stalled address, memory contents,
or slave burst length correctness.

Replay mutates temporary copies of the crossbar to forget outstanding
requests, retain priority after a transfer, and invert one return data path.
Both Lean and Z3 must find counterexamples to the one-step contracts.

#### Write ordering, payloads and fair completion

The protocol replay also builds the three-input Nic400SlavePort at its
default parameters. [WriteQuery.lean](Tests/Nic400/WriteQuery.lean)
checks the AW lock owner and the three thread states over arbitrary
consecutive samples. [WritePort.lean](Tests/Nic400/WritePort.lean)
imports this query and uses the same definition exposure as the read
proof. [WriteHistory.lean](Tests/Nic400/WriteHistory.lean) derives the
following results from reset and the generated transition relation.
Every finite prefix of a stream after reset is covered.

| Theorem | Guarantee |
| --- | --- |
| conservation | On a lane, accepted AW minus accepted WLAST equals the data phase bit. Accepted WLAST minus B handshakes equals the response phase bit. At most one transaction is outstanding. |
| interface_counts | For AW, W and B separately, shared handshakes equal the sum of the three lane counts. Each shared transfer has a unique owner. |
| serialized, ordered | Consecutive addresses on one lane have an intervening B handshake. No other AW can transfer on the shared port until the current burst has transferred WLAST. |
| w_provenance, payload_history | Each W beat belongs to the preceding AW owner. Address, ID, length and sidebands match at AW. The complete sequence of accepted data, strobes and WLAST is preserved across the port. |
| b_provenance | The response follows an accepted AW and WLAST. The port preserves BID and BRESP. Matching BID back to the original AWID requires the downstream ID echo assumption. |
| eventual_delivery | Every accepted AW eventually reaches an accepted WLAST and then an accepted B under the conditions below. |

The write proof uses a stream with reset asserted at sample zero and
inactive thereafter. Safety and ordering require no readiness fairness.
The master index occupies the high two ID bits. The upstream master port
is responsible for inserting the correct prefix. For each lane, liveness
assumes the master eventually offers a final beat after AW, the slave
eventually offers a response with the lane's prefix after WLAST, and
both WREADY and that lane's BREADY recur. A blocked final beat or
matching response must stay offered until ready. The proof gives no
cycle bound and starts at AW acceptance. It does not check AWLEN against
WLAST, memory updates, pre-acceptance starvation or interconnect wiring. The separate fabric
proof above checks the wiring.

The port holds AW ownership through WLAST because AXI4 carries no WID.
This serializes the data bursts at one slave. A different master can
issue while an earlier B response is pending. Only the lane named by
the response prefix requests the B lock. A reset trace exercises a stalled
two-beat burst, a competing address and responses in reverse order across
masters. Replay restores independent AW/W arbitration, removes the B
prefix guard and corrupts WDATA in separate temporary designs. Each
mutation must produce a counterexample in both Lean and Z3.

The abstract history lemma uses ordinary induction. The connected results
inherit native `bv_decide` from the RTL proof. The ARCH to RTL flow, Yosys
model generation, SMT translator and selection of the interface signals
remain part of the trust boundary.

### Replay all 168 thread transitions and two mutation tests

From the arch-com repository root run

```sh
./proofs/lean_yosys/Tests/Nic400/replay.sh
```

Install Cargo, the Lean toolchain in `lean-toolchain`, sv2v, Yosys, Z3 and
standard POSIX shell tools. Tested with Lean 4.34.1, sv2v 0.0.13, Yosys
0.67+post (b8e7da6f4) and Z3 4.15.4. The command builds ARCH and the Lean
library, then generates fresh RTL and SMT in a temporary directory.
The four pinned fixtures below are independent of this run.

[transitions.txt](Tests/Nic400/transitions.txt) lists the module, assertion
label and expected destination for each transition. Review changes to this
inventory against the source thread semantics. The extractor rejects missing,
duplicate and unexpected thread assertions and changed destinations.
It takes guards from the emitted SVA, so this check cannot establish the
correctness or reachability of every guard.

For each of ten modules, Lean proves one UNSAT theorem covering the
disjunction of all single-step violations with reset inactive at both
samples. The replay uses native `bv_decide` and prints the theorem axioms.
It checks the generated thread properties only. The RTL export, probe
extraction, Yosys transformations and SMT importer remain trusted.

The two negative tests change one RTL assignment each, keeping the original
assertions intact. Nic400Read2x2 discards a stalled response and
Nic400DefaultSlave continues a burst after the final beat. Each test isolates
the affected assertion and requires a Lean counterexample. Z3 checks the
same concrete current and successor states against the mutated query.
A timeout, unsupported operation or missing assignment fails the replay.
These witnesses show a one-step violation without asserting reachability
from reset.

### Pinned model checks

Run the included Lean proofs and optional independent Z3 witness checks
from this directory.

```sh
lake build
lake env lean -s65536 Tests/Nic400/Proofs.lean
lake env lean --run Tests/Nic400/Reach.lean
```

All four models use Yosys bit-vector states (`write_smt2 -stbv`). The query
importer resolves the resulting nullary sort aliases. The pinned SMT files
include the source assertions as comments. Each query asks for **any**
violation, so a single UNSAT proof covers the complete disjunction.

- Nic400Read2x2 has 20 generated wait-until properties. Under the transition
  relation, a violation requires the antecedent in the current state and a
  false consequent in the successor. Both samples must have reset inactive.
  The proof ranges over arbitrary state pairs satisfying that relation.
  Threads t4 through t7 each split the s0 response transition into pending
  and complete properties. Each requires one exact next state. Eight
  additional checks compare the generated guards against the response
  valid, ID, arbitration preference, current state, reset and receiving master ready signals.
- Nic400DefaultSlave has 27 transition properties across three masters.
  The model starts from the complete default slave, including the latched
  read lengths used to choose between continuing and ending a burst.
  Yosys checks for conflicting drivers before output pruning.
- Nic400SlavePort has 15 transition properties. Its arbitration logic
  uses 32-bit `bvsrem`. Both importers translate signed remainder directly
  to Lean's `BitVec.srem`, including the SMT-LIB zero-divisor result
  (the dividend). Regeneration checks that the model retains `bvsrem`
  without a techmap or ABC pass.
- IncrHwdataFifo has four generated properties over the FIFO itself: an
  occupancy bound and three step checks (the count rises by one on a
  push, falls by one on a pop, and otherwise holds). The query checks
  that the generated count is the five-bit pointer difference, that
  reset gives occupancy zero, that a transition preserves occupancy at
  most 16, that the generated bound holds in every such state, and each
  step check across one transition out of reset. The two generated
  checks on the producer (`push_valid` and `push_data` hold while
  waiting) constrain the inputs, which are free here, so they are not
  part of the query.
- Reach.lean separately checks bounded reset traces with free inputs. All
  62 thread triggers can fire at sample 4 after reset at sample 0. For the
  four split transitions, both ready outcomes are reachable. The FIFO
  witnesses exercise full and empty backpressure and accepted transfers.
  These 66 SAT checks establish reachability in the model, without assuming
  protocol constraints. They are separate from Lean's safety proofs.

To regenerate, run `proofs/lean_yosys/Tests/Nic400/regenerate.sh`. The
script first builds the debug compiler from this checkout with
`cargo build --bin arch`, so it cannot run a binary older than the source.
Set ARCH_BIN to an absolute path to use another compiler as it is. The pinned exports used the ARCH 0.74.2 (base 8cbb2f2cb) with split
overlap assertions and symbolic vector reset coverage, sv2v 0.0.13 and Yosys 0.67+post (b8e7da6f4).
Regeneration also uses awk and Z3. The script copies sources to a temporary
directory. It exposes the two specific assertion templates as keep wires
before stripping translate_off blocks, flattens the design and prunes logic
outside the observed control signals. The .tail files provide the violation
queries and additional checks. Review this template extraction, the RTL
translation and the queries as part of the trust boundary. The sampled
async2sync model does not capture reset pulses between samples. No general
SVA parser or whole-fabric proof is implied by the transition assertions.
