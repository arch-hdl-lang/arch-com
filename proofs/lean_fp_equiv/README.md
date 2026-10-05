# ARCH FP — Lean equivalence backend (prototype)

A third renderer of the **one** in-Rust description of each FP operator. The
operators are defined once in `src/fp_ops.rs` against the shared bit-vector IR
(`src/fp_ir.rs`); that IR renders to:

| renderer | output | consumer |
|---|---|---|
| `render_sv` | synthesizable SystemVerilog | `arch build` |
| `render_smt` | SMT-LIB2 `define-fun`s | `arch formal` / z3 / cvc5 (`tests/fp_test.rs`) |
| **`render_lean`** | **Lean 4 `BitVec` `def`s** | **this project** |

Because all three come from the same source, a Lean proof here transfers to the
synthesized RTL with no hand-transcription — the same guarantee the SMT backend
already gives, extended to a structured prover.

## Why add Lean to a working SMT campaign

The SMT backend discharges, *exhaustively*, everything that has no multiplier:
f32 compares / conversions / `add` / `sub` over all 2^64 inputs, and all bf16
arithmetic over 2^32 (see `tests/fp_v1/smt_proof/README.md`). The wall is the
**multiplier-bearing** f32 ops, `mul` and `fma`: a 24×24 multiplier-equivalence
miter is SAT-hard for any bit-blaster — z3, cvc5, and Lean's `bv_decide` alike.

A structured prover clears that wall by *not bit-blasting*. Following the FLoPS /
Flocq "triangle of correctness", the proof lifts the bit pattern to an algebraic
`(sign, significand, exponent)` view with a rational/real value and shows the
operator computes `RoundToNearestEven(a·b)` structurally — the 24×24 array
collapses to a single `Nat`/`Int` multiply whose algebra Mathlib already knows.
That reasoning has no natural home in QF_BV; it does in Lean.

## Layout

```
lakefile.toml            dependency-free (Lean core BitVec + bv_decide; no Mathlib)
lean-toolchain           leanprover/lean4:v4.30.0  (matches proofs/lean_thread_lowering)
ArchFpEquiv.lean         root: imports Model + Spec + Equiv
ArchFpEquiv/Model.lean   GENERATED snapshot of every operator (regen below)
ArchFpEquiv/Spec.lean    Tier-2 multiply: special-value lattice + finite reduction (proved)
ArchFpEquiv/Round.lean   Tier-2 rounder: sign/zero/exact-round-trip + 1·x=x + msb bridge (proved)
ArchFpEquiv/RoundCore.lean  Tier-2 rounding kernel: guard/sticky = nearest-even (proved, pure Nat)
ArchFpEquiv/Equiv.lean   Tier-1 structural lemmas (proved) + the rounder crux + derived mul
scripts/regen_model.sh   re-render Model.lean from the IR
```

## Regenerate the model

```
proofs/lean_fp_equiv/scripts/regen_model.sh
# == cargo run --release --example dump_fp -- lean  (+ provenance header)
```

`Model.lean` is checked in as a snapshot so the project reads standalone, but it
is generated — never edit it by hand; change `src/fp_ops.rs` and regenerate.

## Status

Built clean under **Lean v4.30.0** (`lake build`), **zero `sorry`**. The model
elaborates, five structural theorems are **machine-checked by `bv_decide`**
(driving the bundled `cadical`), and the Tier-2 multiply rounder crux
`arch_round48_correct` is **fully proved** against the value-level IEEE-754 RNE
spec `roundNE_f32` — no Mathlib, no external floating-point library. `#print axioms`
shows no `sorryAx`: only `propext` / `Classical.choice` / `Quot.sound` and the
LRAT-checked `bv_decide` certificates.

**`f32 fma` is now fully proved too** (`ArchFpEquiv/Fma.lean`). The shared rounder
is re-instantiated at fma's exact-wide width (`arch_round470_correct`, width 470 —
the rounding-bridge lemmas `RoundBridge.roundupBit`/`round_step` were generalized
to `BitVec N` so mul (50) and fma (472) share them). Because the alignment is
exact-wide, fma's `mag` is the *exact* product±addend (no bounded-alignment crux),
so `arch_fma_f32_finite_correct` follows from a structural `bv_decide` reduction
(`fma_reduce`, multiplier identical on both sides) plus that rounder. Every
`arch_fma_f32` branch is covered: finite non-cancel / cancel / `c=0` (rounded
product) / product`=0` (the proved adder) / NaN / `0·∞` / `∞−∞` / `∞`-product /
`∞`-addend. `f32 mul`, `add`, `sub`, and `fma` are now all proved (mul/fma here,
add/sub by the exhaustive SMT backend).

**`bf16_fma` is *not* correctly-rounded — and that is by design, not a gap.** It
implements **fused f32-accumulate**: widen→one correctly-rounded f32 fma (proved
here)→round f32→bf16. The narrow is a second rounding, and double rounding here is
*not* innocuous (the "≥ `2p+2` margin" reasoning is a known fallacy for round-to-
nearest — `RNE_p(RNE_q(x)) ≠ RNE_q(x)` in general; fails at `p=4,q=1`). Empirically
the bf16 result differs from the correctly-rounded `a·b+c` on ~0.37 % of finite
inputs, always by 1 ULP (witness `a=0x2a20,b=0x51a6,c=0x9359` → arch `0x3c50`,
correct `0x3c4f`; the f32 result lands on a bf16 midpoint). This is the same
f32-accumulate convention NVIDIA Tensor Cores / TPUs use; the f32→bf16 narrow is
**bit-identical to PyTorch's `round_to_nearest_even`**, and arch's bf16
`mul`/`add`/`sub` match PyTorch `c10::BFloat16` bit-for-bit (arch's *fused* fma is
strictly more accurate than PyTorch's non-fused scalar `a*b+c`). So the meaningful
Lean theorem for bf16 fma is the **f32-accumulate characterization**
`arch_bf16_fma = narrow(roundNE_f32 …)` (true, derivable from the f32 result) —
*not* `= roundNE_bf16(a·b+c)`, which is **false**.

**Proven (`bv_decide`, no IEEE spec needed — pure `BitVec` facts about the real
emitted operators):**

| theorem | what it establishes | solver |
|---|---|---|
| `arch_f32_eq_comm` | equality comparator is symmetric (incl. NaN) | instant |
| `arch_f32_lt_gt_mirror` | `lt a b = gt b a` (the swapped-operand construction) | instant |
| `arch_bf16_eq_comm` | bf16 compare symmetry through the widen path | instant |
| `arch_f32_sub_is_add_neg` | `sub a b = add a (b ⊕ sign)` — the shared adder core was wired right | ~34 s |
| `arch_f32_add_comm` | **full f32-adder datapath is commutative** (align + rounder) | ~45 s |

`add_comm` is the load-bearing one: it bit-blasts the *entire* ~56-bit adder, and
because commutativity is non-symmetric in the operands, no abstraction shortcut
could fake it — so it also proves the bit-blast is genuine. Getting it to go
through is what forced the comparison encoding to be `BitVec.ofBool` rather than a
`Prop`-conditioned `if` (which `bv_decide` abstracts as an opaque variable).

**Tier 2 — IEEE arithmetic (`Spec.lean` + `Equiv.lean`).** The multiply case is
carried most of the way:

| result | status |
|---|---|
| multiply special-value lattice (NaN prop, `∞·0=NaN`, `∞·x=∞`, `0·x=0`) — 8 laws | **proved** (`bv_decide`; the rounder/multiplier branch is pruned, so each is sub-second) |
| `mul_finite_reduces`: `mul a b = round48(sy, mant_a·mant_b, e0)` for finite nonzero | **proved** (`bv_decide`, structural — the 24×24 multiplier is identical on both sides, *not* a multiplier-equivalence) |
| `arch_f32_mul_finite_correct`: finite `mul` is RNE of the exact product | **derived** from the reduction + the rounder crux below |
| rounder shape: `round48_sign` (sign preserved), `round48_zero` (0 → ±0) | **proved** (`bv_decide`, `Round.lean`) |
| `round48_exact_normal` / `round48_exact_subnormal`: rounding any representable value is the identity | **proved** — `arch_round48_correct` on the entire *exact* sub-domain |
| `mul_one_left` / `mul_one_right`: `1·x = x` for every non-NaN `x` | **proved** end-to-end (constant operand → no variable multiplier) |
| `msb_index_finds_msb`: the binary-search clz finds the true MSB (`sig >>> p = 1`) | **proved** (`bv_decide`, exhaustive over 2^48) |
| `msb_index_bound`: value-level `2^p ≤ sig < 2^(p+1)` | **proved** (bit→`Nat` bridge, Lean-core lemmas only — no Mathlib) |
| `RoundCore.rne_matches`: guard/round/sticky = round-to-nearest-even integer division | **proved** (pure `Nat`, the rounding kernel) |
| `RoundProof.struct_eq_spec`: `round48_struct = roundNE_f32` (all cases) | **proved** (subnormal / normal / overflow, via `kept_unified` + `kept_clean_range` + `carry_bit` + the exponent bridges) |
| `arch_round48_correct`: the shared rounder rounds correctly | **proved** (`rw [arch_eq_struct]; exact struct_eq_spec`, on the `-298 ≤ e0 ≤ 208` window discharged by `Spec.e0_bounds`) |

### How the rounder crux was closed (Lean core only)

The inexact rounding direction — the heart of `arch_round48_correct` — reduces to
two arithmetic kernels, **both proved with Lean core alone** (the Mathlib olean
cache is egress-blocked here, so this was done without it):

* `Round.msb_index_bound` — normalization: arch's binary-search clz finds the true
  MSB, giving `2^p ≤ sig < 2^(p+1)` (`bv_decide` for the bit fact, `Nat` lemmas +
  `omega` for the bound). `Round.msb_index_eq_log2` then identifies it with the
  canonical `Nat.log2`, so downstream value lemmas use core `Nat.log2` directly.
* `RoundCore.rne_matches` — rounding: arch's `guard ∧ (sticky ∨ odd)` equals
  `rneQuot` (round-to-nearest-even of `n / 2^sh`), where `guard ⟺ half ≤ r`,
  `sticky ⟺ r % half ≠ 0`, ties-to-even — proved in pure `Nat`.

The **final assembly** (`RoundProof.lean`) threads these through the real datapath:
`arch_eq_struct` transcribes `arch_round48` bit-exact (`bv_decide`) to a named-stage
`round48_struct`, then `struct_eq_spec` proves `round48_struct = roundNE_f32` by
case analysis over the sig=0 / subnormal / normal / overflow output cases. The
load-bearing bridges are `kept_unified` (arch's kept significand = the value-level
`kept` across the left-shift / rounding / deep-underflow shift regimes),
`kept_clean_range` (a normalized kept lands in `[2^23, 2^24]`, so the carry bit
decides exactly `2^24 ≤ kept`), `carry_bit`, the packing identities
`combine'`/`combine_sub`, and the 16-bit→`Int` exponent bridges
(`exp_facts`/`sh_normal`/`sh_sub`/`toInt_add_of_bounds`). No dyadic/`Rat` model and
no SMT `FloatingPoint` theory were needed — the value-level RNE spec `roundNE_f32`
is a concrete `Nat`/`Int` definition, and the whole equivalence is core `BitVec` +
`omega` + the two kernels.

The only precondition is the multiply-relevant exponent window `-298 ≤ e0 ≤ 208`
(outside it arch's 16-bit exponent arithmetic genuinely wraps and the equation
fails). It is discharged at the use site by `Spec.e0_bounds` (each `eunb ∈
[-149,104]` for a finite nonzero input, summed), so `arch_f32_mul_finite_correct`
needs no extra hypotheses beyond `finiteNonzero a/b`.

This is the algebraic-lifting approach landing concretely: the multiplier theorem
never faced a SAT wall. `mul`'s special values are proved, its finite case is
*reduced* (`bv_decide` handles it because the multiplier occurs identically on both
sides, like `sub_is_add_neg` — never a multiplier-equivalence), and everything
collapses onto the now-proved op-independent rounder lemma. Being shared, it also
unlocks `add`/`fma` once their pre-rounding values are named the same way.
(`add`/`sub` are independently already machine-proved over all 2^64 inputs by the
SMT backend.)

`arch_round48`/`arch_decode_mant`/`arch_decode_eunb` are emitted into the Lean
`Model` only (via `fp_ops::lean_extra_functions`); the `arch build` SV and `arch
formal` SMT are byte-for-byte unchanged.

**Also verified (`cargo test`):** the `render_lean` renderer and its output
(`src/fp_ir.rs` unit tests `renders_both_dialects`, `lean_renders_every_op_kind`).

The separate [Lean-to-SMT renderer correspondence check](../../tests/fp_v1/smt_proof/README.md#lean-to-smt-renderer-correspondence-artifact-level-check)
compares emitted Lean expressions with emitted SMT-LIB expressions by local
QF_UFBV miters. It covers all current shared functions, including those newer
than this checked-in Lean proof snapshot. It is an external solver-checked
artifact check with a trusted Lean-subset parser, **not** a Lean-kernel-checked
renderer theorem; the model-regeneration/unit tests alone do not establish
semantic renderer correspondence.

## Post-freeze block-dot proof and replay

`ArchFp.arch_block_result_cases` in `ArchFpEquiv/BlockExecutionBound.lean`
proves the finite/error-bound versus nonfinite/overflow-witness split for
1–32 finite elements in E2M1/E2M3/E3M2/E4M3/E5M2 and E8M0 scales other than 255.
The bound includes reduction rounding, both scale roundings and underflow.
It is a theorem about the concrete Lean model, with native proof evaluation
and compiler/RTL correspondence remaining explicit trust.

See [scope, formula, versions and replay commands](../../tests/fp_v1/synth/POSTER_PROOF_RESULTS.md).
The included scalar value/RNE bridges are dependencies of this block theorem;
they do not import SMT solver verdicts into Lean. The independent pipeline
cross-check uses SymbiYosys and is documented separately in
[SBY_PIPELINE.md](../../tests/fp_v1/synth/SBY_PIPELINE.md).

## Build

```
cd proofs/lean_fp_equiv && lake build
```

Requires the `leanprover/lean4:v4.30.0` toolchain (elan reads `./lean-toolchain`).
Dependencies include the pinned Mathlib revision in `lake-manifest.json`,
Lean core `BitVec`, and bundled `bv_decide`/`cadical`.
`add_comm` (~45 s) and `sub_is_add_neg` (~34 s) carry raised `bv_decide`
`timeout`s; the rest are instant.
