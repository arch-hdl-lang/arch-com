# YosysLean

Import a flattened Yosys `write_smt2` model as executable Lean 4 definitions
and prove properties about its signals or transition relation. Copy this
directory alone. The importer and its BSmtLib parser are written in Lean.
There are no Lake package downloads, ARCH dependencies or solver calls
during import.

## Quick start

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
extensions, bitwise logic, add, subtract, multiply, signed remainder (`bvsrem`), negation, shifts and
signed and unsigned comparisons. See [Translate.lean](YosysLean/Translate.lean)
for exact arities. Flatten hierarchy and lower memories before export.
Arrays, division, let bindings, quantifiers, SMT floating-point sorts, solver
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
  valid, ID, current state, reset and receiving master ready signals.
- Nic400DefaultSlave has 27 transition properties across three masters.
  The model starts from the complete default slave, including the latched
  read lengths used to choose between continuing and ending a burst.
  Yosys checks for conflicting drivers before output pruning.
- Nic400SlavePort has 15 transition properties. Its arbitration logic
  uses 32-bit `bvsrem`. Both importers translate signed remainder directly
  to Lean's `BitVec.srem`, including the SMT-LIB zero-divisor result
  (the dividend). Regeneration checks that the model retains `bvsrem`
  without a techmap or ABC pass.
- IncrHwdataFifo has two generated same-cycle properties. A push cannot be
  accepted when full and a pop cannot be accepted when empty. The query
  also checks that reset gives occupancy zero and that a transition
  preserves occupancy at most 16, using the five-bit pointer difference.
- Reach.lean separately checks bounded reset traces with free inputs. All
  62 thread triggers can fire at sample 4 after reset at sample 0. For the
  four split transitions, both ready outcomes are reachable. The FIFO
  witnesses exercise full and empty backpressure and accepted transfers.
  These 66 SAT checks establish reachability in the model, without assuming
  protocol constraints. They are separate from Lean's safety proofs.

To regenerate, build the compiler with `cargo build --bin arch` at the
repository root and run `proofs/lean_yosys/Tests/Nic400/regenerate.sh`.
The script uses the local debug binary unless ARCH_BIN specifies an absolute
path. The pinned exports used the ARCH 0.74.2 (base 8cbb2f2cb) with split
overlap assertions and symbolic vector reset coverage, sv2v 0.0.13 and Yosys 0.67+post (b8e7da6f4).
Regeneration also uses awk and Z3. The script copies sources to a temporary
directory. It exposes the two specific assertion templates as keep wires
before stripping translate_off blocks, flattens the design and prunes logic
outside the observed control signals. The .tail files provide the violation
queries and additional checks. Review this template extraction, the RTL
translation and the queries as part of the trust boundary. The sampled
async2sync model does not capture reset pulses between samples. No general
SVA parser, AXI data integrity proof or whole-fabric proof is implied.
