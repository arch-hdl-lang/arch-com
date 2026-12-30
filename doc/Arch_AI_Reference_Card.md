# Arch HDL — AI Reference Card

*Compact AI context for hardware generation · v0.60.0 · Put this in context, add design intent, paste compiler errors to self-correct.*

---

## 1. Universal Block Schema

Every construct uses the same layout:

```
keyword Name
  param NAME: const = value;          // untyped int → parameter int (32-bit)
  param NAME: const = value where ConstExpr; // optional compile-time constraint, e.g.:
                                       //   param SIZE: const = 8 where SIZE > 0 and (SIZE & (SIZE - 1)) == 0; // power of two
  param NAME[hi:lo]: const = value;   // width-qualified → parameter [hi:lo]
  param NAME: UInt<W> = value;        // logic-typed → parameter [W-1:0]
  param NAME: FP32 = value;           // FP32-typed → parameter [31:0] (bit pattern, e.g. 4096.0)
  param NAME: BF16 = value;           // BF16-typed → parameter [15:0]
  param NAME: type = SomeType;        // compile-time type parameter

  port name: in TypeExpr;
  port name: out TypeExpr;
  port name: initiator BusName;       // bus port (initiator perspective)
  port name: target BusName;          // bus port (directions flipped)

  generate for i in 0..N-1           // generated ports / instances
    port p[i]: in UInt<8>;
  end generate for i

  generate if PARAM > 0              // conditional ports
    port opt: out Bool;
  end generate if

  assert name: expression;
  cover name: expression;
end keyword Name
```

**Identifiers:** casing (PascalCase modules, snake_case signals, UPPER_SNAKE params) is a recommendation, not enforced. One naming rule *is* a hard error: an identifier must not collide with an IEEE 1800-2017 SystemVerilog reserved word (`always`, `case`, `logic`, `priority`, `table`, `wire`, ... ~240 total) — every declared name is emitted verbatim as the SV identifier of the same spelling, so `reg table: ...` fails `arch check` with `'table' is a reserved SystemVerilog keyword`. Rename it (`table_`, `s_table`, `lut`, ...).

**Signal assignment:**

```
// ── Combinational (let) ──────────────────────────────────────────────────
let x: UInt<32> = a + b;            // declare new wire, type required
let out_port = acc;                  // assign to existing output port or wire
                                     //   (no type — inferred from declaration)
wire w: UInt<8>;                     // declare wire; drive it in comb block
comb                                 // multi-assignment / conditional
  if sel
    w = a;
  else
    w = b;
  end if
  other_port = w;
end comb

// ── Registered (seq) ─────────────────────────────────────────────────────
reg r: T reset rst => 0 sync high;  // register with reset (value after =>)
reg r: T init 0 reset rst => 0;    // init sets SV declaration initializer
reg r: T reset none;                 // register without reset
reg default: reset rst => 0;         // wildcard default for all regs in scope
reg r: UInt<8>;                      // inherits reset from reg default
reg data: UInt<32> guard valid_r;    // guarded (no reset) — valid_r tells consumers when data is live;
                                     //   --check-uninit silences spurious read warnings AND catches the
                                     //   producer bug (valid_r=true but data never written)
// Registered output port — latency is visible in the port signature.
// Assign with `@N <= Y` in seq; reads as "Y will be in q N cycles from now".
port q: out pipe_reg<UInt<8>, 1> reset rst => 0;    // 1-cycle registered output
port q: out pipe_reg<UInt<8>, 3> reset rst => 0;    // 3-cycle output pipe
                                                     // q@N <= Y in seq; bare q <= Y is an error for N>1

// Legacy `port reg` — DEPRECATED (identical SV as pipe_reg<T, 1>, but
// hides the latency in a keyword instead of the port signature).
// Still accepted; triggers a compile-time warning. Silence with
// ARCH_NO_DEPRECATIONS=1 during migration.
port reg q: out UInt<8> reset rst => 0;              // 1-cycle registered output
port reg dout: out UInt<32> guard dout_valid;        // port form of guarded reg
pipe_reg delayed: source stages 3;                   // N-stage internal delay chain

// OUTPUT TIMING (critical for FSM outputs):
//   port q: out T                   → comb (=), output reflects state same cycle
//   port q: out pipe_reg<T, 1> ...  → seq q@1 <= ...; 1-cycle latency
//   port q: out pipe_reg<T, N> ...  → seq q@N <= ...; N-cycle latency (cascade)
// Do NOT default outputs to pipe_reg. Choose timing from the prompt/waveform.
// Use plain port + comb for combinational, same-cycle FSM, or level-sensitive outputs.
// Use pipe_reg<T, N> only when a registered/flopped output and its latency are intended.

default seq on clk rising;           // set default clock for all seq blocks

seq on clk rising                    // clocked process — uses <=
  r <= expr;                         // compiler auto-generates if(rst) guard
  p <= expr;                         // no reset guard (reset none)
end seq

seq                                   // default-clock block; still uses end seq
  r <= expr;
end seq
```

**Conditionals**

A statement condition is followed directly by its body: **no `then` keyword** after `if` or `elsif`. Use `elsif` for a chained branch and close the chain with `end if`.

```text
if <condition> <statements>
{ elsif <condition> <statements> }
[ else <statements> ]
end if
```

Here `{ ... }` means zero or more repetitions and `[ ... ]` means optional syntax; these brackets are grammar notation, not source code.

An `if` is a statement, not an expression. For a conditional value, use `<condition> ? <true_expression> : <false_expression>`, for example `let selected: UInt<8> = sel ? a : b;`. Do not write `let selected: UInt<8> = if sel then a else b;`.

Statement example:

```
if cond_a
  r <= val_a;
elsif cond_b
  r <= val_b;
else
  r <= val_c;
end if
```

**unique if / unique match** — assert mutual exclusivity; emits SV `unique if` / `unique case`:

```
unique if sel == 0
  y = a;
else
  y = b;
end if

unique match opcode
  0 => r <= a;
  1 => r <= b;
  _ => r <= 0;
end match
```

`match` arms are **priority-ordered**: the `_` wildcard must be the **last** arm (an arm after `_` is an unreachable-pattern compile error, and at most one `_` is allowed). A bare name (`FOO =>`) is a constant comparison, not a catch-all, so it may go anywhere.

`match` in `comb` uses `=`; in `seq` uses `<=`. Exhaustive enum match (all variants listed) satisfies the latch check without needing `_` wildcard:

```
comb
  match color
    Color::Red   => out = 1;
    Color::Green => out = 2;
    Color::Blue  => out = 3;
  end match
end comb
```

**For loops** (runtime, in comb/seq blocks):

```
for i in 0..7
  out[i] = data[7 - i];            // inclusive range, emits SV for loop
end for

for i in {0, 3, 7, 15}
  mask[i] = true;                  // value-list, compile-time unrolled
end for
```

Range `for` = runtime SV loop; value-list `for` = compile-time unroll; `generate for` = ports/instances.

---

## 2. Types

```
UInt<N>  SInt<N>  Bool  Bit
FP32  BF16                                    // IEEE-754 binary32 / bfloat16 (v1; see §2a)
FP8E4M3  FP8E5M2                              // OCP OFP8 8-bit floats (v1; see §2a)
FP4E2M1  FP6E2M3  FP6E3M2                     // OCP MX sub-8-bit elements: STORAGE-ONLY as scalars (conversions + literals; no + - * / compares / is_nan) — block ops via ScaledVec, §2a
E8M0  UE4M3                                    // block SCALE types: NOT floats, no scalar arithmetic. E8M0 = 2^(e-127) (no zero, 0xFF=NaN); UE4M3 = NVFP4 scale (has a zero, 0x7F=NaN) — used as ScaledVec<_,_,Scale>, §2a
Clock<Domain>  Reset<Sync|Async, High|Low>   // polarity defaults High
Vec<T,N>
struct S  { f: T; }
enum E   { A, B, }
```

- `SysDomain` is built-in — no `domain SysDomain end domain SysDomain` needed
- `domain SysDomain freq_mhz: N` (top-level or in a package) sets the built-in's frequency and never needs `use`; conflicting `freq_mhz` re-declarations are an error. An undeclared `Clock<D>` is an implicit domain with no frequency
- Package names are visible in the package's own file and in files that `use` it — nowhere else
- `Bool` and `UInt<1>` are identical — freely assignable, bitwise ops on 1-bit return Bool
- `Bit` is an alias for `UInt<1>`
- No current `Future<T>` / `await` / user-visible `Token<T>` API. TLM concurrency is expressed with worker threads, `generate_for`, direct-call `fork/join` cohorts, and RHS-fork groups.
- `Clock<Domain>` may be `out` — use a `comb ... end comb` block for passthrough, gating, or division. For integrated latch-based gating use the `clkgate` construct.
- **`struct` packed bit layout: declaration-first = MSB** (SV convention). A TB reading a struct-typed signal as an integer finds the first-declared field in the top bits, last-declared at the LSBs.

**Width conversions** (always explicit):

```
x.trunc<N>()   // lowest N bits (SV: N'(x)); N must be < source width
x.zext<N>()    // zero-extend; N must be > source width
x.sext<N>()    // sign-extend; N must be > source width
x.resize<N>()  // direction-agnostic: widens or narrows; no direction check
               // UInt/Bool → N'($unsigned(x)); SInt → N'($signed(x))
               // use when N is a param or direction varies by instantiation
x[hi:lo]       // bit-slice, constant range (SV: x[hi:lo])
x[start +: w]  // variable part-select, grows up from start (SV: x[start +: w])
x[start -: w]  // variable part-select, grows down from start (SV: x[start -: w])
x[i]           // single bit extract
```

**Bit-slice/part-select base — any expression (arch#813 P1):** `[hi:lo]` and `[start +: w]`/`[start -: w]` accept any base, including arithmetic/logical/shift/ternary expressions and chained slices (`a[7:4][1:0]`). SystemVerilog's own select grammar composes only with an identifier, indexed access, or field access — not a parenthesized expression — so a base SV can select from directly (`a`, `v[i]`, `s.field`) is emitted as-is, and any other base is bound to a compiler-generated named temporary (`arch_idx_base_N`) that the slice then applies to: `(a + b)[s +: 4]` emits `logic [...] arch_idx_base_0; assign arch_idx_base_0 = a + b; assign w = arch_idx_base_0[s +: 4];`. This is the same automatic hoist the single-bit `expr[i]` form has always used (arch#650), including for a base that reads a `for`-loop iterator, hoisted into the loop body (arch#861). No source-level workaround needed. For same-width modular arithmetic specifically, prefer a wrapping op (`+%`/`-%`/`*%`) — it produces a same-width value with no temporary at all. Verified dual-simulator: Icarus Verilog 12.0 (`iverilog -g2012` + `vvp`) and Verilator 5.048, both compiling and agreeing on values for arithmetic/chained-slice/shift/ternary/literal/concat/replication/function-call/size-cast bases. Full rationale and examples: spec §3.2.1.

**Cast direction rules** (compiler-enforced when source width is known):

| Method | Error if N == src | Error if N < src | Error if N > src |
|--------|------------------|-----------------|-----------------|
| `.trunc<N>()` | yes (no-op) | — | yes (widens) |
| `.zext<N>()` | yes (no-op) | yes (narrows) | — |
| `.sext<N>()` | yes (no-op) | yes (narrows) | — |
| `.resize<N>()` | — | — | — |

**Built-in functions:**

```
onehot(index)  // one-hot decode: 1 << index; width inferred from context
$clog2(expr)   // ceiling log2 (SV: $clog2(expr))
signed(expr)   // same-width reinterpret to SInt (SV: $signed(expr))
unsigned(expr) // same-width reinterpret to UInt (SV: $unsigned(expr))
```

**Signedness reinterpret** (same width, no N needed):

```
signed(x)      // UInt<8> → SInt<8>  (SV: $signed(x))
unsigned(x)    // SInt<8> → UInt<8>  (SV: $unsigned(x))
```

Use `signed()` for signed arithmetic chains: `signed(a) + signed(b)` → `SInt<9>`

**Arithmetic:** `UInt<8> + UInt<8>` → `UInt<9>` (auto-widen); must `.trunc<8>()` to assign back.

**Wrapping arithmetic** (no auto-widen; result = `max(W(a),W(b))`):

```
a +% b    // wrapping add   → SV: W'(a + b)
a -% b    // wrapping sub   → SV: W'(a - b)
a *% b    // wrapping mul   → SV: W'(a * b)
```

Prefer wrapping ops over `.trunc<N>()` when the intent is deliberate modular arithmetic:
`let x: UInt<8> = a +% b;`  is equivalent to  `let x: UInt<8> = (a + b).trunc<8>();`

`$clog2(expr)` supported in type args: `UInt<$clog2(DEPTH)>`

## 2a. Floating-point (FP32 / BF16)

First-class IEEE-754 types for LLM-inference datapaths. **FP32** = binary32 (`logic[31:0]`), **BF16** = bfloat16 (`logic[15:0]`). Combinational; no hidden pipeline latency. Semantics: round-to-nearest-even, full subnormals, canonical qNaN (RISC-V profile by default — see `--fp-compat` below).

```
let s: FP32 = a + b;        // + - *  → same float type (no auto-widen)
let p: FP32 = a * b;
let f: FP32 = fma(a, b, c); // fused multiply-add (single rounding)
let gt: Bool = a > b;       // == != < > <= >=  → Bool
let nan: Bool = is_nan(a);  // qNaN/sNaN test → Bool
```

**No implicit conversion** — mixing float formats (`FP32`/`BF16`/`FP8E4M3`/`FP8E5M2`), or float↔int, is a compile error. Convert explicitly:

```
x.to_fp32()      // BF16/FP8E4M3/FP8E5M2/FP4E2M1→FP32 (exact widen) or SInt/UInt→FP32 (RNE)
x.to_fp4e2m1()   // →FP4E2M1 (RNE, saturating; no inf/NaN exists in the format)
x.to_fp6e2m3()  x.to_fp6e3m2()   // →FP6 (same storage-only rules)
s.to_fp32()      // E8M0→FP32 scale value 2^(e-127);  x.to_e8m0() → floor to power of two
x.to_bf16()      // FP32→BF16 (RNE); fp8→BF16 (exact); int→BF16 (f32-routed)
x.to_fp8e4m3()   // FP32/BF16/FP8E5M2/int→FP8E4M3 (CR; overflow per --fp-compat)
x.to_fp8e5m2()   // FP32/BF16/FP8E4M3/int→FP8E5M2 (CR; overflow per --fp-compat)
x.to_sint<N>()   // float→SInt<N>: toward-zero, per-N saturating, NaN→type-max (riscv)
x.to_uint<N>()   // float→UInt<N>: toward-zero, per-N saturating, negatives/NaN handling per profile
```

**FP8 (v1):** `FP8E4M3` = OCP OFP8 (bias 7, **no infinities**, sole NaN `0x7F`, exponent 15 + mantissa < 7 are finite 256…448, max finite 448); `FP8E5M2` = IEEE-style (bias 15, ±inf `0x7C`, max finite 57344). Same op surface (`+ - *`, `fma`, compares, `is_nan`); all ops widen→f32→narrow; `+ - *` machine-proved correctly rounded (exhaustive SMT, both profiles); `fma` = fused f32-accumulate — proved CR for E4M3 (SMT unsat + 0/2²⁴ sweep), 1-ULP deviations on ~0.1% of E5M2 inputs. fp8↔BF16, fp8↔int, and cross-fp8 conversions are direct (f32-routed compositions, each exact or singly-rounded = CR; fp8→BF16 fully exact). **Accumulation loops: hold the accumulator in FP32, narrow once at the end** (`acc <= fma(a.to_fp32(), b.to_fp32(), acc);` then `result = acc.to_fp8e5m2();`) — hardware-realistic (tensor cores accumulate wide, convert per tile) and numerically superior to per-step fp8 narrowing. Overflowing fp8 *literal* = compile error. Runtime narrow overflow per profile: riscv → E5M2 ±inf / E4M3 NaN `0x7F` (sign dropped); cuda → saturate to ±max-finite (`satfinite`), incl. ±inf inputs. Canonical NaNs: E4M3 `0x7F` (both), E5M2 `0x7E` riscv / `0x7F` cuda.

**Float literals are context-typed** (like integer literals): a literal in a slot with a known float type takes that type, correctly rounded (RNE) at compile time — no `.to_bf16()`/`.to_fp32()` cast needed. `let h: BF16 = 1.5;`, `reg acc: BF16 init 1.5;`, `reg acc: BF16 reset rst => 1.5;`, comparisons/arithmetic against a known-format operand (`a_bf16 > 0.5`), and direct assignments to a known-format target (`h <= 0.5;`, `v[i] = 1.5;`, `s.f = 0.75;`, ternary arms included) all just work. A standalone/ambiguous literal (no float context) still defaults to **FP32**. An integer literal in a float slot (`reg acc: BF16 init 1;`) is always a type error — write `1.0`. `.to_bf16()`/`.to_fp32()` are still needed only for a *non-literal* value (converting a variable/signal between formats).

**Rounding: CR vs. VR(f32).** Compile-time float constants are correctly rounded from source; two runtime `BF16` ops route through an `FP32` intermediate instead (hardware-realistic, not a bug — see #627 / #629): `fma(a,b,c)` on `BF16` operands ≡ `narrow_bf16(fma(f32(a),f32(b),f32(c)))` (fused f32-accumulate, differs from correctly-rounded `BF16` fma on ~0.37% of inputs, always by 1 ULP); `<int>.to_bf16()` ≡ `narrow_bf16(f32(i))` (double rounding, not correctly-rounded for `|i| ≥ 2²⁴` — witness `i=16842753` → `0x4b80` here vs. `0x4b81` correctly-rounded; 8064/2³⁰ mismatches, all `|i| ≥ 2²⁴`, each 1 ULP). Everything else (`+ - *`, `f32` fma, `f32`↔`BF16` narrow/widen, compares, float↔int) is correctly-rounded.

**Composite positions (v2):** floats work inside `Vec<T,N>` (elements, loops, reg-of-Vec resets — reset takes a float literal, int literal rejected), as `struct` fields (reads + comb writes), and in `function` params/locals/returns — with full operator dispatch and context-typed literals (`v[i] + 0.5` coerces). Float `param`s work for every format (bare literal defaults context-type to the declared format). Float dispatch also covers `fsm`/`pipeline`/`thread`/`bus`/`tlm_method` contexts (float TLM args/returns work; `wait until` on float compares works). `arch formal` supports float properties (BV carriers + the proven helper define-funs; any BV solver; fp8/bf16 cones cheap, FP32 mul/fma cones SAT-hard). `assume Name: expr;` constrains inputs (BV path + SV `assume property`). `assert<bound_err> N: abs(y - exact(y)) <= C | C*abs(exact(y)) | N*ulp(exact(y));` proves numeric error bounds vs the real-valued spec via `--error-engine gappa` (range-shaped assumes required on every cone input; spec builtins exact/abs/ulp legal only there; proved bounds report the derived enclosure). Still **not** supported: `/` `%` and bitwise/shift on floats; float→int conversions inside formal properties.

**Special-value profile:** `arch build|sim --fp-compat=riscv|cuda` (default `riscv`). Identical RNE arithmetic core; differs only in canonical NaN patterns, NaN→int result, and fp8 narrowing overflow (non-saturating vs `satfinite` — see FP8 above).

| profile | canonical NaN (f32 / bf16) | NaN → int |
|---|---|---|
| `riscv` (default) | `0x7FC00000` / `0x7FC0` | type max |
| `cuda` | `0x7FFFFFFF` / `0x7FFF` | `0` |

**MX block-scale (`ScaledVec`) — v2.** Block-scaled aggregate for the OCP MX / NVFP4 formats: `N` narrow elements sharing one scale, packed as a single word `{scale, P[N-1..0]}` (width `scale_w + N×elem_w`). The sub-8-bit elements stay STORAGE-ONLY *as scalars* (the caveat in §2 still holds); the *block* is where real numeric ops live — an LLM should quantize into a `ScaledVec` rather than hand-roll scale handling.

```
ScaledVec<Elem, N, Scale>            // Elem ∈ FP4E2M1|FP6E2M3|FP6E3M2|FP8E4M3|FP8E5M2; N ≥ 1
                                     //   Scale = E8M0 (OCP MX) or UE4M3 (NVFP4)
type MXFP4 = ScaledVec<FP4E2M1, 32, E8M0>;    // 8 + 32×4 = 136 bits
type NVFP4 = ScaledVec<FP4E2M1, 16, UE4M3>;   // UE4M3 ≠ FP8E4M3 (unsigned, 7 sig bits, NaN 0x7F, has a zero)
```

Only these operations — **no `+ - * /`, no ordered `< >`, no indexing `a[0]`** (all compile errors):

```
scaled_quantize<Fmt>(v)              // Vec<FP32,N> → block; Fmt REQUIRED (never inferred), len must == N
scaled_quantize<Fmt, policy, rounding>(v)   // policy ∈ floor_pow2|ceil_pow2|exact; rounding = rne
                                     //   default policy is scale-dependent: floor_pow2 (E8M0), exact (UE4M3)
scaled_dequantize(b)                 // block → Vec<FP32,N> (scale applied; the ONLY way to read a lane)
scaled_dot(a, b)                     // two blocks of the SAME type → FP32 (block dot product, FP32 accumulate)
scaled_quantize<Fmt, pipelined, N>(v)       // pipelined block quantize (E8M0 only); N is FIXED per shape (a quantize is 5)
scaled_dot<pipelined, N>(a, b)              // pipelined block dot (E8M0 only); N FIXED = 3 + tree-depth (6 for N=8, 7 for N=12); any N — emitter delay-balances carried paths. Both need --staged-ops
a == b   a != b                      // ENCODING compare on the packed word: equal bits ⇒ equal value, but
                                     //   unequal bits ≠ unequal value — dequantize both for a true value test
```

`exact` policy is refused for `E8M0` (no mantissa). `port c: in split MXFP4;` splits the SV boundary into `c_scale` + `c_elems` (SV-shape only; body unchanged). Read one element as `scaled_dequantize(b)[i]`. See spec §3.10 / §3.10a / §3.11.

**Pipelined operators (`<pipelined, N>`)** — `fma(a,b,c)` is combinational (latency 0). For a registry-backed staged implementation, declare the depth in the call: `fma<pipelined, N>(...)`. `N` is a compile-time integer literal, looked up against `(operator, profile, N)` in the compiler's builtin registry (`arch ops` lists what's registered). The call's depth is authoritative — bind the result into a matching `pipe_reg<T, N>` tap; a mismatch, an untapped target, or comb/`let` use is a compile error. No auto-alignment: combining a tapped and an untapped operand in one expression errors, naming both cycles.

```
port acc_out: out pipe_reg<FP32, 6>;
seq on clk rising
  acc_out@6 <= fma<pipelined, 6>(a, b, acc_in);  // 6 = declared depth, checked against @6
end seq
let s: FP32 = acc_out@6;                          // consumer reads at latency 6
```

`acc@6 <= fma(a,b,c)` (comb `fma` delayed via a pipe_reg tap, not `<pipelined, 6>`) still compiles — same values, just not retimed — but warns: *"did you mean `fma<pipelined, 6>(...)`?"*. Codegen binds `<pipelined, N>` to the comb operator feeding the `pipe_reg` register cascade (`arch build`/`arch sim` both; sequential equivalence to the comb operator holds by construction — no separately-verified staged datapath). The clock-frequency win comes from downstream synthesis retiming that emitted shape, not from anything the compiler does to the RTL directly.

**Vec methods** (parallel-reduction; fully unrolled; no runtime iteration):

```
vec.any(pred)        → Bool              // OR-reduce of per-element compares
vec.all(pred)        → Bool              // AND-reduce
vec.count(pred)      → UInt<clog2(N+1)>  // popcount of hits
vec.contains(x)      → Bool              // shorthand for vec.any(item == x)
vec.find_first(pred) → struct {found: Bool, index: UInt<clog2(N)>}
vec.reduce_or()      → T                 // no predicate; elementwise OR
vec.reduce_and()     → T                 // no predicate; elementwise AND
vec.reduce_xor()     → T                 // no predicate; elementwise XOR
```

Predicates reference `item` (element, type T) and `index` (position, UInt<clog2(N)>) — context-sensitive binders, only in scope inside the argument expression. No lambda syntax; follows SystemVerilog's `with (item)` convention.

```arch
// Canonical search — destructure the result:
let {found, index} = haystack.find_first(item == needle);
if found
  result = haystack[index];
end if

// Index-aware predicate:
let {found, index} = vec.find_first(item == needle and index >= start);

// Simple reductions:
let any_set:  Bool = flags.any(item);
let count:    UInt<3> = bits.count(item == 1'b1);
let has_it:   Bool = haystack.contains(needle);
let parity:   Bool = data.reduce_xor();
```

v1 scope; `map`, `fold`, `zip`, `find_last`, `take_while` are deferred.

**Struct destructuring in `let`:**

```arch
let {field1, field2} = struct_expr;   // binds two locals to the struct's named fields
```

- Any struct-typed RHS (user struct, find_first result, module output struct, etc.)
- Partial destructure is fine — listed fields must exist, rest are ignored
- No type annotation; types are inferred from the struct definition
- No rename form in v1 — use `let alias = s.field;` if you need a different local name

**Bit ops:**

```
{a, b}          // concat (MSB first) → SV {a, b}
{N{expr}}       // replication → SV {N{expr}}
{{8{sign}}, b}  // nestable: 16-bit sign-extended value
```

---

## 3. Expressions & Operators

```
Arithmetic:  + - * / %   (auto-widen)
Wrapping:    +% -% *%    (no-widen; result width = max(W(a),W(b)))
Comparison:  == != < > <= >=
Logical:     and or not    // `&&`==`and`, `||`==`or`, `!`==`not` (symbolic aliases; `~` is bitwise-not)
Bitwise:     & | ^ ~ << >>
SVA-only:    |->  (overlap implication, same-cycle)
             |=>  (next-cycle implication)
             // both legal only inside `assert`/`cover` bodies; outside SVA,
             // use `(!a) || b` for plain Boolean implication.
             // The legacy `implies` keyword is a deprecated alias for `|->`.
Ternary:     cond ? a : b      // right-associative; chains for priority muxes
Match expr:  match x { E::A => val1, E::B => val2, _ => default }
Match stmt:  match x ... end match; add `unique` when arms are mutually exclusive
Set member:  expr inside {val1, val2, lo..hi}   // returns Bool, emits SV inside
Field:       s.field
Index:       a[i]
Call:        FnName(arg1, arg2)    // overload-resolved by argument types
Enum:        E::Variant
Struct lit:  S { f: val }
Sized lit:   8'hFF  16'd1024  4'b1010   // Verilog-style
todo!        // compilable placeholder; warns at compile, aborts at sim runtime
```

For truth-table, K-map, minterm/don't-care, mux-input, decoder, or opcode
logic, prefer `unique match` or named minterm `let`s before hand-simplifying.
This keeps the case structure visible and avoids Boolean-minimization slips.
Use plain `match` when priority order matters.

For vector-neighbor, sliding-window, edge-detect, or other boundary-sensitive
vector logic, use compact whole-vector shifts only after every boundary bit is
accounted for. If the prompt names edge exceptions such as no neighbor,
wraparound, or unused boundary bits, prefer explicit MSB-to-LSB concat or named
per-bit `let`s with the boundary constants/wrap bits written out.

Statement-form example:

```
comb
  unique match sel
    0 => y = a;
    1 => y = b;
    _ => y = 0;
  end match
end comb
```

---

## 4. Construct Cards

### module

Combinational or registered logic.

```
module Name
  param W: const = 8;
  local param ADDR: const = $clog2(W);  // localparam: not overridable
  param CFG: Mode = Mode::Fast;          // enum-typed param (type-safe)

  port clk: in Clock<D>;
  port rst: in Reset<Sync>;
  port a:   in UInt<W>;
  port y_comb: out UInt<W>;
  port v:   in unpacked Vec<UInt<8>, 4>;  // SV unpacked-array port (interop hatch);
                                          // default Vec<T,N> ports emit packed multi-dim.

  reg default: reset rst => 0;           // wildcard default for all regs
  reg r: UInt<W>;                        // inherits reset from default
  port y_reg: out pipe_reg<UInt<W>, 1>;  // 1-cycle registered output port; use only when intended
  pipe_reg d: r stages 2;               // 2-stage delay of r (read-only)

  let y_comb = a;

  default seq on clk rising;

  seq
    r <= a;
    y_reg@1 <= r;
  end seq
end module Name
```

Notes:
- No implicit latches: `comb` signals must be assigned on all paths (missing `else` = error)
- Single driver per signal (error)
- All ports must be connected at instantiation
- Do not default outputs to `pipe_reg`: use plain `out` with `let`/`comb` for combinational, same-cycle FSM, waveform-derived level-sensitive, or edge-observed outputs; use `pipe_reg` only for intended registered output latency.

**Instantiation:**

```
inst u: Name
  param W = 16;
  clk       <- clk;
  a         <- sig;
  y         -> out;
  write.en  <- wr_en;        // port group member: write.en → write_en in SV
  read[0].addr <- sel;       // indexed: read[0].addr → read0_addr
  read[1].data -> out_b;     // index must be integer literal
  axi_rd   -> m_axi_mm2s;   // whole-bus connection (expands per-signal)
  auto;                     // fill every REMAINING port from the same-named signal
end inst u
```

**Connection types** are checked like assignments. Width, signedness, `Vec` length and reset kind/polarity must match the port, evaluated with the inst's `param` overrides. Convert explicitly (`d <- x.zext<8>();`) and re-type a reset explicitly (`rst <- rst_n as Reset<Sync, High>;`). Two exceptions: a clock of another domain rebinds the instance (legal), and an unsized literal takes the port's width.

**`auto;`** connects each still-unconnected child port to the identically-named in-scope signal (ports, `reg`/`wire`/`let`/`pipe_reg`, flattened bus fields, `ports[N]` groups, whole buses). Explicit connections always win, wherever they sit relative to the directive. It is a pure desugar — the emitted SV is identical to writing the lines by hand; `--explain-auto` prints the expansion. **No name match is an error** (never a dangling port, never a silently-created net), and a definite type mismatch — width, signedness, `Vec` length, reset kind/polarity, clock domain — is an error too; param-dependent widths defer to the normal checks. `auto` stays a legal identifier: only a bare `auto;` inside an inst body is the directive.

Hierarchical refs **FORBIDDEN**: `inst_name.port` is a compile error. Connect outputs with `-> wire` and use `wire` in enclosing scope.

**`ghost` — modeling state for rules (module or bus).** History a rule needs but the design does not keep goes in a ghost block; synthesis skips it (`translate_off`), `arch sim`, `arch formal` and `arch prove --power-up` keep it.

```
ghost Beats                               // reg, wire, let, comb, seq only
  reg left: UInt<8> reset rst => 0;       // a ghost reg MUST have a reset
  seq on clk rising
    if start        left <= len;
    elsif beat and (left != 0)  left <= left -% 1;
    end if
  end seq
end ghost Beats
assert last_on_time: (not beat) or (last == (left == 0));
```

Errors: design code (any `let`/`comb`/`seq`/inst connection/`guard`) reading or assigning a ghost signal; ghost code assigning a design signal; a ghost `reg` with `reset none` or never assigned in a ghost `seq`; `log` in ghost code; a ghost signal named like a global. `ghost` is contextual — still a legal identifier elsewhere.

**Protocol rules in a `bus`.** A bus may hold `assert` / `assume` / `cover` (each named) and `ghost` blocks. Written from the INITIATOR's side: `assert` = initiator's duty, `assume` = target's duty; a `target` port swaps them. Each module port gets its own copy (`<port>_<rule>`, ghost signals `<port>_<name>`). A bus rule may use `past` / `rose` / `fell` (not bus ghost code; `--power-up` refuses them in an assumption — use a ghost `reg` there).
```
bus Stream
  valid: out Bool;  ready: in Bool;  last: out Bool;
  ghost Open
    reg open: Bool reset => false;     // NO reset signal name in a bus
    seq                                // NO `on clk` in a bus
      if valid and ready
        open <= not last;
      end if
    end seq
  end ghost Open
  assert last_with_valid: (not last) or valid;
  assume ready_in_packet: (not ready) or valid or open;
end bus Stream
```
Rules read only the bus's own signals, params and ghost signals. The module with the port must have exactly one `Clock` and one `Reset` port. Not on `Vec<Bus, N>` ports, ports inside `generate`, or non-`module` constructs.

---

### function

Pure combinational, overloadable.

```
function AddSat(a: UInt<8>, b: UInt<8>) -> UInt<8>
  let sum: UInt<9> = a.zext<9>() + b.zext<9>();
  return sum[8] ? 8'hFF : sum[7:0];
end function AddSat
```

- No state, no clock
- Overloading: same name, different arg types (mangled in SV)
- Emits SV `function automatic`

---

### seq

Clocked statement block inside a module or FSM state; assigns existing registers with `<=`.

```arch
module SeqExample
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Async, High>;
  port enable: in Bool;
  port data_in: in UInt<8>;
  port data_out: out UInt<8>;
  reg saved: UInt<8> reset rst => 0;
  let data_out = saved;

  seq on clk rising
    if enable
      saved <= data_in;
    end if
  end seq
end module SeqExample
```

- Grammar: `seq on <clock> rising <statements> end seq` (or `falling`). A scope-level `default seq on clk rising;` permits the short form `seq ... end seq`.
- Declare `reg`, `wire`, and signal `let` bindings at enclosing module/FSM scope, outside the sequential body. Use `<=` for register updates; use `comb` and `=` to drive combinational wires/outputs.
- Conditionals use `if <condition> ... elsif <condition> ... else ... end if`: no `then`, `begin`, or braces. Conditional expressions use `condition ? true_value : false_value`.
- Reset behavior comes from the reset port type and each register's `reset rst => value` clause; choose mode and polarity from the design specification. The example uses asynchronous active-high reset. The compiler generates its reset guard.
- Right-hand sides sample pre-update values at the selected clock edge. A combinational expression driven by a register reevaluates when that register changes.

---

### pipeline

Staged datapath — compiler generates hazard logic.

```
pipeline Name
  port clk: in Clock<D>;
  port rst: in Reset<Sync>;

  stage Fetch
    stall when !in_valid;
    reg r1: T reset rst => 0;
    seq on clk rising
      r1 <= in;
    end seq
  end stage Fetch

  stage Exec
    reg r2: T reset rst => 0;
    seq on clk rising
      r2 <= Fetch.r1;             // cross-stage reference
    end seq
    inst alu0: Alu
      a <- Fetch.r1;
    end inst alu0
  end stage Exec

  flush Fetch when mispredict;        // bubble-only (default)
  flush Fetch when secret_path clear; // also reset stage data regs
end pipeline Name
```

Compiler generates:
- Per-stage `valid_r` registers
- Stall chain (backpressure)
- Flush masks, comb wire declarations

Cross-stage refs rewritten: `Fetch.pc` → `fetch_pc` in SV.

**Cross-stage rule:** in a stage's data-flow code (comb/seq), `<Stage>.<field>`
references are allowed only for self and the immediately preceding stage.
Backward references that skip ≥1 stage emit a direct combinational path
through intermediate registers — rejected at typecheck. Forward reads
(Decode → Execute for hazard checks) and references inside `stall when` /
`flush when` / `forward` clauses are allowed.

**Output rule:** a pipeline output port must come from a stage **register**; it
may not combinationally depend on an input port — directly (`comb out = in;`)
or transitively via a `let`/`wire`/comb intermediate or `if`/`match` guard.
Reading a register (local `out = result;` or cross-stage `out = Fetch.pc;`)
is the intended pattern and breaks the comb path. A combinational passthrough
is rejected at typecheck — put that logic in a wrapping `module` and let the
pipeline register the result. (Rationale: a pipeline *stages* a datapath, and
the comb-loop checker treats pipeline outputs as registered, so an internal
comb input→output path would hide a real feedback loop.)

`flush <Stage> when <cond>` clears `valid_r` only (bubble). Add the
`clear` modifier to also reset every data register in `<Stage>` to its
declared reset value — useful for security / speculation scenarios where
stale data in flushed regs is a hazard.

`valid_r` per-stage for output gating:
- `valid_r <= start;` in first-stage `seq` overrides default (=1)
- `done = valid_r;` in last-stage `comb` signals pipeline output valid
- `waiting = fsm_busy;` in a wait-stage `comb` exports whether its FSM is outside idle

---

### fsm

Finite state machine — compiler checks exhaustive transitions.

```
fsm Name
  port clk:      in Clock<D>;
  port rst:      in Reset<Sync>;
  port active:   out Bool;
  port fire_irq: out Bool;

  state [Idle, Running, Done]
  default state Idle;

  default
    comb
      active   = false;
      fire_irq = false;
    end comb
  end default

  state Idle
    -> Running when start;
  end state Idle

  state Running
    comb
      active = true;
    end comb
    -> Done    when all_done;
    -> Running when not all_done;
  end state Running

  state Done
    comb
      fire_irq = true;
    end comb
    -> Idle;                          // unconditional: always advance
  end state Done
end fsm Name
```

Declare every FSM state in `state [Idle, Running, Done]` (no trailing semicolon). Then select a declared reset state with `default state Idle;` and define behavior with `state Idle ... end state Idle`. The state list, reset-state selection, and state bodies are separate constructs: neither `default state` nor a state body declares a missing state name.

- `default state` required (reset value)
- `default ... end default` provides defaults emitted before state `case`; states only override what differs
- Implicit hold: if no transition fires, FSM stays in current state — no `-> Self when true` needed
- Multiple transitions: mutual exclusivity checked; `unique if` emitted when exclusive, `priority if` otherwise
- For prose-derived FSMs, derive and preserve a standard transition table before coding: `input condition`, `current state`, `next state`, `output`. Also call out each input/output port's timing/type (input sampling edge, combinational/state-derived output, registered output, or `pipe_reg` latency). Save it as `transition_table.md` when writing files, or embed it as `///` doc comments above the FSM/module for code-only outputs. For serial protocols, include a distinct row/state for each sampled symbol boundary: start, every data bit, stop/parity, done, and error/recovery.
- Interpret the table's `output` column together with each port's timing/type note. For combinational or state-derived outputs, the entry is the value visible in the current state. For registered or `pipe_reg` outputs, the entry is the value assigned by that state's sequential action and when it becomes externally visible. Do not invent extra `done`/`valid` ports or extra states because of this rule; choose output timing from the prompt/waveform.

**FSM datapath extension** — scope-level `reg` and `let` declarations, with `seq` blocks inside state bodies:

Signal `let` bindings belong at module or FSM scope, outside `comb`, `seq`, and state bodies. They define continuous combinational expressions, not procedural temporary variables. For a conditional intermediate value, declare a `wire` at scope level and assign it with `=` inside `comb`; for stored state, declare a `reg` at scope level and assign it with `<=` inside `seq`. Function-local `let` declarations are a separate supported case.


```
fsm Accumulator
  port clk: in Clock<D>;
  port rst: in Reset<Sync>;
  port enable: in Bool;
  reg acc_r: UInt<8> reset rst => 0;
  let next_acc: UInt<8> = acc_r +% 1;

  state [Idle, Running]
  default state Idle;

  state Idle
    -> Running when enable;
  end state Idle
  state Running
    seq on clk rising
      acc_r <= next_acc;
    end seq
    -> Idle when not enable;
  end state Running
end fsm Accumulator
```

Co-locates control and datapath — emits separate `always_ff` and `always_comb` in SV.

---

### thread

Sequential multi-cycle block — compiler lowers to a synthesizable FSM. Use instead of
`fsm` for straight-line protocol logic with explicit `wait` points.

```
module M
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;

  // Ports driven by threads must declare sharing policy when multiple
  // threads drive the same port.
  port r_ready:   out Bool shared(or);  // OR-merged across threads
  port push_valid: out Bool shared(or);

  resource ar_ch;                       // mutex resource for lock blocks

  thread MyThread on clk rising, rst high
    // Optional comb defaults — applied in every lowered state before
    // state-specific comb assigns; useful for protocol outputs.
    default comb
      ar_valid = false;
      ar_addr  = 0;
    end default

    // Optional soft-reset clause — fires from ANY state, resets to S0.
    // Only seq assigns allowed inside default when.
    default when start and not active_r
      active_r  <= true;
      xfer_ctr  <= 0;
    end default

    // ── Sequential body ─────────────────────────────────────────────
    wait until active_r;                // S0: block until condition true

    do                                  // S1: drive comb outputs while waiting
      ar_valid = 1;
      ar_addr  = addr_r;
    until ar_ready;                     // advance when ar_ready

    xfer_ctr <= xfer_ctr + 1;          // seq assign fires on exit edge of S1

    wait 4 cycle;                       // S2: stall for exactly 4 cycles

    for b in 0..burst_len_r - 1        // S3–S4: loop with runtime bound
      do
        r_ready    = 1;
        push_valid = r_valid;
      until r_valid and push_ready;
    end for

    lock ar_ch                          // S5: acquire mutex; zero-cycle if free
      ar_valid = 1;
      ar_id    = id_r;
    until ar_ready;                     // release on exit
    end lock ar_ch

    fork                                // S6–S7: AW and W channel in parallel
      do aw_valid = 1; until aw_ready;
    and
      do  w_valid = 1; until  w_ready;
    join

  end thread MyThread
end module M
```

**Statement summary:**

| Statement | Meaning | State boundary? |
|-----------|---------|-----------------|
| `x = expr` | Comb assign (drives output while in this state) | No |
| `x <= expr` | Seq assign (fires when state exits) | No |
| `wait until cond` | Block until condition true | Yes — new state |
| `wait N cycle` | Stall exactly N clock cycles | Yes — new state |
| `do … until cond` | Drive comb + seq while condition false | Yes — hold state |
| `for i in s..e { … }` | Loop body; per-instance `_t{ti}_loop_cnt_{id}` reg (nested `for` supported) | Yes — per-body |
| `lock res { … } end lock res` | Acquire mutex, execute body, release | Yes — per-body |
| `fork … and … join` | Execute branches in parallel (product-state FSM) | Yes — product |
| `if/else` (no waits) | Same-state conditional comb/seq | No |

**Rules:**
- `thread Name on clk rising, rst high` — clock edge and reset polarity required. The level must match the reset port's declared polarity (`Reset<K, Low>` ⇒ `rst low`); a mismatch is a compile error (fix the clause or the port; re-type a reset only at an `inst` connection with `as Reset<K, P>`)
- `default comb … end default` must appear **before** the thread body; it may drive only comb outputs, not signals also assigned with `<=`
- `default when cond … end default` must appear **before** the thread body; only seq assigns inside
- `lock` blocks must **not** be nested — compile error (mutual exclusion guarantee)
- `do … until cond` bodies must **not** contain nested control flow (`lock`, `wait until`, `wait N cycle`, `for`, `fork`/`join`, or `return`) — compile error. The body is a single-state hold, not a loop; nested control would be silently dropped. Nested `if/else` (no waits inside) is permitted. Use a top-level `for c in 0..N-1` or split into multiple top-level `wait until`/`do … until` statements when iteration is needed.
- Nested `for` loops in a thread each get their own per-instance counter register (`_t{ti}_loop_cnt_{id}`) — the outer loop's index is no longer clobbered by the inner loop.
- `thread once` — FSM holds in terminal state instead of looping back to S0
- `generate_for i in 0..N-1 / thread T_i … end thread T_i / end generate_for` — N identical threads
- Multiple threads in one module share one `always_ff` — no multi-driver conflicts
- A `reg` written by a thread must NOT also be written by a `seq`/`latch` block — multi-driver compile error (give it one owner)
- Thread-driven `reg` declarations are **automatically** lifted to the `_ModuleName_threads` submodule

**Lock arbiter policy** selected via `mutex<...>` / `semaphore<N, ...>` on the `resource` decl:

- `mutex<policy>` — exclusive, one holder at a time.
- `semaphore<N, policy>` (v0.71.0+) — up to `N` concurrent holders; same policy vocabulary. `N` is a const expr (module-param references allowed) and must be `>= 1`. `semaphore<1, policy>` lowers bit-identically to `mutex<policy>`. See `doc/thread_spec_section.md` §20.8.4 for the holder-counting hardware shape.
- `priority` (default) — `grant[i] = req[i] && !grant[j<i]`; thread 0 always wins, thread N waits only for lower-index threads. Acyclic waits-for graph.
- `round_robin` / `lru` / `weighted<W>` — bounded-wait fairness (any requester granted within ≤ N cycles for round_robin/lru; long-run proportional for weighted).
- `MyFn` (custom, `mutex<MyFn>` / `semaphore<N, MyFn>`) — user-supplied `hook grant_select(...) -> UInt<N>` returns a one-hot grant. Compiler enforces mutual exclusion (or the N-slot bound for `semaphore`); the user owns deadlock freedom.

`arch sim --thread-sim parallel` honours the policy directly, so `--thread-sim both` cross-checks it against the FSM-lowered path for most `lock` shapes. **Known gap**: a `lock` body that releases via `wait until <release-signal>` (rather than terminating the thread) has a 1-cycle release-to-re-grant skew in the FSM/SV path that the coroutine `--thread-sim parallel` path doesn't have (the freed slot becomes visible to a waiting thread's arbiter one cycle later in the FSM path, once the releasing thread's registered state has actually advanced) — both backends are independently correct but not cycle-identical for that shape, so `--thread-sim both`'s strict trace-identity check is not usable there; verify each backend separately instead (see `tests/thread/tb_semaphore_basic.cpp`). This predates and is independent of `semaphore` — it reproduces with plain `mutex` too. See `doc/thread_lowering_algorithm.md` for the per-policy liveness story.

---

### fifo

Sync or dual-clock async FIFO (gray-code auto-generated). `kind: fifo` (default) | `lifo`.

```
fifo Name
  kind lifo;                          // optional, default fifo
  param DEPTH: const = 64;
  param T: type = UInt<32>;       // REQUIRED — sets memory element type
  latency 1;                          // optional: 0=comb/LUTRAM, 1=registered FWFT/BRAM

  port clk: in Clock<D>;             // or wr_clk + rd_clk for async
  port rst: in Reset<Sync>;
  port push_valid: in Bool;
  port push_ready: out Bool;
  port push_data:  in T;          // must use the type param, NOT UInt<N>
  port pop_valid:  out Bool;
  port pop_ready:  in Bool;
  port pop_data:   out T;         // must use the type param, NOT UInt<N>
end fifo Name
```

- A `type` parameter (e.g. `param T: type = UInt<32>`) is **required** — it sets the internal memory element width. Using `in UInt<32>` directly on push_data/pop_data without a type parameter is a compile error.
- `param OVERFLOW: const = 1;` — optional. When set, `push_ready` is always high and writing to a full FIFO overwrites the oldest entry (circular buffer / drop-oldest mode). Default 0 = block when full.
- `latency 0` (default) reads the memory combinationally and is intended for shallow, LUTRAM-friendly FIFOs. `latency 1` keeps the same ready/valid FWFT interface but registers `pop_data` around a synchronous memory read, allowing deep sync and async FIFOs to infer FPGA block RAM from generic SV.
- Dual-clock: replace `clk` with `wr_clk: in Clock<WrD>` + `rd_clk: in Clock<RdD>`; compiler adds gray-code CDC
- `kind lifo` is restricted to single-clock and `latency 0`

---

### synchronizer

CDC synchronizer. `kind: ff | gray | handshake | reset | pulse`.

```
synchronizer Name
  kind ff;                            // ff (default) | gray | handshake | reset | pulse
  param STAGES: const = 2;           // 2 or 3 (default 2)
  port src_clk:  in Clock<SrcDomain>;
  port dst_clk:  in Clock<DstDomain>;
  port rst:      in Reset<Async>;
  port data_in:  in Bool;            // or UInt<N> for multi-bit
  port data_out: out Bool;
end synchronizer Name
```

Strategies:
- `kind ff` — N-stage FF shift chain on dst clock. Best for 1-bit signals.
- `kind gray` — Binary→gray encode, FF chain, gray→binary decode. Safe for multi-bit counters/pointers.
- `kind handshake` — Req/ack toggle protocol. Safe for arbitrary multi-bit data.
- `kind reset` — Async assert (immediate), sync deassert through FF chain. Bool only.
- `kind pulse` — Toggle in src domain, sync FF chain, edge-detect in dst. Bool only.

Notes:
- Two `Clock` ports must reference different domains (compile error otherwise)
- `kind ff` with multi-bit data (`UInt<N>` where N>1) warns — use `kind gray` or `kind handshake`
- `kind reset` and `kind pulse` error if data is not `Bool`
- CDC checking extends across `inst` boundaries; comb→seq crossings across domains are compile errors
- Connecting a parent clock to a child `clk` port of a *different* declared domain (e.g. a reusable `Clock<SysDomain>` child under a named domain) is a **legitimate rebind**, not a violation — the connected clock fixes the instance's domain; only cross-domain *data* into a child port is flagged

---

### ram

FPGA BRAM / ASIC SRAM.

```
ram Name
  kind simple_dual;                   // single | simple_dual | true_dual
  latency 1;                          // 0=async read, 1=sync, 2=sync_out
  param DEPTH: const = 1024;
  port clk: in Clock<D>;

  store
    weights: Vec<SInt<8>,  DEPTH>;   // multiple named logical address ranges
    biases:  Vec<SInt<16>, DEPTH>;
  end store

  port rd
    en:   in Bool;
    addr: in UInt<10>;
    data: out SInt<8>;
  end port rd

  port wr
    en:   in Bool;
    addr: in UInt<10>;
    data: in SInt<8>;
  end port wr

  init: zero;                         // zero | none | file 'x.hex'
end ram Name
```

`en` (chip/read enable) is **optional** on any RAM port. When omitted the
port is always enabled: it reads every cycle and writes whenever `wen` (or,
for `simple_dual`, on every write-port access). Applies uniformly to
`single`, `simple_dual`, and `true_dual` kinds at every `latency`.

For `true_dual`, one clock is shared by both port groups. With two clocks,
port group `g` requires clock `clk_g` (for example, `a` -> `clk_a` and `b` ->
`clk_b`); declaration order is never used as a fallback.

---

### cam

Content-addressable lookup. Combinational match of a search key against a vector of (valid, key) entries; single write port for set/clear by index. Use for cache MSHR address lookup, per-flow tables, scoreboard tag CAM, or any design that today hand-rolls `Vec<reg>` + a comb match loop. Compose with `linklist` (CAM finds head index → linklist owns the chain) for content-keyed multi-list designs.

```
cam Mshr_Addr_Cam
  param DEPTH: const = 32;            // required
  param KEY_W: const = 10;            // required

  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync, High>;

  // Write port: set (write_set=true → insert valid+key) or clear (false → invalidate)
  port write_valid: in Bool;
  port write_idx:   in UInt<5>;       // $clog2(DEPTH)
  port write_key:   in UInt<10>;      // KEY_W
  port write_set:   in Bool;

  // Search port: combinational
  port search_key:   in  UInt<10>;
  port search_mask:  out UInt<32>;    // bitmask of matches; zero if no match
  port search_any:   out Bool;
  port search_first: out UInt<5>;     // LSB-priority first match (gate with search_any)
end cam Mshr_Addr_Cam
```

**Semantics:**
- One write per cycle. Search reads pre-write state on the same cycle as a write; the write commits on the next clock edge.
- `search_first` is the LSB-priority first set bit of `search_mask`; consumers should qualify with `search_any` (it reads as 0 when there is no match).
- v1 is exact-match only (no TCAM/wildcards), no value payload (pair with a `ram` indexed by `search_first` to recover an associated value), no built-in replacement policy (the user picks the index to write — typically a free-slot priority encoder over `~entry_valid_r`).

**Dual-write port (v2):** for designs with two concurrent state-update streams (e.g., MSHR with simultaneous allocate + finalize), add the optional `write2_*` port set:

```
  port write2_valid: in Bool;
  port write2_idx:   in UInt<5>;
  port write2_key:   in UInt<10>;
  port write2_set:   in Bool;
```

All four are required together (all-or-nothing). On the same edge: different indices both commit; same index → port 2 wins (last-write). Map your "winner" stream to port 2.

**Value payload (v3):** absorb the per-entry value (otherwise kept in a parallel `Vec<UInt<W>, DEPTH>`) into the cam itself by adding `param VAL_W` + the matching write/read ports:

```
  param VAL_W: const = 32;
  port write_value: in UInt<32>;
  port read_value:  out UInt<32>;
  // and write2_value if dual-write is enabled
```

All-or-nothing within the value bundle. `read_value = entry_value_r[search_first]`; gate with `search_any` (reads as 0 when no entry matches). Use this for TLB virtual→physical, MAC table MAC→port, scoreboard tag→state. Don't use it when the design re-priority-encodes against an external mask (different index than `search_first`) — keep a separate `Vec` for that case.

---

### counter

Configurable counter. `kind: wrap | saturate | gray | one_hot | johnson`.

```
counter Name
  param T: const = 8;
  port clk:   in Clock<D>;
  port rst:   in Reset<Sync>;
  port en:    in Bool;
  port count: out UInt<T>;
  port at_max: out Bool;
  port at_min: out Bool;
  kind wrap;
  direction: up;                      // up | down | up_down
end counter Name
```

---

### arbiter

N-requester, policy-driven grant with optional hook and latency.

```
arbiter Name
  param N: const = 4;
  port clk: in Clock<D>;
  port rst: in Reset<Sync>;
  ports[N] req
    valid: in Bool;
    ready: out Bool;
  end ports req
  port grant_valid:      out Bool;
  port grant_requester:  out UInt<$clog2(N)>;
  policy: round_robin;               // round_robin | priority | lru | weighted<W> | <FnName>
  latency 1;                         // 1=comb grant (default), 2=+1 stage, 3=+2 stages
end arbiter Name
```

**Custom policy:** define a `function` in the same file and reference by name. The function receives `req_mask` (one-hot pending) and `last_grant` (one-hot previous winner) and returns a one-hot grant mask.

```
function MyGrantFn(req_mask: UInt<4>, last_grant: UInt<4>, extra_port: UInt<8>) -> UInt<4>
  let masked: UInt<4> = req_mask & (last_grant ^ 0xF);
  let pick: UInt<4>   = masked != 0 ? masked : req_mask;
  let pick_neg: UInt<5> = (pick ^ 0xF).zext<5>() + 1;
  return pick & pick_neg.trunc<4>();
end function MyGrantFn

arbiter CustomArb
  policy MyGrantFn;
  param N: const = 4;
  port clk:        in Clock<D>;
  port rst:        in Reset<Sync>;
  port extra_port: in UInt<8>;      // extra port passed through to hook
  ports[N] req
    valid: in Bool;
    ready: out Bool;
  end ports req
  port grant_valid:     out Bool;
  port grant_requester: out UInt<2>;
  hook grant_select(req_mask: UInt<4>, last_grant: UInt<4>, extra_port: UInt<8>) -> UInt<4>
    = MyGrantFn(req_mask, last_grant, extra_port);
end arbiter CustomArb
```

Hook args bind to: hook params (internal signals) or user-declared ports/params on the arbiter.

---

### regfile

Multi-port register file.

```
regfile Name
  param DEPTH: const = 32;
  param T: const = 32;
  port clk: in Clock<D>;
  port rst: in Reset<Sync>;

  port rd0
    addr: in UInt<5>;
    data: out UInt<T>;
  end port rd0

  port wr0
    en:   in Bool;
    addr: in UInt<5>;
    data: in UInt<T>;
  end port wr0

  kind flop;                         // flop (default) | latch (ASIC area/power)
  flops: external;                   // latch only: external (default, caller flops) | internal (Ibex-style, +1 cycle latency)
  forward write_before_read: false;  // true = enable bypass forwarding
  init [0] = 0;                      // per-index reset values
end regfile Name
```

`kind latch` emits one `always_latch` per row with one-hot enable decoding. Default `flops: external` requires the caller to drive `addr`/`data` from a flop (typecheck enforces). `flops: internal` makes the regfile emit its own `we_q`/`waddr_q`/`wdata_q` sample flops + ICG-equivalent gating; caller may drive write pins combinationally, write lands one cycle later. Latch RFs require `@(negedge clk)`-driven testbenches (Ibex convention).

---

### linklist

Singly/doubly/circular linked list with built-in free-list and FSM controllers.

```
linklist Name
  param DEPTH: const = 256;
  param DATA: type = UInt<32>;
  port clk: in Clock<D>;
  port rst: in Reset<Sync>;
  kind singly;                        // singly | doubly | circular_singly | circular_doubly
  track tail:   true;
  track length: true;

  op insert_tail
    latency: 2;
    port req_valid:   in Bool;
    port req_ready:   out Bool;
    port req_data:    in DATA;
    port resp_valid:  out Bool;
    port resp_handle: out UInt<3>;
  end op insert_tail

  op delete_head
    latency: 2;
    port req_valid:  in Bool;
    port req_ready:  out Bool;
    port resp_valid: out Bool;
    port resp_data:  out DATA;
  end op delete_head

  port empty:  out Bool;
  port full:   out Bool;
  port length: out UInt<4>;
end linklist Name
```

Operations (via `op` port): `insert_head`, `insert_tail`, `insert_after`, `delete_head`, `delete`, `next`, `prev` (doubly), `alloc`, `free`, `read_data`, `write_data`.  A handle taken with `alloc` is not a list node: when `alloc` is declared next to an insert or delete op, `length`/`empty` count list nodes only, `full` and the `alloc`/insert `req_ready` follow the shared pool, and `delete_head_req_ready` needs a linked node. Exactly `insert_head` + `delete_head` (single head, `kind singly`, both `latency: 2`) is a stack whose ops may overlap: each counts in the cycle its request is accepted, and a delete accepted in the same cycle as an insert returns the old top.

**Latency and `req_ready`**: `latency:` must be one the compiler builds, else `arch check` errors: `insert_head` / `insert_tail` / `delete_head` 1 or 2; `insert_after` / `delete` 2; `alloc` / `free` / `next` / `prev` / `read_data` / `write_data` 1. `alloc`, `free`, `insert_*`, `delete_head` and `delete` must declare `port req_ready: out Bool;`. `delete(h)` unlinks node `h`: on `kind doubly` in 2 cycles; on `kind singly` it walks from the head, 2 cycles for the head or second node and one more per node after that, and a handle that is not on the chain is an error (`arch sim` aborts, SV assertion `_auto_bound_delete`). `insert_after` on the last node moves the tail; its `req_ready` is low while the chain is empty. The handle of an `insert_after` or a doubly linked `delete` must be a node of the chain: otherwise `arch sim` aborts and the SV assertions `_auto_bound_insert_after` / `_auto_bound_delete` fail (checking only, the hardware does not refuse it). A tail register is kept whenever an op needs it, with or without `track tail: true`.

**Overlapping ops**: state-changing ops (`alloc`, `free`, `insert_*`, `delete*`) run one at a time. An op is accepted only while none is in flight, and in a tie the op declared first wins, so its `req_valid` holds the later ops' `req_ready` low. Wait for `req_ready`. The exceptions are `kind singly` lists with exactly two ops at latency 2 whose ops overlap freely: a queue (`insert_tail` and `delete_head`, `track tail: true`, with or without `NUM_HEADS`) and a single-head stack (`insert_head` and `delete_head`). `next`, `prev`, `read_data`, `write_data` are never held back.

**Multi-head (NUM_HEADS > 1)**: add `param NUM_HEADS: const = N;` to turn the linklist into K homogeneous chains sharing one node pool + free list. Each head-addressed op (`insert_*`, `delete_*`) must then declare `port req_head_idx: in UInt<$clog2(NUM_HEADS)>`. Typical use: MSHR, per-flow queues, per-address pending tables. When `NUM_HEADS` is not a power of two, keep `req_head_idx < NUM_HEADS` whenever `req_valid` is high: a larger index is a bounds error (`arch sim` aborts; the SV carries `_auto_bound_head.<op>` assertions; synthesized logic does not check). `NUM_HEADS == 1` (default) emits byte-identical SV to before. Today `insert_tail` + `delete_head` are fully supported in multi-head; other head-addressed ops stage in a follow-up. For *heterogeneous* named lists with different depths/types sharing a pool, use `linklist_pool` (spec §12.6).

---

### generate

Compile-time port and instance generation.

```
generate for i in 0..SIZE-1
  port a[i]: in SInt<8>;
  inst pe[i]: ProcElem
    clk   <- clk;
    a_in  <- a[i];
    sum_in <- i == 0 ? 0 : pe[i-1].sum_out;  // boundary expression
  end inst pe[i]
end generate for i

generate if DEBUG_EN
  port dbg: out UInt<32>;
end generate if
```

- Generates real named ports: caller uses `a[0]`, `a[3]`, etc.
- Type-checked per index
- `generate if`: port does not exist when condition is false — accessing it is a compile error

---

### bus

Reusable port bundle with initiator/target perspectives.

```
bus AxiLite
  param ADDR_W: const = 32;
  aw_valid: out Bool;                 // direction from initiator's perspective
  aw_ready: in  Bool;
  aw_addr:  out UInt<ADDR_W>;
end bus AxiLite
```

Usage:

```
module Master
  port axi: initiator AxiLite;       // directions as declared
  comb
    axi.aw_valid = 1;                // dot notation for signal access
    axi.aw_addr  = addr_r;
  end comb
end module Master

module Slave
  port axi: target AxiLite;         // directions FLIPPED (in↔out)
end module Slave
```

SV output: flattened to individual ports (`axi_aw_valid`, `axi_aw_addr`, etc.).

### handshake_channel (inside bus)

Valid/ready/payload channels as a compile-time sum type. Six variants; compiler derives every individual wire direction from the role keyword.

> **Rename note (v0.44.0):** `handshake_channel` is the current keyword. Legacy `handshake` still parses and emits a deprecation warning; removal scheduled for v0.45.0. Silence with `ARCH_NO_DEPRECATIONS=1`.

```
bus BusAxiLite
  handshake_channel aw: send kind: valid_ready     // this side drives valid + payload, reads ready
    addr: UInt<32>;
    prot: UInt<3>;
  end handshake_channel aw

  handshake_channel b: receive kind: valid_ready   // flipped: reads valid + payload, drives ready
    resp: UInt<2>;
  end handshake_channel b
end bus BusAxiLite
```

**Role keywords**: `send` / `receive` (NOT `in`/`out`). Names payload role; all individual wire directions derived. `target` bus perspective flips everything — a `send` becomes a `receive` on the target.

**Variants**:
- `valid_ready` — full backpressure; AMBA AXI / general streaming
- `valid_only` — fire-and-forget; strobes, interrupts
- `ready_only` — pull model; rare
- `valid_stall` — inverted backpressure; pipeline interlocks
- `req_ack_4phase` — async return-to-zero handshake
- `req_ack_2phase` — async NRZ handshake

**Free correctness layers**:
- **Tier 2 SVA**: `arch build` auto-emits protocol assertions (`_auto_hs_<port>_<ch>_<rule>`) for `valid_ready` / `valid_stall` / `req_ack_4phase` / `req_ack_2phase`. Consumed by Verilator `--assert` and EBMC.
- **Tier 1.5 producer bug**: `arch sim --inputs-start-uninit` warns only when the variant's payload guard is active and payload was never `set_`'d.
- **Tier 1.5 consumer bug**: `arch check` warns when a payload is read outside the variant guard: `if <port>.<valid>`, `if <port>.<req>`, or `if <port>.<req> != <port>.<ack>` for `req_ack_2phase`.

Full spec: `doc/ARCH_HDL_Specification.md` §18a.

### credit_channel (inside bus)

Stateful credit-based flow control. The compiler owns the sender counter, the receiver FIFO, and the Tier-2 protocol SVA. Nests inside a `bus`; no standalone form.

```
bus DmaCh
  credit_channel data: send
    param T:                   type  = UInt<64>;
    param DEPTH:               const = 8;
    param CAN_SEND_REGISTERED: const = 0;   // 1 = flop can_send off counter_next
  end credit_channel data
end bus DmaCh
```

**API** (read-side methods + write-side sugar; **all access is dotted** — `port.<ch>.<wire>`, not underscored):
- Sender: `port.ch.can_send` (read); `port.ch.send(x);` (drives `send_valid=1, send_data=x`); `port.ch.no_send();` (defaults `send_valid=0, send_data=0`).
- Receiver: `port.ch.valid`, `port.ch.data` (read); `port.ch.pop();` (drives `credit_return=1`); `port.ch.no_pop();` (defaults `credit_return=0`).
- The underscored form `port.ch_send_valid` is **rejected** by the compiler — use `port.ch.send_valid` for direct conditional drives, or `no_send()`/`no_pop()` for defaults.

**Canonical pattern**:
```
// Sender
comb
  out.flits.no_send();
  if out.flits.can_send
    out.flits.send(seq_no);
  end if
end comb

// Receiver
comb
  incoming.flits.no_pop();
  if incoming.flits.valid
    incoming.flits.pop();
  end if
end comb
```

**Auto-emitted SVA (Tier 2)**: `_auto_cc_<port>_<ch>_{credit_bounds,send_requires_credit,credit_return_requires_buffered}` under `translate_off/on`.

`arch sim --pybind --test` mirrors both the sender counter and the receiver FIFO in C++ (module construct). Pipeline / thread / arbiter with credit_channel ports are not yet wired.

Full spec: `doc/ARCH_HDL_Specification.md` §18c.

### tlm_method (inside bus)

Synthesizable transaction-level method sub-construct. Initiator modules *call*; target modules *implement* via a dotted-name thread. Current compiler support is `blocking` plus a small tagged out-of-order slice. Calls lower to req/rsp wires and state machines; `arch sim` runs that lowered executable semantics, and `--thread-sim both` / Verilator are the equivalence checks.

```
bus Mem
  tlm_method read(addr: UInt<32>) -> UInt<64>: blocking;
  tlm_method read_ooo(addr: UInt<32>) -> UInt<64>: out_of_order tags 2;
  tlm_method write(addr: UInt<32>, data: UInt<64>) -> Bool: blocking;
  tlm_method poke(addr: UInt<32>): blocking;       // void
end bus Mem
```

**Target side** — thread name is `port.method(args)`:

```
module MemTarget
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port s:   target Mem;
  port ready: in Bool;
  thread s.read(addr) on clk rising, rst high
    wait until ready;
    return 64'h42;
  end thread s.read
end module MemTarget
```

**Initiator side** — call as RHS of `<=` inside a thread:

```
module Initiator
  port m: initiator Mem;
  reg   d: UInt<64> reset rst => 0;
  thread driver on clk rising, rst high
    d <= m.read(32'h1000);
  end thread driver
end module Initiator
```

Both sides lower to a parent-module state machine (state reg + RegBlock + CombBlock). `arch sim`, `arch sim --pybind --test`, and `arch sim --thread-sim parallel` work through generated C++ models; parallel mode uses the regular sim model for modules whose TLM threads were lowered away.

Target bodies reuse ordinary thread lowering before generated response states. They may use assignments, waits, `if`/`elsif`/`else`, counted `for`, `fork`/`join`, `lock`, and branch-local `return expr;`. Statements after `return` in the same block are rejected.

**Connection sugar** — after instances are declared, bind an initiator bus port to target bus ports without spelling intermediate wires:

```
inst cpu: Initiator
  clk <- clk;
  rst <- rst;
end inst cpu

inst ram: MemTarget
  clk <- clk;
  rst <- rst;
end inst ram

connect cpu.m -> ram.s;
```

This elaborates to a private bus wire plus ordinary whole-bus inst connections.

Blocking TLM buses can use one-initiator-to-many-target decoded connect by repeating ordinary connect statements and overriding each target instance's address-map params:

```
inst ram0: MemTarget
  param SLAVE_START_ADDR = 32'h0000_0000;
  param SLAVE_END_ADDR = 32'h7fff_ffff;
end inst ram0

inst ram1: MemTarget
  param SLAVE_START_ADDR = 32'h8000_0000;
  param SLAVE_END_ADDR = 32'hffff_ffff;
end inst ram1

connect cpu.m -> ram0.s;
connect cpu.m -> ram1.s;
```

One-to-many connect synthesizes private bus wires plus comb/seq routing logic. The bus must use a TLM method argument named `addr`; every repeated target instance must override literal `SLAVE_START_ADDR` / `SLAVE_END_ADDR` ranges, and those ranges must cover the full decode width. The enclosing module must have exactly one `Clock` port and one `Reset` port for the generated response-route registers. A target may expose a bus-param method subset, such as `Mem<WRITE=0>` for read-only ranges; requests decoded to a target that lacks the method get a synthesized local response (zero/false, or `resp=1` for struct responses with a `resp` field). Tagged `out_of_order` routing and custom routing/arbitration policy still require an explicit router module.

`connect` is also legal inside `generate_for` / `generate_if`. In `generate_for`, suffix-substituted instance names are expanded before TLM lowering, so `connect src_i.m -> dst_i.s;` creates independent private bus wires such as `src_0.m -> dst_0.s` and `src_1.m -> dst_1.s`. The usual one-endpoint-use rule still applies after expansion.

TLM calls are not general expressions. They are legal only in `thread` bodies as `dst <= port.method(args);` or `dst <= fork port.method(args);`; `comb`, `seq`, module-level `let`, module-local `function`, `pipeline`, and `fsm` contexts reject them.

Counted `for` loops inside initiator threads may contain serialized direct blocking TLM assignments. Literal-bounded loops are unrolled before TLM lowering; non-literal/runtime loops lower to a generated loop counter plus issue/wait states:

```
thread driver on clk rising, rst high
  for i in 0..limit_r-1
    data <= hbm.read(i[3:0]);
    checksum <= checksum +% data;
    score <= qk.compute(i[1:0], data);
  end for
end thread driver
```

Runtime-loop TLM calls are serialized in this slice. Use `generate_for` worker threads or RHS-fork groups when you need independent workers or multiple outstanding requests.

Serialized direct blocking calls may also appear inside ordinary thread
`if`/`elsif`/`else` branches. The branch condition is sampled when the lowered
initiator FSM reaches the branch state; only the selected branch issues its TLM
calls, then both branches rejoin before later thread statements:

```
thread driver on clk rising, rst high
  if use_hi
    data <= mem.read(32'h2000);
  else
    data <= mem.read(32'h1000);
  end if
  checksum <= checksum +% data;
end thread driver
```

Shared method call sites lower to one physical method driver, not multiple SV drivers. Use `lock` plus `resource ... mutex<round_robin>;` when independent workers share a method and require round-robin request arbitration:

```
resource mem_ch: mutex<round_robin>;

generate_for lane in 0..3
  thread Worker_lane on clk rising, rst high
    lock mem_ch
      ack[lane] <= m.read(lane.zext<32>());
    end lock mem_ch
  end thread Worker_lane
end generate_for
```

Unprotected grouped call sites are still electrically single-driver, but use the compiler's default priority selection. In one sequential thread they are normally mutually exclusive FSM states.

**Concurrent initiator cohorts** — multiple direct worker calls on one method lower to an arbiter plus response router:

```
module LoadPair
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port m:   initiator Mem;
  reg d0: UInt<64> reset rst => 0;
  reg d1: UInt<64> reset rst => 0;

  thread workers on clk rising, rst high
    fork
      d0 <= m.read(32'h10);
    and
      d1 <= m.read(32'h20);
    join
  end thread workers
end module LoadPair
```

Supported cohort shapes: multiple direct named worker threads, `generate_for` worker threads, and one direct-call `fork ... and ... join` thread. Blocking cohorts route responses by issue-order FIFO. `out_of_order tags N` cohorts drive `<method>_req_tag` and route by `<method>_rsp_tag`; target threads latch and echo the tag.

A `fork ... and ... join` group must be class-uniform: every branch `blocking`, or every branch `out_of_order`. Mixing classes in one group is a compile error (`fork issue group mixes blocking and out_of_order calls ...`) — split into separate fork groups instead. RHS-fork groups already require every issue to target one method, so they cannot mix classes either.

Timed multiple-outstanding issue in one thread:

```
thread driver on clk rising, rst high
  d0 <= fork m.read(32'h10);
  wait 1 cycle;
  d1 <= fork m.read(32'h20);
  join all;
end thread driver
```

`dst <= fork m.read(...);` is a nonblocking TLM issue; `join all;` waits for every forked issue in the group. RHS-fork groups allow direct forked TLM assignments plus literal `wait N cycle;` offsets before the join, then an optional compute-only tail made of sequential assignments and nested compute-only `if`/`elsif`/`else` branches.

Bounded burst-like payloads: use a static max vector return and a runtime length arg, or preferably a response struct containing `data: Vec<T, MAX>`, returned `len`, and `resp`. Example: `tlm_method read_burst(addr: UInt<32>, len: UInt<3>) -> BoundedVecResp32x4: out_of_order tags 2;`. The vector size is compile-time fixed; `len` says how many lanes are valid. For decoded interconnect, a router can return a struct response itself on unmapped addresses; see `tests/axi_dma_tlm/TlmOneToManyResp.arch`.

Indexed OOO target lanes use a generated response-channel arbiter. Default
response arbitration is priority order. To choose the policy, declare a
resource and wrap the lane return:

```arch
resource read_rsp_ch: mutex<round_robin>;

generate_for t in 0..3
  thread s.read_burst[t](addr, len) on clk rising, rst high
    lock read_rsp_ch
      return rsp_for_tag[t];
    end lock read_rsp_ch
  end thread s.read_burst
end generate_for
```

All lanes for one method must use the same response resource when any lane
names one. The current bounded Vec response is still atomic; this selects which
completed transaction response drives the shared channel.

`arch build` emits TLM protocol SVA in `translate_off/on`: request payload/tag must stay stable while `req_valid && !req_ready`; response payload/tag must stay stable while `rsp_valid && !rsp_ready`. Validate these with Verilator `--assert`.

Generated code shape: grouped/looped initiator call sites emit one generated driver per TLM method signal. Large request-valid reductions, response-ready reductions, payload muxes, default-priority grants, and round-robin grant terms are split into intermediate wires so generated SV lines stay bounded.

Refining TLM into explicit threads:

- Start with `tlm_method` to define the transaction contract: args, return type, ordering, tag width, latency, and payload checksum/golden behavior.
- Preserve that contract when rewriting to explicit `bus` signals and ordinary `thread` code.
- Map request args to payload signals held stable under `req_valid && !req_ready`.
- Map return data to response payload sampled under `rsp_valid && rsp_ready`.
- Map `out_of_order tags N` to explicit request/response IDs of the same width.
- Map blocking calls to a caller thread that issues one request and waits for its matching response.
- Map worker/RHS-fork concurrency to explicit worker threads plus arbitration and response routing.
- Keep the same arch sim, `--thread-sim both`, Verilator, and golden checksum tests while replacing the internal TLM method boundary.

Use explicit threads when the protocol needs separate channels, beat-by-beat burst interleaving, registered ready paths for timing closure, protocol-specific retry/error/cancel rules, or area/power tuning beyond the generic TLM driver.

`out_of_order tags N` sizing: `N` is the literal bit width of the generated `<method>_req_tag` / `<method>_rsp_tag` carrier, not a tag count — a cohort/fork group of `W` outstanding workers needs `2^N >= W`. Recommended cap: `N <= 8` (256 tags); the compiler does not enforce this (`tags 64`, `tags 128` both build cleanly with an `N`-bit carrier), but a needlessly large `N` widens every tag wire, drive mux, and response comparator for no prototyping benefit.

Current restrictions: thread-body call sites only; direct RHS call only (`dst <= m.method(args);` or `dst <= fork m.method(args);`); runtime-loop and conditional-branch TLM calls are serialized direct blocking assignments; one call per worker/forked issue; same clock/reset per cohort; literal tag count only; all branches of one `fork ... and ... join` group must be the same concurrency class (no mixing `blocking` and `out_of_order`); RHS-fork offsets require literal `wait N cycle;`; RHS-fork tails after `join all;` are compute-only; no nested/composed TLM calls; no dynamic-length TLM return types; no `pipelined`; no first-class `burst`; no `Future<T>`/`await`.

Full spec: `doc/ARCH_HDL_Specification.md` §18d and §22. Design history / remaining work: `doc/archive/plan_tlm_method.md`.

### Standard bus library (zero-setup `use`)

The ARCH compiler ships curated bus definitions under `<install>/stdlib/`. Use any of them from any file with no path setup:

```
use BusAxiStream;
port m_axis: initiator BusAxiStream<DATA_W=32, USE_LAST=1, USE_KEEP=1>;

use BusAxiLite;
port s_axi:  target BusAxiLite<ADDR_W=12, DATA_W=32>;

use BusApb;
port s_apb:  target BusApb<ADDR_W=16, DATA_W=32, USE_PPROT=1, USE_PSTRB=1>;
```

**v1 stdlib buses**:
- `BusAxiStream` — AXI4-Stream. Params: `DATA_W`, `USE_LAST`, `USE_KEEP`, `USE_STRB`, `ID_W`, `DEST_W`, `USER_W`.
- `BusAxiLite` — AXI4-Lite memory-mapped. Params: `ADDR_W`, `DATA_W`. Full 5-channel aw/w/b/ar/r bundle.
- `BusApb` — APB3 / APB4. Params: `ADDR_W`, `DATA_W`, `USE_PPROT`, `USE_PSTRB`.

**Discovery order**: same-dir → `$ARCH_LIB_PATH` → `<install>/stdlib/` (disable with `ARCH_NO_STDLIB=1`; override the install path with `$ARCH_STDLIB_PATH`).

Third-party packages ship the same way — drop `BusMyProto.arch` into `$ARCH_LIB_PATH` and `use BusMyProto;` works identically to the stdlib.

Full spec: `doc/ARCH_HDL_Specification.md` §18b.

---

### template

User-defined interface contract. Compile-time only — no SV emitted.

```
template MyInterface
  param NUM_REQ: const;
  port clk:         in Clock<D>;
  port rst:         in Reset<Sync>;
  port grant_valid: out Bool;
  hook grant_select(req_mask: UInt<4>) -> UInt<4>;  // signature only
end template MyInterface
```

Modules opt in with `implements`:

```
module Foo implements MyInterface
  ...
  hook grant_select(req_mask: UInt<4>) -> UInt<4>
    = FixedGrant(req_mask);          // binding required in implementing module
end module Foo
```

Missing any required param, port, or hook is a compile error.

---

### package

Reusable type/function namespace.

```
// BusPkg.arch  (filename must match package name)
package BusPkg
  domain FastClk
    freq_mhz: 500
  end domain FastClk

  enum BusOp
    Read, Write, Idle
  end enum BusOp

  struct BusReq
    op:   BusOp;
    addr: UInt<32>;
    data: UInt<32>;
  end struct BusReq

  function max(a: UInt<32>, b: UInt<32>) -> UInt<32>
    return a > b ? a : b;
  end function max
end package BusPkg
```

Consumer:

```
use BusPkg;

module Consumer
  port req:      in BusReq;
  port addr_out: out UInt<32>;
  comb
    addr_out = req.addr;
  end comb
end module Consumer
```

SV output: `package BusPkg; ... endpackage` + `import BusPkg::*;`

- Contains: `enum`, `struct`, `function`, `param`, `domain` — no modules/pipelines/FSMs
- Domains in a package are shared across files via `use`
- Resolved from same directory or multi-file command line

**Module-local functions** — functions can also be declared inside a module body:

```
module MyModule
  port a: in UInt<8>;
  port b: in UInt<8>;
  port sum: out UInt<8>;

  function add_wrap(x: UInt<8>, y: UInt<8>) -> UInt<8>
    return (x + y).trunc<8>();
  end function add_wrap

  let sum = add_wrap(a, b);
end module MyModule
```

SV output: `function automatic` inside the module block. Use for one-off helpers that don't warrant a package.

**`shared function`** — prefix a module-local function with `shared` to emit **one** instance at module scope, operands muxed by thread state, instead of inlining at every call site. Semantics are identical; only the structure changes, so flipping the keyword and re-synthesising is a complete evaluation. Binds only for call sites inside a `thread` state body; **any site that does not bind is silently inlined with no diagnostic** (arch#1032) — confirm by grepping the emitted SV for wires starting `__shared_<NAME>_` (the emitted name carries the argument types, e.g. `__shared_MacRes_b_16_b_16_34_out`). Worth it when the operator is expensive and called from several states (17×17 MAC on sky130: −56 % module area); may cost LUTs on FPGAs whose hard multiplier blocks absorb the copies anyway. **`shared(when EXPR) function`** makes it per parameter: shared when the 1-bit constant `EXPR` is true, inlined when false. `EXPR` may only reference the enclosing module's params (a comparison/logical expression, a Bool/1-bit literal, or a 1-bit param), and the form is only allowed on module-local functions. One SV text serves both values: call sites emit `((EXPR) ? __shared_<SVNAME>_out : <SVNAME>(args))`, which synthesis folds. Typical use: a param set per target (arch-ibex MAC: sharing saves 28,877 µm² on sky130, inlining saves 489 LUT4 on ECP5).

Function bodies support: `let`, `return`, `if/elsif/else`, `for` loops, assignment (`=`).

**No-latch rule:** every code path must reach a `return`. An `if` without `else` containing `return` is a compile error. Fix with `else` branch or final `return` after the `if`.

---

### Separate compilation (.archi interface files)

`arch build` emits `.archi` interface files alongside `.sv` by default. These contain only the module signature (params + ports, no body).

```bash
arch build SubModule.arch         # → SubModule.sv + SubModule.archi
arch check TopModule.arch         # auto-discovers SubModule.archi for type-checking
arch build *.arch                 # builds all, respects deps via .archi discovery
```

When `inst sub: SubModule` references an undefined module, the compiler searches for `SubModule.archi` or `SubModule.arch` in the input directory and `ARCH_LIB_PATH`.

The same auto-discovery applies to **bus port types**: a `port m: initiator BusName` / `port m: target BusName` declaration whose `BusName` is not defined in the current input set pulls in `BusName.arch` / `BusName.archi` from the input directory, `ARCH_LIB_PATH`, then the stdlib. So `arch check ModuleWithBusPort.arch` resolves its bus standalone, no need to also pass the bus file. An explicit `use BusName;` takes precedence — when present, the fallback bus scan is skipped (the `use` already names the dependency). The emitted `BusName.archi` is round-trippable: bus members are written as bare `name: dir Type;`, matching the `bus` body grammar.

---

## 5. Logging

```
log(Level, "TAG", "format %0d", arg);
```

Levels: `Always`, `Low`, `Medium`, `High`, `Full`, `Debug`

- Works in `seq` and `comb` blocks
- Runtime control: `+arch_verbosity=N` (0=Always only … 5=Debug)
- NBA semantics in `seq`: value printed is last cycle's registered value

---

## 6. TLM Method Modes

| Mode | Return type | Use case |
|------|-------------|----------|
| `blocking` | `ret: T` directly | Caller waits for one response. Multiple workers or literal looped call sites can still be in flight via thread cohorts; responses route by issue-order FIFO. |
| `out_of_order tags N` | `ret: T` directly + hidden tag wires | Multiple direct workers can complete out of order; compiler assigns worker tags and routes responses by `<method>_rsp_tag`. |

```
// Do this:
d <= m.read(addr);             // direct blocking-style call inside a thread
d0 <= fork m.read(addr0);      // nonblocking issue inside a thread
join all;                      // explicit barrier for RHS-fork issues

// Not this:
let f = m.read(addr);           // no Future<T>
await f;                        // no await
```

`pipelined` and `burst` are not current TLM modes. Use worker threads, `generate_for` workers, direct-call `fork ... and ... join`, RHS-fork groups, or looped serialized call sites for repeated requests. Use `lock`/`resource mutex<round_robin>` when independent workers share a method and need fair request arbitration.

---

## 7. Simulation & Build

```
arch check F.arch                              // type-check only
arch build F.arch                              // emit SystemVerilog
arch build F.arch -o out.sv                   // combined output
arch build a.arch b.arch                       // multi-file: one .sv per input
arch sim F.arch --tb F_tb.cpp                 // compile + run C++ testbench
arch sim F.arch --tb F_tb.cpp --outdir build/        // build dir: --outdir > $ARCH_SIM_BUILD_DIR > arch_sim_build/
arch sim F.arch --tb F_tb.cpp --check-uninit  // warn on uninitialized reset-none regs
arch sim F.arch --tb F_tb.cpp --inputs-start-uninit  // warn on reads of TB-undriven inputs (TB calls dut.set_<port>() to mark init)
arch sim F.arch --tb F_tb.cpp --check-uninit-ram  // warn on reads of RAM cells never written (per-cell valid bitmap; init: cells pre-marked; ROMs exempt)
// Rule checks (on by default): `assert` / `assume` in a module are checked at each rising clock edge
//   while reset is inactive; a false rule → `ARCH-ERROR: ASSERTION FAILED: Module.rule` (or ASSUMPTION FAILED) + abort().
//   `cover` hits are counted and summarised at exit (`ARCH-COVER: Module.rule: hit N times` / `never hit`).
//   past/rose/fell and a top-level `a |=> b` are checked too; histories start at 0 (as Verilator's $past).
//   NOT checked (note printed): rules using ##N or a nested |=>; past of a >64-bit value or a Vec/struct/enum/float/call result.
//   NOT checked: rules inside fsm/pipeline/etc.
arch sim F.arch --tb F_tb.cpp --no-asserts    // turn rule checks off
// Runtime bounds checks (always on, no flag): Vec<T,N> indexing, bit-select val[i], part-select val[start+:W]/[-:W]
//   arch sim: out-of-range → ARCH-ERROR to stderr + abort()
//   arch build: also auto-emits concurrent SVA `_auto_bound_<kind>_<n>: assert property` (seq/latch contexts only;
//               comb/let deferred); wrapped in synopsys translate_off/on — free for Verilator/iverilog/formal
// Runtime divide-by-zero (`/` / `%`, non-const divisor only; const divisors elided):
//   arch check: compile error if a param/const let folds to `A / 0` / `A % 0`
//   arch sim: ARCH-ERROR + abort() via _ARCH_DCHK
//   arch build: auto-emits `_auto_div0_<op>_<n>: assert property ((divisor) != 0)` in seq/latch
// Thread spec-contract SVA (off by default; `arch build`/`sim`/`formal` accept `--auto-thread-asserts`):
//   wait until <cond>:  _auto_thread_t{i}_wait_until_s{si}: (rst_inactive && state==si && cond) |=> state==next
//   wait N cycle:       _auto_thread_t{i}_wait_stay_s{si} (cnt!=0 ⇒ stay) + _..._wait_done_s{si} (cnt==0 ⇒ advance)
//   fork/join branches: _auto_thread_t{i}_branch_s{si}_b{bi}: per-(cond,target) implication
//   wrapped in synopsys translate_off/on; reset polarity (Low/High) inverted to the right not-in-reset guard
arch sim F.arch --tb F_tb.cpp --cdc-random    // randomize synchronizer latency
arch sim --pybind --test test_F.py F.arch     // run Python cocotb-style TB through pybind11
                                               //   see doc/arch_sim_cocotb.md for API + portability deltas
arch sim F.arch                                // generate models only (no testbench)
arch formal F.arch                             // direct SMT-LIB2 bounded model checking (z3 by default)
arch formal F.arch --bound 64 --solver bitwuzla
arch formal F.arch --emit-smt model.smt2       // dump the SMT-LIB2 for inspection
arch formal multi.arch --top MyTop             // pick a top module when the file has >1
arch build F.arch --emit-thread-proof          // JSON thread-lowering proof certificate
arch build F.arch --emit-thread-proof-lean     // Lean replay file for thread-to-FSM lowering certificate
arch build F.arch --check-thread-proof-lean \
  --thread-proof-lean-project proofs/lean_thread_lowering
arch build F.arch --check-construct-proof-lean \
  --construct-proof-lean-project proofs/lean_thread_lowering
arch build F.arch --check-construct-proof-smt \
  --construct-proof-smt-solver z3
arch formal F.arch --check-thread-proof-lean \
  --thread-proof-lean-project proofs/lean_thread_lowering \
  --thread-proof-only                          // replay Lean certificate and skip SMT
// v1 scope: flat module, scalar types (UInt/SInt/Bool/Bit), single clock, no sub-`inst`
// Lean thread proof scope: per-design compiler-lowering certificate replay, not bounded design-property proof
// Lean replay resolves lake from PATH, ELAN_HOME/bin/lake, or ~/.elan/bin/lake
// Construct proof scope: sync FIFO parametric depth/width proof for pointer bounds + abstract queue-step refinement, LIFO equations, priority/round_robin arbiter equations, and bus credit_channel accounting
// Construct formal IR feeds Lean construct certificates, FIFO/arbiter/credit_channel SMT-LIB2 checks, and credit_channel BMC equations
// Exit codes: 0 all PROVED/HIT · 1 any REFUTED/NOT-REACHED · 2 any INCONCLUSIVE · 3 compile error
```

**arch sim C++ testbench interface** (Verilator-compatible):

```cpp
// Ports map to public fields: dut->clk, dut->rst, dut->data_in
// Wide ports (UInt<N> where N>64) use VlWide<WORDS>:
//   dut->key.data() returns uint32_t* (word 0 = LSB)

// Standard cycle loop:
auto tick = [&]() { dut->clk=0; dut->eval(); dut->clk=1; dut->eval(); };

// Multi-clock: compiler auto-generates tick() from domain freq_mhz
dut.tick();   // auto-toggles fast_clk (200MHz) and slow_clk (50MHz) at 4:1 ratio

// Compile:
// g++ -std=c++20 build/verilated.cpp build/V*.cpp tb.cpp -Ibuild -o sim
```

---

## 8. AI Prompting Patterns

1. **CONSTRUCT-FIRST** (most reliable):
   > "Generate an Arch fifo named InstrQueue, depth 64, element type InstrPacket, single clock SysDomain. Add cover push_when_full."

2. **todo! SCAFFOLDING**:
   > "Generate the skeleton for a 5-stage RISC-V pipeline. Use todo! for all stage bodies."

3. **PASTE COMPILER ERRORS**:
   > "Fix this Arch error: [paste arch check output]"
   Errors are self-sufficient — no spec lookup needed.

4. **ONE CONSTRUCT PER PROMPT**:
   structs → functions → primitives → pipeline → top module → testbench.
   Compile and verify each before moving to the next.

5. **TLM PROGRESSION**:
   Start with a single `tlm_method ... : blocking;` call and target thread. Add worker-thread, `generate_for`, or `fork/join` cohorts only after the single-call handshake works. Use `out_of_order tags N` only when the target can echo tags.

---

## 9. ARCH MCP Server

Tools available when running under the ARCH MCP server:

- `get_construct_syntax(construct)` — returns syntax template + reserved keywords for any construct
- `write_and_check(path, content)` — write `.arch` file + type-check in one call
- `arch_build_and_lint(files, top_module)` — build SV + Verilator lint in one call

Recommended AI workflow: fetch syntax first → `write_and_check` → `arch_build_and_lint`

---

*Arch AI Reference Card · March 2026 · v0.24.0 · `arch check` is your first line of defence*
