**ARCH**

Hardware Description Language

Language Specification · v0.60.0 · May 2026

> **Canonical source.** This Markdown file is the normative ARCH language
> specification. There is no binary (.docx) twin — historical references to
> one are stale. User-facing language changes must update this file in the
> same PR (see CLAUDE.md, "Fix-PR lifecycle"); the bundled skill snapshot
> under `skills/arch-programming/references/` is kept in sync by CI.

*A purpose-built micro-architecture HDL --- clean RTL semantics, strong types, and first-class pipelines, FSMs, FIFOs, and arbiters. Incorrect design patterns --- multiple drivers, undriven ports, clock-domain crossings, width mismatches --- are compile-time errors, never runtime surprises. Designed to be generated correctly by AI without prior training.*

**1. Design Philosophy**

Arch is a hardware description language built from first principles for micro-architecture work. It carries no host-language baggage --- no JVM, no Python runtime, no Scala implicits. Every construct maps directly to a concrete hardware structure. The compiler emits deterministic, readable SystemVerilog compatible with any standard EDA tool.

  ---------------------- ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
      **No Baggage**     No JVM, no Python runtime, no Scala implicits. Every keyword maps directly to a hardware structure. Nothing is a library pattern hiding behind operator overloading.

     **Strong Types**    Bit widths, clock domains, port directions, and signal ownership are tracked statically. Every mismatch is a compile-time error --- never a simulation-time surprise.

   **Micro-Arch First**  Pipeline, FSM, FIFO, Arbiter, and RegFile are first-class language keywords with compiler-verified semantics --- not user-defined patterns bolted onto raw RTL.

    **AI-Generatable**   Uniform schema, named block endings, English keywords, no braces, and a todo! escape hatch let any LLM produce valid, correct Arch code from a natural-language description --- without fine-tuning.

   **Predictable RTL**   One Arch construct always produces the same SystemVerilog structure. Designers can audit every output line. Synthesis tools see clean, idiomatic RTL.
  ---------------------- ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------

**1.1 The AI-Generatability Contract**

Arch makes a hard design commitment: a large language model that has read this specification and nothing else must be able to generate structurally correct, type-safe Arch from a plain-English hardware description. Every syntactic choice serves this goal:

- **Uniform schema:** every construct uses the identical param / port / body / verification layout. Learn it once; apply it everywhere.

- **LL(1) grammar:** the next token always determines the parse action --- no backtracking, no multi-token lookahead. This means every token sequence either parses to exactly one AST or is caught immediately as an error. SV requires unbounded lookahead and context-dependent parsing. See §2.4.

- **Named block endings:** every block closes with end keyword name. The AI never loses context in deeply nested structures.

- **No braces:** the keyword+name header and end keyword name are the sole delimiters. There is no redundant { to emit or forget.

- **Intention-first syntax:** the construct kind always comes first --- pipeline Decode, fsm TrafficLight. What it is precedes all detail.

- **One assignment, one meaning:** comb blocks use = (combinational); reg blocks use \<= (registered). No context-dependent semantics.

- **todo! escape hatch:** any expression or block body may be replaced with todo! to produce a compilable, type-checked skeleton.

- **Required explicitness:** widths, domains, directions, and policies are always written out. There is no implicit default the AI must remember.

**1.2 Why First-Class Constructs vs Library Modules**

A natural question is: why bake FIFO, FSM, pipeline, arbiter, RAM, counter, regfile, and synchronizer into the language instead of shipping them as a standard library of SystemVerilog modules? There are six reasons Arch's approach wins for micro-architecture work.

**1.2.1 They are families of designs, not single modules**

A library FIFO typically ships as one or two parameterized modules. A real FIFO has a combinatorial explosion of variants:

- Synchronous vs dual-clock asynchronous (needs gray-code CDC — completely different RTL)
- `kind fifo` (block-when-full) vs `OVERFLOW=1` (overwrite oldest)
- `kind lifo` (stack semantics)
- Show-ahead vs registered output
- Bypass (zero-cycle) variant for depth=1

A library approach either ships N differently-named modules (`sync_fifo`, `async_fifo`, `lifo`, `fifo_overflow`, ...) — which users pick wrong — or one mega-module with a dozen parameters that mostly conflict. Arch's first-class `fifo` with a `kind` selector and auto-detected CDC (from distinct `Clock<D>` ports) picks the right RTL at codegen time. Illegal combinations become compile errors.

**1.2.2 Correctness gates a library cannot enforce**

First-class constructs let the type-checker use construct-specific knowledge:

- **FIFO async detection**: two `Clock<D1>` and `Clock<D2>` ports on a `fifo` auto-insert gray-code pointer synchronization. A library `fifo.sv` sees only wires — it cannot know whether the two clocks are in the same domain.
- **Arbiter fairness**: `policy: round_robin | priority | lru | weighted<W>` is a compile-time enumerated choice. The `policy custom <Fn>` path requires a user-defined function that is type-checked to return a one-hot grant mask of the correct width.
- **Clock-domain crossings**: `synchronizer` with `kind ff | gray | handshake | reset | pulse` emits the right RTL for the signal type (1-bit, multi-bit counter, arbitrary data, reset, pulse) and rejects unsafe combinations (e.g. `kind ff` on multi-bit data emits a warning).
- **Counter bounds**: the counter's `MAX` parameter is used both at runtime and in an auto-generated `count_r <= MAX` SVA assertion. Override-safe.

**1.2.3 Interface contracts are part of the construct**

A FIFO is not just storage — it is a push/pop handshake contract:

```
port push_valid: in Bool; port push_ready: out Bool; port push_data: in DATA_T;
port pop_valid:  out Bool; port pop_ready:  in Bool; port pop_data:  out DATA_T;
```

As a first-class construct, the compiler verifies both sides exist, enforces data-type consistency via a type parameter (`param T: type = UInt<32>`), and emits well-known signal names so downstream code doesn't guess. A library module makes the handshake convention implicit; every user either gets it right or introduces a subtle deadlock.

**1.2.4 Auto-generated assertions and coverage**

Because the compiler knows what a FIFO / counter / FSM is, it emits safety properties automatically:

- On every FIFO, checks on the pointers: `_auto_no_overflow` (never more than `DEPTH` entries) and step checks `_auto_push_step` / `_auto_pop_step` / `_auto_hold_step` (the entry count rises by one on a push, falls by one on a pop, and otherwise holds). A dual-clock FIFO has no single count, so each clock domain gets a bound against the other side's synchronized pointer (`_auto_no_overflow` on the write clock, `_auto_no_underflow` on the read clock) and step checks on its own pointer (`_auto_push_step` / `_auto_push_hold`, `_auto_pop_step` / `_auto_pop_hold`). None of these read `push_ready` against `full` or `pop_valid` against `empty`: the FIFO drives those outputs from the flags, so such a check can never fail. Every FIFO also checks its producer: `_auto_push_valid_hold` and `_auto_push_data_hold` require that once `push_valid` is high with `push_ready` low, `push_valid` stays high and `push_data` stays unchanged until the word is taken. A producer that withdraws an offered word trips them; build with `--no-auto-asserts` if that is intended. They are left out of a FIFO in overwrite mode (`OVERFLOW != 0`), where `push_ready` is always high. Two covers, `_auto_cover_full` and `_auto_cover_backpressure`, record whether a run ever filled the FIFO and ever held a producer off
- `_auto_count_range` (`count_r <= MAX`) on every counter
- `_auto_legal_state` (`state_r < N`) plus per-state reachability covers and per-transition covers on every FSM
- Per-module and per-construct user `assert` / `cover` properties

All wrapped in `translate_off`/`on` for synthesis portability, and consumable by Verilator `--assert` and EBMC formal verification. A library `fifo.sv` would require every user to remember to add these — and each would write them slightly differently.

**1.2.5 Multi-backend code generation**

Arch targets multiple backends — SystemVerilog (`arch build`), C++ simulation (`arch sim`), and direct SMT-LIB2 bounded model checking (`arch formal`, running under Z3 / Boolector / Bitwuzla). First-class constructs let the compiler emit the *right* representation per backend:

- A sim FIFO uses a C++ `std::deque` with protocol-level push/pop checking
- A formal FIFO uses symbolic state with cover/assert properties
- An RTL FIFO uses flops with gray-code CDC when asynchronous

A library FIFO is one SystemVerilog blob that doesn't port to non-RTL backends.

**1.2.6 Template fallback for non-pattern reuse**

For genuinely library-style reuse that doesn't fit a built-in pattern — custom protocols, domain-specific engines, third-party IP wrappers — Arch provides `template Name ... end template Name` and `module X implements Name`. The built-in constructs cover the common hardware patterns with strong safety; templates cover everything else.

**In summary**: first-class constructs for the dozen common micro-architecture patterns let the compiler enforce correctness (CDC, handshake, bounds), auto-emit assertions and coverage, generate backend-appropriate code, and give actionable error messages — things a black-box library module cannot provide. Templates exist for everything else.

**2. Lexical Conventions**

Line comments start with `//`. Block comments use `/* ... */` and end at the first `*/`; they do not nest. Runs of stars are valid, including `/**/` and `/***/`. An unterminated block comment is a lexical error.

**2.1 Naming Rules (recommended, not compiler-enforced)**

  -------------------------------------------------------------------------------------------------------
  **Category**                              **Convention**               **Examples**
  ----------------------------------------- ---------------------------- --------------------------------
  **Modules, interfaces, structs, enums**   PascalCase                   FetchUnit, AluOp, DecodedInstr

  **Signals, registers, ports, locals**     snake_case                   pc_next, mem_addr, req_valid

  **Parameters and constants**              UPPER_SNAKE                  XLEN, CACHE_DEPTH, NUM_PORTS

  **Clock ports**                           typed Clock\<Domain\>        clk: in Clock\<SysDomain\>

  **Reset ports**                           typed Reset\<Sync\|Async, High\|Low\>   rst: in Reset\<Sync\> (polarity defaults High; e.g. Reset\<Sync, Low\> for active-low)
  -------------------------------------------------------------------------------------------------------

The casing conventions above are recommended, not compiler-enforced — but one naming rule *is* a hard compile error, not a style suggestion: **an ARCH identifier must not collide with an IEEE 1800-2017 SystemVerilog reserved word** (`always`, `case`, `class`, `logic`, `priority`, `table`, `wire`, and the rest of LRM Annex B's ~240-word keyword list). Arch performs no identifier renaming pass — a declared name (module, port, `reg`/`wire`/`let`, `param`, instance, struct/enum, function, `arbiter`/`regfile`/`ram` port-group array signal, ...) is emitted verbatim as the SV identifier of the same spelling — so a name that collides is not a style nit, it is SV that no frontend (Verilator, Icarus, or otherwise) can parse. `arch check` rejects the collision at the same declaration site and severity as ARCH's own reserved-keyword check (e.g. `'handshake' is a reserved ARCH keyword and cannot be used as an identifier`): `reg table: Vec<UInt<8>, 4> reset none;` fails with `'table' is a reserved SystemVerilog keyword (IEEE 1800-2017) and cannot be used as an identifier here`, since `table`/`endtable` are the SV user-defined-primitive keywords. Rename the identifier (a trailing underscore, an `s_`/`my_` prefix, or a more descriptive name all work).

Verified against Verilator 5.048 and Icarus Verilog 12.0 (parse/elaborate-only): both reject an SV-keyword-named identifier unconditionally, so this rule needs no per-tool carve-out (arch#827 P4.2).

**2.2 Literals**

+-----------------------------------------------------------------------------------+
| *literals.arch*                                                                   |
|                                                                                   |
| // All literals require explicit type ascription --- no implicit widths           |
|                                                                                   |
| **let** a: UInt\<8\> = 255;                                                       |
|                                                                                   |
| **let** b: UInt\<8\> = 0xFF;                                                      |
|                                                                                   |
| **let** c: UInt\<8\> = 0b1111_1111; // underscores allowed anywhere               |
|                                                                                   |
| // Sized literals: width\'format\'value --- compiler checks against ascribed type |
|                                                                                   |
| **let** d: UInt\<4\> = 4\'b1010;                                                  |
|                                                                                   |
| **let** e: UInt\<16\> = 16\'hDEAD;                                                |
|                                                                                   |
| **let** f: SInt\<12\> = 12\'sd-42;                                                |
|                                                                                   |
| **let** g: Bool = true;                                                           |
|                                                                                   |
| **let** h: Bool = false;                                                          |
+-----------------------------------------------------------------------------------+

**2.3 Block Structure --- The Core Grammar Rule**

Every compound construct in Arch opens with a keyword-and-name header on its own line and closes with a matching end keyword name. No braces are used anywhere. This rule applies uniformly to every construct in the language without exception.

+--------------------------------------------------------------------+
| *block_structure.arch*                                             |
|                                                                    |
| // The universal block grammar:                                    |
|                                                                    |
| //                                                                 |
|                                                                    |
| // keyword Name                                                    |
|                                                                    |
| // \... body \...                                                  |
|                                                                    |
| // end keyword Name                                                |
|                                                                    |
| //                                                                 |
|                                                                    |
| // Examples across every construct type:                           |
|                                                                    |
| **module** Alu                                                     |
|                                                                    |
| // body                                                            |
|                                                                    |
| **end** **module** Alu                                             |
|                                                                    |
| **pipeline** Decode                                                |
|                                                                    |
| **stage** Fetch                                                    |
|                                                                    |
| // nested body                                                     |
|                                                                    |
| **end** **stage** Fetch                                            |
|                                                                    |
| **end** **pipeline** Decode                                        |
|                                                                    |
| **fifo** TxBuffer                                                  |
|                                                                    |
| // body                                                            |
|                                                                    |
| **end** **fifo** TxBuffer                                          |
|                                                                    |
| **fsm** TrafficLight                                               |
|                                                                    |
| **state** Red                                                      |
|                                                                    |
| // body                                                            |
|                                                                    |
| **end** **state** Red                                              |
|                                                                    |
| **end** **fsm** TrafficLight                                       |
|                                                                    |
| **synchronizer** EventSync                                         |
|                                                                    |
| **kind** pulse;                                                    |
|                                                                    |
| // body                                                            |
|                                                                    |
| **end** **synchronizer** EventSync                                 |
+--------------------------------------------------------------------+

> *⚑ No braces, no ambiguity. The opening keyword+name and closing end keyword name are always a matched pair. An AI generating code cannot accidentally close the wrong block.*

**2.4 LL(1) Grammar --- Why It Matters for AI**

Arch's grammar is **LL(1)**: at every point during parsing, the next single token unambiguously determines which production rule to apply. There is no backtracking, no multi-token lookahead, and no context-dependent parsing.

**What LL(1) means concretely:**

| Token seen | Parser action |
|------------|---------------|
| `module` | Parse a module declaration |
| `fsm` | Parse an FSM declaration |
| `generate_for` | Parse a generate-for loop |
| `generate_if` | Parse a generate-if conditional |
| `port` | Parse an individual port declaration |
| `ports` | Parse a RAM port group |
| `end` | Return to the enclosing construct (the caller already knows which `end keyword` to expect) |

Every construct is identified by its first keyword. Every closing is `end` followed by a single keyword token. No disambiguation is ever needed.

**Contrast with SystemVerilog:**

SystemVerilog requires unbounded lookahead and context-dependent parsing. Examples of ambiguity:

- `always` could be `always_ff`, `always_comb`, or `always_latch` --- the parser must look at the sensitivity list to decide.
- `module ... endmodule` vs `function ... endfunction` vs `begin ... end` use different closing keywords without a uniform rule.
- Type declarations, expressions, and module instantiations share overlapping syntax --- SV parsers require GLR or backtracking to resolve.
- Macro preprocessing (`define`, `ifdef`) creates a separate language layer that interacts with parsing.

**Benefits for AI code generation:**

1. **Token efficiency.** ARCH expresses the same hardware in fewer tokens than SV. Measurements across 156 VerilogEval problems show ARCH uses ~25% fewer lines than generated SV. Fewer tokens means more design fits in a fixed context window, allowing larger modules to be generated or reviewed in a single pass.

2. **No syntactic traps.** An LL(1) grammar has exactly one way to write each construct. The AI cannot produce syntactically ambiguous code, because the grammar has no ambiguities. Every token sequence either parses to exactly one AST, or is a syntax error caught immediately.

3. **Instant error localization.** Because the parser never backtracks, syntax errors are detected at the exact token where the grammar is violated. The AI (or human) gets a precise diagnostic: "expected `end module`, found `end fsm`" --- not a cascade of confusing secondary errors from a failed backtrack.

4. **Context-free understanding.** Any snippet of ARCH code can be parsed in isolation --- `module Foo ... end module Foo` is self-contained. An LLM does not need to hold the entire file in context to understand a block's boundaries. This is possible because the grammar is context-free and LL(1): the parser state at any point depends only on the current token and the call stack, not on arbitrarily distant tokens.

5. **Predictable token budget.** Because every construct follows the `keyword Name ... end keyword Name` pattern with no optional delimiters, the token count for a given design is predictable. There are no hidden costs from syntactic sugar, macro expansion, or optional semicolons that inflate token usage unpredictably.

> *⚑ Arch's LL(1) grammar is a deliberate design choice, not an accident. Every syntax decision --- fused keywords (`generate_for` not `generate for`), `ports` vs `port` for RAM groups, `end` + single keyword closings --- was made to keep the grammar strictly LL(1) while remaining readable.*

**2.5 The todo! Escape Hatch**

Any expression or block body may be replaced with todo! to produce a compilable skeleton. The compiler emits a warning for every todo! site. Simulation aborts with a clear diagnostic if a todo! site is reached at runtime.

+--------------------------------------------------------------------+
| *todo_escape.arch*                                                 |
|                                                                    |
| **module** Multiplier                                              |
|                                                                    |
| **param** T: **const** = 32;                                   |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** a: **in** UInt\<T\>;                                  |
|                                                                    |
| **port** b: **in** UInt\<T\>;                                  |
|                                                                    |
| **port** result: **out** UInt\<T\>;                            |
|                                                                    |
| **comb**                                                           |
|                                                                    |
| result = **todo**!; // WARN: todo! at Multiplier::result           |
|                                                                    |
| **end** **comb**                                                   |
|                                                                    |
| **end** **module** Multiplier                                      |
+--------------------------------------------------------------------+

**3. Type System**

The Arch type system enforces four independent safety dimensions simultaneously. A signal that satisfies all four is guaranteed correct-by-construction --- no simulation required to catch structural errors.

**3.1 Primitive Types**

  ---------------------------------------------------------------------------------------------------------------
  **Type**             **Hardware Width**   **Notes**
  -------------------- -------------------- ---------------------------------------------------------------------
  **Bit**              1 bit                Raw logic bit. Not Bool --- use only for bit-level manipulation.

  **UInt\<N\>**        N bits               Unsigned integer. N must be a const expression (literal or param).

  **SInt\<N\>**        N bits               Two\'s-complement signed integer.

  **Bool**             1 bit                Logical boolean. Not implicitly castable to/from UInt or Bit.

  **FP32**             32 bits              IEEE-754 binary32. Combinational `+ - *` / `fma` / ordered compares; no implicit conversion. See §3.8.

  **BF16**             16 bits              bfloat16 (8-bit exponent, 7-bit mantissa). Same op surface as FP32. See §3.8.

  **FP8E4M3**          8 bits               OCP OFP8 E4M3 (4-bit exponent, 3-bit mantissa; no infinities, sole NaN `0x7F`, max finite 448). Same op surface as FP32. See §3.8.

  **FP8E5M2**          8 bits               OCP OFP8 E5M2 (5-bit exponent, 2-bit mantissa; IEEE-style ±inf and NaN class, max finite 57344). Same op surface as FP32. See §3.8.

  **FP4E2M1**          4 bits               OCP MX FP4 E2M1 (2-bit exponent, 1-bit mantissa; **no inf, no NaN**, max finite 6.0). **Storage-only**: conversions and literals only — no arithmetic, compares or `is_nan`. See §3.9.

  **FP6E2M3**          6 bits               OCP MX FP6 E2M3 (2-bit exponent, 3-bit mantissa; **no inf, no NaN**, max finite 7.5). **Storage-only**. See §3.9.

  **FP6E3M2**          6 bits               OCP MX FP6 E3M2 (3-bit exponent, 2-bit mantissa; **no inf, no NaN**, max finite 28.0). **Storage-only**. See §3.9.

  **E8M0**             8 bits               OCP MX block **scale** type — an unsigned biased exponent (bias 127) denoting 2^(e-127). **Not a float**: no sign, no mantissa, no infinity, and **no zero** (`0x00` is the minimum scale 2^-127). `0xFF` is NaN. See §3.10.

  **ScaledVec\<E,N,S\>**  \|S\| + N × \|E\|    Block-scaled vector — N narrow elements sharing one scale, packed as `{scale, P[N-1..0]}` (MXFP4 = 136 bits). **No arithmetic, no ordered compares, no indexing** — OCP MX defines only the block dot product; `==`/`!=` are an *encoding* compare. Convert with `scaled_quantize<Fmt>` / `scaled_dequantize`; `scaled_dot(a,b)` is the block dot product. See §3.11.

  **UE4M3**            8 bits               NVFP4 block **scale** type — 7-bit unsigned float, MSB padded zero, sole NaN `0x7F`. **Not a float**, and **not `FP8E4M3`** (that one is signed with a sign-agnostic NaN). Unlike `E8M0` it HAS a zero and is NOT a power of two. See §3.10a.

  **Clock\<D\>**       1 bit                Carries clock-domain tag D. Cannot appear in arithmetic.

  **Reset\<Sync, High\|Low\>**    1 bit                Synchronous reset --- deasserted on the clock edge. Polarity defaults High.

  **Reset\<Async, High\|Low\>**   1 bit                Asynchronous reset --- deasserted immediately. Polarity defaults High.

  *(`Reset` does not carry a domain tag. A reset's domain is inferred from the registers that consume it — see §5.4 for the RDC check derived from this rule.)*

  **Tristate\<T\>**    \|T\| bits            Bidirectional pad type. Decomposes to \_out, \_oe, \_in internally. See §5.5.

  **Vec\<T,N\>**       N × \|T\|            Fixed-size array of any hardware type T. SV emission is **packed** multi-dim by default (`logic [N-1:0][W-1:0] x`); a port can opt into SV **unpacked** array shape with the `unpacked` modifier — see §3.6 below. **Element bit layout: within the field's own `[N-1:0]` range, element `N-1` occupies the local MSB and element `0` occupies the local LSB** — standard SV packed-array semantics (IEEE 1800), not custom bit math.

  **struct S**         Σ fields             Named aggregate. Width = sum of field widths (packed). **Bit layout: declaration-first = MSB, last-declared = LSB — matching SV `struct packed` convention.** A testbench that reads a struct-typed signal as an integer finds the first-declared field in the top bits. For a `Vec<T,N>` field, the two rules compose recursively rather than conflicting: the struct rule orders *fields* (first-declared field's whole bit range sits at the top), and the Vec rule (above) orders *elements within that one field's own sub-range* — so for `struct S { data: Vec<UInt<32>,4>; len: UInt<3>; }`, `data` occupies the top bits as a block, and inside that block `data[3]` is at the block's own MSB down to `data[0]` at its own LSB. Verified bit-exact against two independent SV toolchains (iverilog, Verilator) — see `doc/proposal_vec_payload_interop.md` §2.1 for the worked example this is drawn from, and `tests/integration_test.rs::test_struct_vec_field_sv_bit_layout_plain_and_tlm_pin` for the regression test that pins the exact bit ranges on ARCH's actual emitted SV. **This is also the HARC/ARCH interop ABI**: harc-com `spec.md`'s "HARC/ARCH Interop ABI" subsection (inside "## 2. Relationship to ARCH" — there is no numbered §1.2 in that document; see `doc/proposal_vec_payload_interop.md` §1.1) states this identical convention and derives it explicitly from ARCH's SV emission, so no cross-repo translation step is needed at a Vec-field struct TLM boundary. The C++ simulation model lays out fields in declaration order in memory (natural C++, not bit-packed — the C++ layout and the SV bit layout are two independent representations of the same logical value and do not need to agree structurally); per-field access through pybind is by name — each field is bound individually, and a `Vec<T,N>` field binds as a fixed-size `std::array<T,N>` (exposed to Python as a list via pybind11's `<pybind11/stl.h>` support) rather than a raw C array — so the memory layout is not observable to testbenches.

  **enum E**           ⌈log₂n⌉ bits         Discriminated union. Compiler picks minimum encoding width.

  **Token**            0 bits               Pure handshake carrier. Holds valid/ready signals; zero data width.
  ---------------------------------------------------------------------------------------------------------------

**3.2 Bit-Width Safety**

Every assignment, port connection, and arithmetic result is width-checked at compile time. There is no implicit truncation, zero-extension, or sign-extension anywhere in the language.

+-----------------------------------------------------------------------------+
| *width_safety.arch*                                                         |
|                                                                             |
| **let** a: UInt\<8\> = 0xFF;                                                |
|                                                                             |
| **let** b: UInt\<16\> = 0x1234;                                             |
|                                                                             |
| // ✗ COMPILE ERROR --- cannot assign UInt\<16\> to UInt\<8\>                |
|                                                                             |
| **let** bad: UInt\<8\> = b;                                                 |
|                                                                             |
| // ✓ Explicit operations --- intent is always visible                       |
|                                                                             |
| **let** lo: UInt\<8\> = b.trunc\<8\>();           // narrow: error if N ≥ src width  |
|                                                                             |
| **let** rd: UInt\<5\> = instr[11:7];            // bit-slice [11:7]         |
|                                                                             |
| **let** ext: UInt\<16\> = a.zext\<16\>();         // widen unsigned: error if N ≤ src width |
|                                                                             |
| **let** sx: SInt\<16\> = (a **as** SInt\<8\>).sext\<16\>();  // widen signed: error if N ≤ src width |
|                                                                             |
| **let** any: UInt\<16\> = a.resize\<16\>();       // direction-agnostic: widen or narrow |
|                                                                             |
| **let** sm: UInt\<4\> = b.resize\<4\>();          // same: narrows when N < src width  |
|                                                                             |
| // Same-width signed/unsigned reinterpret (no width argument needed)       |
|                                                                             |
| **let** sa: SInt\<8\> = signed(a);   // UInt\<8\> → SInt\<8\>              |
|                                                                             |
| **let** ua: UInt\<8\> = unsigned(sa); // SInt\<8\> → UInt\<8\>             |
|                                                                             |
| // signed() is ideal for entering signed arithmetic chains:                |
|                                                                             |
| **let** diff: SInt\<9\> = signed(a) - signed(b);  // SInt\<8\> - SInt\<8\> → SInt\<9\> |
|                                                                             |
| // Arithmetic: result widths conservatively inferred; must match ascription |
|                                                                             |
| **let** sum: UInt\<9\> = a + a; // UInt\<8\> + UInt\<8\> → UInt\<9\>        |
|                                                                             |
| **let** wide: UInt\<24\> = a.zext\<24\>() \* b.zext\<24\>();                |
|                                                                             |
| // Common trap: counter increment widens by one bit                        |
|                                                                             |
| **reg** cnt: UInt\<8\> **init** 0;                                          |
|                                                                             |
| cnt \<= cnt + 1; // ✗ COMPILE ERROR: UInt\<8\> ← UInt\<9\>                 |
|                                                                             |
| cnt \<= (cnt + 1).trunc\<8\>(); // ✓ explicit wrap-around truncation        |
+-----------------------------------------------------------------------------+

**Shift operators: non-widening**

Unlike addition and multiplication, shift operators (`<<`, `>>`) do **not** widen the result. The result width equals the left operand width, regardless of the shift amount. (This differs from SystemVerilog, where the left operand of a shift is context-determined, IEEE 1800-2017 §11.6.1: SV evaluates `(a << 1) | wide` at the width of `wide` and keeps the shifted-out bit. ARCH does not, and the compiler emits `W'(a << n)` so the generated SV agrees.)

```
let a: UInt<8> = 0xAB;
let shifted: UInt<8> = a << 1;           // UInt<8>, MSB lost — no widening
let wide: UInt<9> = a.zext<9>() << 1;    // UInt<9>, MSB preserved — explicit widen first
```

| Operation | Result width | IEEE §11.6 rule |
|-----------|-------------|-----------------|
| `a + b` | `max(W(a), W(b)) + 1` | Arithmetic widening |
| `a * b` | `W(a) + W(b)` | Multiplication widening |
| `a +% b` | `max(W(a), W(b))` | **Wrapping add** — no widening; SV: `max(W(a),W(b))'(a + b)` |
| `a -% b` | `max(W(a), W(b))` | **Wrapping sub** — no widening; SV: `max(W(a),W(b))'(a - b)` |
| `a *% b` | `max(W(a), W(b))` | **Wrapping mul** — no widening; SV: `max(W(a),W(b))'(a * b)` |
| `a << n` | `W(a)` | **Non-widening** — shift amount does not affect result width |
| `a >> n` | `W(a)` | **Non-widening** |

> *⚑ The compiler emits a **compile error** whenever more bits of a `<<` result are used than the shift produces, because the bits shifted out of the top are always dropped. That covers a wider assignment target (`let wide: UInt<9> = a << 1;`) and a shift inside a wider expression: `(a << 1) | b` with `b` wider than `a`, `(a << 1) + a` assigned at the sum's width, a comparison with a wider operand or an unsized literal (`(a << 1) == 0`), or a `>>` that brings the dropped bits back down. The fix is to widen the operand first: `a.zext<9>() << 1`. To drop the bits deliberately, bind the shift to a `let` of the operand's width, or truncate the result. Same-width uses (e.g. `let x: UInt<8> = a << 1;`, `(a << 1).zext<9>()`, `((a << 1) + a).trunc<8>()`) are silent --- MSB loss is the normal, intended behavior of a fixed-width shift. An unsized literal on the left counts as its own width: `x | (1 << i)` with an 8-bit `x` is an error; write `1.zext<8>() << i`.*

> *A shift built only from compile-time values --- literals, `param`s, `generate` indices and `for` iterators, e.g. `(1 << WIDTH) - 1` or `1 << j` inside `for j in ...` --- is integer arithmetic and is exempt: it is not sized and not checked (arch#937).*

**Built-in functions:**

| Function | Result | SV codegen |
|----------|--------|------------|
| `onehot(index)` | One-hot decode: `1 << index`. Width inferred from assignment target. | `(1 << index)` |
| `$clog2(expr)` | Ceiling log2 (compile-time constant). | `$clog2(expr)` |
| `signed(expr)` | Same-width reinterpret to `SInt`. | `$signed(expr)` |
| `unsigned(expr)` | Same-width reinterpret to `UInt`. | `$unsigned(expr)` |

Example: one-hot decode for bean selection (parameterized width):

```
port i_bean_sel: in UInt<NBW_BEANS>;
reg bean_r: UInt<NS_BEANS> reset rst => 0;

seq on clk rising
  bean_r <= onehot(i_bean_sel);    // SV: (1 << i_bean_sel)
end seq
```

> *⚑ Width inference follows IEEE 1800-2012 §11.6. Arch promotes all mismatches to hard errors --- never warnings. The arithmetic widening trap (`r <= r + 1`) is caught at the register-assignment level: the compiler diagnoses it and suggests `.trunc<N>()`. The `.trunc<N>()` method emits a SystemVerilog size cast `N'(expr)`, which is valid on any expression including compound ones. Bit-slice syntax `expr[hi:lo]` extracts a bit range: `instr[11:7]` emits `instr[11:7]` with result width hi−lo+1. This is essential for instruction field decoding. The compiler enforces cast direction: `.trunc<N>()` requires N < source width, `.zext<N>()`/`.sext<N>()` require N > source width — use `.resize<N>()` when the direction is parameter-dependent or intentionally flexible.*

> *⚑ **Wrapping operators** (`+%`, `-%`, `*%`) are the ergonomic alternative to the `.trunc<N>()` boilerplate: `let x: UInt<8> = a +% b;` is equivalent to `let x: UInt<8> = (a + b).trunc<8>();`. The result width is `max(W(a), W(b))` for all three. The SV backend emits a size cast `W'(a op b)`. Use wrapping ops when the intent is deliberate modular arithmetic, not overflow capture.*

**3.2.1 Bit-Slice and Part-Select: Portable Base Requirement**

Arch has two bit-range extraction forms, both of which read a contiguous range of bits out of a value:

| Form | Syntax | Meaning | SV codegen |
|------|--------|---------|------------|
| Bit-slice | `expr[hi:lo]` | Fixed range, `hi` and `lo` are compile-time constants. Result width `hi−lo+1`. | `expr[hi:lo]` |
| Variable part-select | `expr[start +: w]` / `expr[start -: w]` | Range of constant width `w` at a runtime-variable `start` offset, growing up (`+:`) or down (`-:`) from `start`. Result width `w`. | `expr[start +: w]` / `expr[start -: w]` |

```
let rd: UInt<5> = instr[11:7];        // bit-slice, constant range
let field: UInt<8> = data[idx +: 8];  // variable part-select, runtime start
```

**Any expression may be the base.** `arch check` places no restriction on what a `[hi:lo]` bit-slice or `[start +: w]`/`[start -: w]` part-select applies to. SystemVerilog itself is far more restrictive — its select grammar composes only with an identifier, an indexed access, or a field access, and not with a parenthesized expression of any kind — so the compiler closes that gap in the backend rather than pushing it onto you:

- a base SV can select from directly (`a`, `v[i]`, `s.field`) is emitted as-is;
- **any other base is bound to a compiler-generated named temporary**, and the slice applies to that temporary.

You do not need to work around this by hand. All of the following compile:

```
port a: in UInt<8>;
port b: in UInt<8>;
port s: in UInt<3>;
port c: in Bool;

let w = (a + b)[s +: 4];    // ✓ arithmetic base
let x = a[7:4][1:0];        // ✓ chained slice
let y = (a >> 1)[3:0];      // ✓ shift base
let z = (c ? a : b)[3:0];   // ✓ ternary base
```

`(a + b)[s +: 4]` emits as:

```systemverilog
logic [($bits(a + b))-1:0] arch_idx_base_0;
assign arch_idx_base_0 = a + b;
assign w = arch_idx_base_0[s +: 4];
```

This is the same automatic hoist the single-bit `Index` form (`expr[i]`) has always used, now applied uniformly to `[hi:lo]` and `[start +: w]`/`[start -: w]`.

For same-width modular arithmetic specifically, prefer the wrapping operators (`+%`, `-%`, `*%`) over a slice of an arithmetic result — `a +% b` already produces a same-width value with no truncation boilerplate and no temporary.

> *⚑ **Changed in arch#813 P1 — this replaces a normative restriction.** Earlier releases enforced a "portable base" allowlist in the type checker (`is_portable_bit_slice_base`): bases outside it were a compile error telling you to bind the expression to a `let` first. That rule was retired, and the change is monotone — every program that was valid before is still valid, and some previously-rejected ones now compile.*
>
> *The allowlist was wrong in both directions, which is why it went. **Too permissive**: `Concat`/`Repeat` (arch#807), `FunctionCall`/`MethodCall` (arch#810) and integer literals (`8'hff[s +: 2]`) were all classified portable and emitted bare, yet Icarus 12.0 rejects every one of them, and Verilator rejects the method-call size-cast and literal forms too. **Too restrictive**: arch#653 removed `BitSlice`/`PartSelect`/`Bool`/`EnumVariant` from it, converting a codegen limitation into a permanent user-visible language restriction — the compiler refused `a[7:4][1:0]` while cheerfully auto-hoisting the identical base for `a[7:4][1]`. Stating the rule the other way round (what SV can select from directly; hoist everything else) makes a newly added expression kind safe by default instead of silently non-portable until someone runs the right simulator.*
>
> *A base that reads a runtime `for`-loop iterator is hoisted too, with the temporary declared at the top of the loop body rather than at module scope, where the iterator would not be in scope (arch#861). The hoist applies uniformly to every construct, including inside a `pipeline` stage's `seq`, `let`, and `comb` bodies (arch#845), inside `always_*` blocks and `function` bodies (arch#846), and to `function` calls in any construct (arch#852).*
>
> *Verified dual-simulator — Verilator 5.048 and Icarus Verilog 12.0 (`iverilog -g2012` + `vvp`) both compile and agree on simulated values for arithmetic, chained-slice, shift, ternary, literal, concat, replication, function-call, size-cast and `.reverse()` bases, in both the `[hi:lo]` and `[start +: w]` forms.*

**Single-bit index (`expr[i]`, no colon) is a separate form** — it also serves plain `Vec` element access (`v[i]`), and like the slice forms it places no base restriction on `arch check`. `unsigned(x)[i]`, `signed(x)[i]`, `(x as T)[i]`, and `(a - b)[i]` all type-check. The compiler still guarantees portable *emission* for this form, but does so in the SystemVerilog backend rather than by rejecting anything at `arch check`: a `signed`/`unsigned`/`as T` wrapper around the indexed value is a same-width bit reinterpretation, so it is dropped rather than indexed (`unsigned(x)[i]` emits as `x[i]`); any other non-atomic base (arithmetic, logical, ...) is bound to a compiler-generated named temporary and the index applies to that temporary instead — the same "bind to a named `let`" strategy documented above for `BitSlice`/`PartSelect`, applied automatically. You do not need to work around this by hand.

**3.3 Struct and Enum Types**

+--------------------------------------------------------------------+
| *struct_enum.arch*                                                 |
|                                                                    |
| /// A decoded RISC-V instruction --- packed struct, total 57 bits  |
|                                                                    |
| **struct** DecodedInstr                                            |
|                                                                    |
| opcode: UInt\<7\>,                                                 |
|                                                                    |
| rd: UInt\<5\>,                                                     |
|                                                                    |
| rs1: UInt\<5\>,                                                    |
|                                                                    |
| rs2: UInt\<5\>,                                                    |
|                                                                    |
| funct3: UInt\<3\>,                                                 |
|                                                                    |
| imm: SInt\<32\>,                                                   |
|                                                                    |
| **end** **struct** DecodedInstr                                    |
|                                                                    |
| /// ALU operation selector --- compiler assigns 4-bit encoding     |
|                                                                    |
| **enum** AluOp                                                     |
|                                                                    |
| Add, Sub, And, Or, Xor,                                            |
|                                                                    |
| Sll, Srl, Sra, Slt, Sltu,                                          |
|                                                                    |
| **end** **enum** AluOp                                             |
|                                                                    |
| // Struct literal                                                  |
|                                                                    |
| **let** instr: DecodedInstr = DecodedInstr                         |
|                                                                    |
| opcode: 7\'b0110011, rd: 5\'d1, rs1: 5\'d2, rs2: 5\'d3,            |
|                                                                    |
| funct3: 3\'b000, imm: 0,                                           |
|                                                                    |
| **end** DecodedInstr                                               |
|                                                                    |
| // Field access                                                    |
|                                                                    |
| **let** dst: UInt\<5\> = instr.rd;                                 |
|                                                                    |
| // Enum match --- must be exhaustive                               |
|                                                                    |
| **let** result: UInt\<32\> = **match** op                          |
|                                                                    |
| AluOp::Add =\> a + b,                                              |
|                                                                    |
| AluOp::Sub =\> a - b,                                              |
|                                                                    |
| AluOp::And =\> a & b,                                              |
|                                                                    |
| \_ =\> **todo**!,                                                  |
|                                                                    |
| **end** **match**                                                  |
+--------------------------------------------------------------------+

**3.4 Signal Ownership (Single-Driver Rule)**

Every signal in Arch has exactly one driver --- the block (comb or reg) that assigns it. The compiler enforces this statically. Multiple drivers, floating signals, and unintentional latches are all compile-time errors.

Two user-written `seq` blocks assigning the same register or overlapping vector elements are multiple drivers, even when they use the same clock or mutually exclusive conditions. Overlap is decided per element path: constant indices and struct fields name disjoint bits, so `pr[1].value`, `pr[2].value`, and `pr[1].reserved` written from separate `seq` blocks (for example, one block per element emitted by a `generate_for`) are distinct drivers, while a non-constant index (`pr[idx].value`) or a whole-element write (`pr[1]`) overlaps every element path beneath it. Multiple assignments within one block remain legal. Compiler-generated sequential blocks from thread/TLM lowering carry origin metadata and retain their intentional register-sharing exemption.

A declared scalar, vector, or struct `wire` must have a driver, from a `comb`/`let` assignment or an instance output connection. An instance output may still bind a new net (`y -> result;`); this does not drive a separately declared wire with a different name. Bus bundles require per-field ownership analysis and are excluded from this whole-wire check.

Instance input connection expressions and bare `comb` assignment targets must resolve in the enclosing scope. Generated SystemVerilog files begin with `` `default_nettype none `` and restore `` `default_nettype wire `` at the end, so any residual undeclared net is also rejected by downstream tools.


+--------------------------------------------------------------------+
| *ownership.arch*                                                   |
|                                                                    |
| **module** Example                                                 |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** a: **in** UInt\<8\>;                                      |
|                                                                    |
| **port** b: **in** UInt\<8\>;                                      |
|                                                                    |
| **port** y: **out** UInt\<9\>;                                     |
|                                                                    |
| **comb**                                                           |
|                                                                    |
| y = a.zext\<9\>() + b.zext\<9\>();                                 |
|                                                                    |
| **end** **comb**                                                   |
|                                                                    |
| // ✗ COMPILE ERROR --- y is already driven by the comb block above |
|                                                                    |
| // comb                                                            |
|                                                                    |
| // y = 0;                                                          |
|                                                                    |
| // end comb                                                        |
|                                                                    |
| **end** **module** Example                                         |
+--------------------------------------------------------------------+

> *⚑ The single-driver rule eliminates the most common class of RTL bugs: multiply-driven nets and unintentional latches. It also makes AI-generated code safe --- the compiler rejects any double-assignment.*
>
> ◈ **No implicit latches.** The compiler verifies that every signal assigned in a `comb` block is assigned on ALL control paths. A missing `else` branch or incomplete `match` is a compile error: *"signal \`x\` is not assigned on all control paths in comb block (infers a latch)."* The common default-then-override pattern is safe: `x = 0; if sel / x = a; end if` --- the unconditional default covers the missing else. An exhaustive enum `match` (all variants listed without `_` wildcard) also satisfies this check.
>
> ◈ **Every value identifier must be declared.** A name used in a value expression must resolve to a `port`, `reg`, `wire`, `let`, `param`, `for` iterator, enum variant, a net bound by an `inst` output connection (`clk_out -> gated_w;`), or a visible global. A name that resolves to none of these is a compile error: *"undefined name: `x`"*. This is what stops a typo'd or hallucinated signal from reaching `arch build`, where it would emit SystemVerilog referencing an undeclared net.
>
> ◈ **Comb match uses `=` syntax.** In `comb` blocks, `match` arms use `=` (combinational assign). In `seq` blocks, arms use `<=` (register assign). Enum exhaustiveness is checked in both contexts.
>
> ◈ **A `_` wildcard must be the last arm.** `match` arms are tested in source order (priority semantics — see §4.2.1d). The wildcard `_` matches every remaining value, so any arm written after it is unreachable, and a `match` may contain at most one `_`. Both are compile errors: *"unreachable match arm: the wildcard `_` already matches every value — make `_` the last arm, or remove the arm(s) after it."* A bare identifier arm such as `FOO =>` is **not** a wildcard — it compares the scrutinee against the named constant `FOO`, so it is refutable and may appear in any position. Requiring `_` last makes a `match` mean the same thing regardless of arm order, and stops an AI from silently burying live arms beneath an early default.

**3.5 Vec Methods**

`Vec<T, N>` exposes a small family of parallel-reduction methods that lower to combinational hardware — fully unrolled at elaboration time because N is a compile-time constant. They cover the common patterns that would otherwise be hand-written as parallel compares + reductions + priority encoders.

All predicate-taking methods introduce two implicit identifiers into the argument expression's scope:

- **`item`** — per-iteration element (type `T`)
- **`index`** — position (type `UInt<clog2(N)>`)

These names are only bound inside the argument expression of a Vec method call. They shadow an identically-named enclosing signal for the duration of the predicate with a warning (rename the outer signal to clear the warning).

Choice of identifier names follows SystemVerilog's `with (item)` convention. Predicate lambdas (Rust `|e|`, Scala `e =>`) would clash with ARCH grammar (`|` is bitwise OR; `=>` is reserved for reset clauses); implicit binders avoid the conflict without sacrificing readability.

  -------------------------------------------------------------------------------------------------------------------------
  **Method**               **Returns**                   **Hardware**
  ------------------------ ----------------------------- ----------------------------------------------------------------
  `vec.any(pred)`          `Bool`                        N parallel compares + OR reduction

  `vec.all(pred)`          `Bool`                        N parallel compares + AND reduction

  `vec.count(pred)`        `UInt<clog2(N+1)>`            N parallel compares + popcount tree

  `vec.contains(x)`        `Bool`                        Shorthand for `vec.any(item == x)`; no predicate needed

  `vec.find_first(pred)`   Synthesized struct\           N parallel compares + OR (for `found`) + priority encoder\
                           `{found: Bool, index: UInt<clog2(N)>}`  (for `index`; lowest-index wins, defaults to 0 when none)

  `vec.reduce_or()`        same width as `T`             Per-element bitwise OR reduction (no predicate)

  `vec.reduce_and()`       same width as `T`             Per-element bitwise AND reduction

  `vec.reduce_xor()`       same width as `T`             Per-element bitwise XOR reduction
  -------------------------------------------------------------------------------------------------------------------------

Examples:

```
let first_digit: (found: Bool, index: UInt<2>) = todo!;      // type-only illustration
let {found, index} = chars.find_first(item >= 48 and item <= 57);

let any_high:   Bool             = flags.any(item);
let all_valid:  Bool             = valid_vec.all(item);
let n_ones:     UInt<3>          = bits.count(item == 1'b1);      // N=4 → clog2(5)=3
let has_match:  Bool             = haystack.contains(needle);
let parity:     Bool             = packed_bits.reduce_xor();
```

`find_first` returns a struct that is normally destructured with the `let { ... }` form (see §3.6). The synthesized struct type is named `__ArchFindResult_<W>` internally; users should not reference it by name. Binding any name other than `found` or `index` is a compile error.

**Limitations in v1**. `map`, `fold`, `zip`, `find_last`, `take_while`, and other higher-order method families are not yet available; they are blocked on tuple types and multi-binder predicates. See `doc/plan_vec_methods.md` for the deferred roadmap.

**3.6 Struct Destructuring in `let` Bindings**

Any struct-typed expression can be destructured into per-field locals in a single `let` binding:

```
struct Point
  x: UInt<8>;
  y: UInt<8>;
end struct Point

module Mover
  port p: in Point;
  let {x, y} = p;                        // binds `x` to p.x, `y` to p.y
  ...
end module Mover
```

Rules:
- Listed field names must exist on the struct. Unknown fields are a compile error.
- Partial destructure is allowed — binding a subset of fields ignores the rest.
- No type annotation is allowed; types are inferred from the struct definition.
- No rename form in v1 (`{field: alias}`); if the bound name must differ from the field name, write `let alias = s.field;` separately.
- Grammar: the `{` immediately after `let` is otherwise unused in ARCH (struct literals use `'{...}`), so the form is unambiguous.

Destructuring composes with the `find_first` Vec method for its canonical call site:

```
let {found, index} = haystack.find_first(item == needle);
if found
  result = haystack[index];
end if
```

**3.7 Unpacked-Array Port Modifier**

`Vec<T, N>` ports default to SV **packed** multi-dim emission (`logic [N-1:0][W-1:0] x`), which is portable across Verilator, iverilog, and Yosys. To interop with an external SystemVerilog module whose port shape is fixed unpacked-array (`logic [W-1:0] x [N-1:0]`), declare the port with the `unpacked` modifier between the direction keyword and the type:

```arch
port imd_val_q_i: in unpacked Vec<UInt<32>, 2>;
port imd_val_d_o: out unpacked Vec<UInt<32>, 2>;
```

Effect:
- SV port emission flips to unpacked-array shape.
- ARCH-internal semantics are unchanged — body code indexes the port the same way (`imd_val_q_i[0]`).
- The instantiating SV side may now connect an unpacked-array net (`logic [31:0] q [2]`) directly without packed/unpacked type-mismatch warnings.

Restrictions:
- Only legal on `Vec<T, N>` types (non-Vec usage rejected at parse time).
- Incompatible with `port reg ... unpacked` and `pipe_reg<T, N>` ports (no use case; rejected at parse time).
- Use is intended for **leaf-module port boundaries that face external SV**, or for ARCH-to-ARCH connections where both sides are unpacked. For ARCH-to-ARCH instantiation across an `unpacked` port, the parent's connecting wire must also carry the `unpacked` modifier (see below) — otherwise the parent emits a packed wire, the child emits an unpacked port, and Verilator rejects the shape mismatch.

The same modifier is permitted on internal `wire` declarations to support that ARCH-to-ARCH-unpacked case:

```arch
wire bridge: unpacked Vec<UInt<32>, 2>;
```

Effect mirrors the port form: SV emission flips to unpacked-array shape (`logic [W-1:0] bridge [N-1:0]`); ARCH-internal semantics (lane indexing, lane-by-lane assignment) are unchanged. The same restrictions apply (only legal on `Vec<T, N>`).

Why this is opt-in: unpacked arrays are Yosys-unfriendly during synthesis and historically caused Icarus portability issues. The default packed shape preserves these guarantees; `unpacked` is a deliberate interop hatch for ports and wires that face external SV or that need to mate with an unpacked port across an `inst` connection.

**3.7.1 Ascending Unpacked Dimension (`ascending` modifier)**

The default `unpacked Vec<T, N>` emits the unpacked dimension as `[N-1:0]` (descending). To interop with upstream SystemVerilog declared with the bare `[N]` shorthand (= `[0:N-1]` ascending), add the `ascending` modifier after `unpacked`:

```arch
port csr_pmp_cfg_i:  in  unpacked ascending Vec<UInt<6>, PMPNumRegions>;
port csr_pmp_addr_i: in  unpacked ascending Vec<UInt<34>, PMPNumRegions>;
wire bridge:              unpacked ascending Vec<UInt<6>, PMPNumRegions>;
```

Emits:
```sv
input logic [5:0]  csr_pmp_cfg_i  [0:PMPNumRegions-1]
input logic [33:0] csr_pmp_addr_i [0:PMPNumRegions-1]
logic [5:0]        bridge         [0:PMPNumRegions-1]
```

**Why this matters:** IEEE 1800-2017 §10.10 maps unpacked-array port connections **element-by-position**, not element-by-index. When a `[N]`-declared SV array (positions 0..N-1, indices 0..N-1) connects to a `[N-1:0]` ARCH-emitted port (positions 0..N-1, indices N-1..0), the indices are **silently reversed**: caller's index `i` connects to callee's index `N-1-i`. There is no compiler warning. The `ascending` modifier flips the ARCH-side emission to match upstream's `[0:N-1]`, so position-based mapping aligns indices on both sides.

ARCH-side indexing (`name[i]`) is **unchanged** — `name[0]` is always the first element regardless of SV emission direction. The keyword affects only the SV declaration.

Restrictions:
- Only legal when `unpacked` is also set (`ascending` alone, or on a packed Vec, has no meaning).
- All other `unpacked` restrictions apply (Vec-only, no `port reg`, no `pipe_reg`).
- For ARCH-to-ARCH connections across `ascending` ports, the connecting wire must also be `ascending` — otherwise the position-based mapping reverses inside our codebase too.

**Rule of thumb:** if you're connecting to upstream SV and its port is declared `logic [W-1:0] x [N]` (no explicit range), use `unpacked ascending`. If the upstream port is `logic [W-1:0] x [N-1:0]` (explicit descending), use plain `unpacked`. If both arch-side endpoints are ARCH-generated and you have no SV-interop constraint, plain `unpacked` is fine.

**3.8 Floating-Point Types (FP32 / BF16)**

First-class IEEE-754 floating-point types for LLM-inference datapaths. `FP32` is binary32 (emits `logic[31:0]`); `BF16` is bfloat16 — an 8-bit exponent with a 7-bit stored mantissa (emits `logic[15:0]`). Both are combinational with no hidden pipeline latency.

**Semantics.** Round-to-nearest-even, full subnormals, canonical quiet-NaN, saturating toward-zero float→int — matching the RISC-V special-value profile by default (see the `--fp-compat` flag). The `arch sim` backend computes with the host FPU (bit-identical to IEEE-754 RNE for `+ - * fma`); `arch build` emits self-contained synthesizable `function automatic` helpers (decode → integer-mantissa arithmetic → normalize → RNE → pack) generated from a single bit-vector IR that is also rendered to SMT-LIB2 for machine-checked equivalence proofs.

**Operators.** `+ - *` produce the same float type (no auto-widening), ordered comparisons (`== != < > <= >=`) produce `Bool`, and the built-ins `fma(a, b, c)` (fused multiply-add, single rounding) and `is_nan(x) → Bool` are provided. `/`, `%`, and bitwise/shift operators are **not** defined on floats (compile error).

```
let s: FP32 = a + b;          // + - * → same float type
let f: FP32 = fma(a, b, c);   // fused multiply-add
let gt: Bool = a > b;         // ordered compare → Bool
let nan: Bool = is_nan(a);
```

**3.9 FP4E2M1 / FP6E2M3 / FP6E3M2 --- storage-only block-element formats**

ARCH provides the three sub-8-bit OCP Microscaling (MX) element types. All share one contract, described here in terms of `FP4E2M1`; `FP6E2M3` and `FP6E3M2` differ only in their field split and bounds.

| Type | S/E/M | Bias | Max finite | Min subnormal | SV |
|---|---|---|---|---|---|
| `FP4E2M1` | 1/2/1 | 1 | 6.0 | 0.5 | `logic[3:0]` |
| `FP6E2M3` | 1/2/3 | 1 | 7.5 | 0.125 | `logic[5:0]` |
| `FP6E3M2` | 1/3/2 | 3 | 28.0 | 0.0625 | `logic[5:0]` |

`FP4E2M1` is the OCP MX FP4 element type: 1 sign + 2 exponent (bias 1) + 1 mantissa bit, emitted as `logic[3:0]`. It has **no infinity and no NaN encoding** — every one of its 16 codes is a finite value, and the complete value set is ±{0, 0.5, 1, 1.5, 2, 3, 4, 6}, with one subnormal (0.5) and max finite 6.0.

Unlike every other float type in ARCH, `FP4E2M1` is **storage-only**: it carries values and converts, but has *no operator surface at all*. `a + b`, ordered compares and `is_nan(a)` are compile errors.

That is not a v1 shortcut — it reflects the format. No shipping GPU or accelerator ISA exposes scalar E2M1 arithmetic: NVIDIA PTX states that `e2m1` values *"must be used in a packed format"* and that alternate data formats *"cannot be used as fundamental types"*, and across the whole ISA `e2m1` appears only as a `cvt` source/destination and as a block-scaled matrix operand. AMD's path has the same shape. E2M1 is a **block element**, not a scalar arithmetic type, and it becomes useful when paired with a shared scale (see the block-format proposal, `doc/proposal_mx_block_formats.md`).

`is_nan` is refused rather than answered `false`, because the format cannot represent the concept — a constant answer would imply the question was meaningful.

The idiom is widen → compute → narrow once:

```arch
let av: FP32 = a.to_fp32();          // exact: a 2-bit significand always fits
comb y = (av * s).to_fp4e2m1(); end comb   // or .to_fp6e2m3() / .to_fp6e3m2()
```

**3.10 E8M0 --- the MX block scale type**

`E8M0` is the shared-scale type of the OCP MX block formats: 8 bits of unsigned biased exponent (bias 127) denoting the value 2^(e-127), emitted as `logic[7:0]`.

It is deliberately **not a float**, and the differences are not cosmetic:

- **No sign and no mantissa** --- it is an exponent, not a significand.
- **No infinity.**
- **No zero.** This is the easiest thing to get wrong: `0x00` is **not** zero, it is the *minimum scale* 2^-127. A block of all-zero values is expressed by its elements, not by its scale.
- **`0xFF` is NaN**, and at block level a NaN scale marks the entire block NaN regardless of the element encodings.

Consequently `E8M0` supports **no arithmetic at all** --- `a + b` on two scales would add exponent *codes*, which denotes nothing. Convert to `FP32` to compute:

```arch
let scale: FP32 = s.to_fp32();     // the VALUE 2^(e-127), exact for every code
comb y = scale * x; end comb
```

**Conversions.** `.to_fp32()` yields the scale value; it is exact for all 255 finite codes (E8M0 and FP32 share the bias, so codes 1..254 map straight onto the FP32 exponent field, and `0x00` = 2^-127 lands on an FP32 subnormal). `.to_e8m0()` extracts a float's binary exponent, **flooring to a power of two** as a scale must, with the MX-reference clamping: underflow (zero or subnormal) to the minimum scale `0x00`, and non-finite input to NaN `0xFF`.

**`is_nan`** *is* available on `E8M0` --- unlike the sub-8-bit element formats, it genuinely has a NaN encoding, and testing for it is how a consumer detects a NaN block.

**3.10a UE4M3 --- the NVFP4 block scale type**

`UE4M3` is the shared-scale type of NVIDIA's NVFP4 block format. Per PTX it is
*a 7-bit unsigned floating-point format, MSB padded with zero, whose NaN value
is limited to `0x7f`*: an 8-bit carrier whose bit 7 is always zero, with bits
`[6:0]` holding a 4-bit exponent (bias 7) and a 3-bit mantissa.

**It is not `FP8E4M3`**, and using that type as a stand-in is a real bug, not
an approximation: `FP8E4M3` is signed, and its NaN is sign-agnostic
(`S.1111.111`) rather than the single code `0x7F`. It is, however,
*numerically* `FP8E4M3` restricted to sign 0 --- every one of its 128 codes
denotes the same value as the `FP8E4M3` code with the same bits --- which is
why its conversions reuse the proven E4M3 helpers rather than adding a second
rounder.

Two differences from `E8M0` matter downstream:

  - **`UE4M3` has a zero** (`0x00`). `E8M0`'s `0x00` is the *minimum scale*
    2^-127.
  - **Its value is not a power of two** (it has a mantissa). Dividing by an
    `E8M0` scale is exact; dividing by a `UE4M3` scale is not.

Like `E8M0` it is a **scale, not a float**: no arithmetic, no ordered
compares. `.to_fp32()` yields the scale value, `.to_ue4m3()` narrows a float
to a scale, and `is_nan` tests the single code `0x7F`. Because a scale is
non-negative, `.to_ue4m3()` takes the **magnitude** of its operand (as
`.to_e8m0()` does) and always clears the padding bit.

`UE4M3` is also a `ScaledVec` scale --- that is what it exists for --- giving
NVFP4 as `ScaledVec<FP4E2M1, 16, UE4M3>`. The block operations do not need a
power-of-two scale: `scaled_quantize` never divides by the scale at all, so
the single-rounding property survives. See §3.11.1.




**Conversions.** `.to_fp32()` widens exactly. `.to_fp4e2m1()` narrows with round-to-nearest-ties-to-even and **saturates** on overflow. Saturation is profile-independent here, unlike fp8 where `--fp-compat` selects between a NaN/inf result and `satfinite`: E2M1 has neither a NaN nor an infinity to produce, so saturation is the only representable behavior. Cross-format conversions compose through `FP32`, each step exact or singly rounded.

**Literals.** A float literal in an `FP4E2M1` slot is rounded at compile time; one that **overflows is a compile error** (matching fp8), never a silently clamped constant. The bound is `|x| >= 7.0` — the round-to-nearest midpoint between max finite 6.0 and the next would-be value 8.0.


**No implicit conversion.** Mixing distinct float formats (`FP32`, `BF16`, `FP8E4M3`, `FP8E5M2`, `FP4E2M1`), or float and integer, in an operator is a compile error; convert explicitly:

  - `x.to_fp32()` — `BF16`→`FP32` (exact widen) or `SInt<N>`/`UInt<N>`→`FP32` (RNE).
  - `x.to_bf16()` — `FP32`→`BF16` (round-to-nearest-even).
  - `x.to_sint<N>()` / `x.to_uint<N>()` — float→integer, toward-zero, per-N saturating, NaN→type-max (RISC-V profile).

**Rounding convention: correctly-rounded (CR) vs. f32-routed (VR(f32)).** Not every float op/conversion is correctly-rounded to its destination format. Two are declared to route through an `FP32` intermediate instead, matching mainstream hardware (NVIDIA Tensor Core / TPU bf16-fma convention; RISC-V has no direct int→bf16 instruction):

  - `fma(a, b, c)` with `BF16` operands ≡ `narrow_bf16(fma(f32(a), f32(b), f32(c)))` — one correctly-rounded `FP32` fma, then a second rounding narrow to `BF16`. **Not** correctly-rounded `a·b+c` in `BF16` (differs on ~0.37% of finite inputs, always by 1 ULP). See PR #627.
  - `<SInt<N>|UInt<N>>.to_bf16()` ≡ `narrow_bf16(f32(i))` — routes through `FP32` rather than converting directly to `BF16`. This is a double rounding and is **not** correctly-rounded int→`BF16` for `|i| ≥ 2²⁴` (integers below `2²⁴` are exact in `FP32`, so no double-rounding hazard). Witness: `i = 16842753` (`= 2²⁴+2¹⁶+1`) → arch produces `0x4b80`; the correctly-rounded `BF16` value is `0x4b81` (off by 1 ULP) — `(float)16842753` ties-to-even down to the exact `BF16` midpoint between `0x4b80`/`0x4b81`, and the narrow then ties to the even significand. Brute-forced over `[1, 2³⁰)`: 8064 mismatches, all `|i| ≥ 2²⁴`, each off by exactly 1 `BF16` ULP. See issue #629.

  All other float ops (`+ - *`, `f32` `fma`, `f32`↔`BF16` narrow/widen, comparisons, float↔int per §3.8) are correctly-rounded (machine-checked — see `proofs/lean_fp_equiv` and the SMT equivalence suite under `tests/fp_v1/smt_proof`).

  General convention: **compile-time float constants are correctly rounded from source** (a `BF16` literal in any known-float slot — `let`, `init`, reset, port default, comparison operand — is rounded once, directly, at compile time; never routed through `FP32`); **runtime `BF16` operations/conversions listed above are f32-routed**. This split is intentional — literals have no hardware rounding step to emulate, while `bf16_fma` and `int.to_bf16()` mirror how real hardware computes them.

**Literals.** A float literal (`1.5`, `3.0e-2`, `0.0`) is **context-typed**: in a slot with a known float type it takes that type, correctly rounded to the target format's bit pattern at compile time (round-to-nearest-even, a single rounding step directly from the decimal source — never routed through an intermediate format). This covers every known-float-type slot: typed `let` (`let h: BF16 = 1.5;`), `reg`/`port reg` `init` (`reg acc: BF16 init 1.5;`), `reg`/`port reg` reset (`reg acc: BF16 reset rst => 1.5;`), a comparison or `+ - *` against a known-format operand — including a conversion result (`a_bf16 > 0.5`, `x.to_bf16() > 1.0`) — and a direct assignment to a known-format target — scalar, `Vec` element, or struct field, in `comb` or `seq`, including ternary arms (`h <= 0.5;`, `v[i] = 1.5;`, `s.f = 0.75;`, `h <= sel ? 2.5 : 0.25;`). No `.to_bf16()`/`.to_fp32()` cast is needed in any of these positions — write the plain decimal literal. A **standalone or ambiguous** literal (no float-type context to infer from) still defaults to `FP32`, exactly as before.

Compile-time rounding is exact and deterministic: parsing the decimal text to `f64` (Rust's parser is correctly rounded) and then rounding that `f64` directly to the target format's bit pattern is a single RNE step, safe for any format with fewer significand bits than `f64`'s 53 (in particular `FP32`, `p`=24, and `BF16`, `p`=8). This is a *compile-time constant fold*, not a runtime conversion — it does not weaken the no-implicit-conversion rule for runtime values (a `BF16` signal added to an `FP32` signal is still rejected; only a *literal* takes its type from context). Runtime conversions (`x.to_bf16()` on a non-constant value, or `int.to_bf16()`) are unaffected and keep their separately-documented, `FP32`-routed semantics (see "Rounding convention" above and issue #629).

An integer literal in a float slot (`reg acc: BF16 init 1;`, `let h: BF16 = 1;`, `reset rst => 1`) is always rejected — write the float spelling (`1.0`) instead. This is intentional: the bit pattern of a small integer is almost never the intended float value.

The rule is **uniform across all slots**: `let`, `init`, reset, port defaults, and comparison operands all fold the same literal to the same bit pattern via the same single-rounding path. (History: the reset slot briefly rounded through an `FP32` intermediate — a double rounding that differs from the correctly-rounded value for decimals landing within half an `FP32`-ulp of a `BF16` rounding midpoint, e.g. `1.003906250931322574615478515625` = 1 + 2⁻⁸ + 2⁻³⁰ produced `0x3F80` instead of the correctly-rounded `0x3F81`. That path was superseded when context-typed literals landed; the regression suite locks reset ≡ init ≡ let on this witness.)

**FP8 formats (FP8E4M3 / FP8E5M2).** The two OCP OFP8 8-bit formats are first-class types with the same operator surface as `FP32`/`BF16` (`+ - *`, `fma`, ordered compares, `is_nan`), each emitting `logic[7:0]`:

  - **`FP8E4M3`** — 1 sign + 4 exponent + 3 mantissa bits, bias 7. Per the OCP OFP8 spec this format has **no infinities**: the sole NaN encoding is `S.1111.111` (`0x7F`/`0xFF`), and exponent 15 with mantissa < 7 encodes the *finite* values 256…448. Max finite 448, min subnormal 2⁻⁹.
  - **`FP8E5M2`** — 1 sign + 5 exponent + 2 mantissa bits, bias 15, IEEE-style: ±inf at `0x7C`/`0xFC`, NaN class above it, max finite 57344 (`0x7B`), min subnormal 2⁻¹⁶.

  All fp8 arithmetic is **widen → `FP32` op → narrow** (like `BF16`): `+ - *` round once from the exact `FP32` result and are **machine-proved correctly rounded** — exhaustive SMT `unsat` for every fp8 compare, conversion, and binary op under both `--fp-compat` profiles (`tests/fp_v1/smt_proof`, test `fp8_smt_proofs`). `fma(a,b,c)` is fused `FP32`-accumulate (one CR f32 fma, then a narrow — same VR(f32) convention as the `BF16` fma). Its second rounding was characterized exhaustively over all 2²⁴ triples per format×profile (`examples/fp8_fma_char.rs`): **`FP8E4M3` fma is machine-proved correctly rounded** — the SMT miter against a true CR reference (exact fma in a wide-significand sort, one OCP rounding) discharges `unsat` under both profiles, and the exhaustive sweep measured 0 mismatches (the double rounding is innocuous across E4M3's dynamic range); **`FP8E5M2` fma deviates on 18960/2²⁴ inputs (0.113%) under riscv and 15888/2²⁴ (0.095%) under cuda**, always by 1 ULP. Witness: `fma(0x1E, 0x7A, 0x01)` = (1.5·2⁻⁸)·49152 + 2⁻¹⁶ = 288 + 2⁻¹⁶ — correctly rounded is 320 (strictly above the 256/320 midpoint 288), but 2⁻¹⁶ is exactly half an f32 ULP at 288, so the f32 step ties-to-even down to exactly 288, and the narrow then ties-to-even down to 256. Compares are exact (quiet on NaN).

  **Accumulation guidance.** For accumulation loops (dot products, running sums), hold the accumulator in `FP32` and narrow once at the end — that is the hardware-realistic and numerically superior pattern. FP8 tensor hardware (NVIDIA Tensor Core MMA, AMD MFMA) accumulates in a wide register and converts once per tile; narrowing to fp8 every step both loses precision (fp8 quantization noise compounds per iteration) and adds a rounding per step:

```
reg acc: FP32 reset rst => 0.0;
seq on clk rising
  acc <= fma(a.to_fp32(), b.to_fp32(), acc);    // wide accumulate
end seq
comb result = acc.to_fp8e5m2(); end comb        // ONE narrow at the end
```

  The fp8-typed `fma(a,b,c)` is a convenience for single-step updates where the result must live in fp8 anyway.

  **Conversions (total surface, v2).** `x.to_fp32()` (exact widen from any narrower float). `.to_fp8e4m3()` / `.to_fp8e5m2()` accept `FP32`, `BF16`, the *other* fp8 format, and integers. `.to_bf16()` accepts fp8. `.to_uint<N>()` / `.to_sint<N>()` accept fp8 (toward-zero, saturating, NaN→profile — same rules as `FP32`). Every route composes through `FP32` and is **exact or correctly rounded with a one-line argument**: fp8→`BF16` is exact (≤4-bit significands and both fp8 exponent ranges fit inside `BF16`'s); every other route's intermediate is exact in `FP32` (float widens are exact; integers relevant to fp8 magnitudes sit far below 2²⁴), so the final RNE narrow — or the proven `FP32`→int step — is the only rounding. Profile-dependent overflow applies to fp8 targets (e.g. `e5m2(1024).to_fp8e4m3()` → NaN `0x7F` riscv / `0x7E` cuda).

  **Narrowing overflow is profile-dependent** (`--fp-compat`, see below): under `riscv` (default) an `FP32` value whose RNE rounding exceeds the format's max finite maps to `±inf` for `FP8E5M2` and to NaN `0x7F` (sign dropped — the format has no infinities) for `FP8E4M3`; under `cuda` both formats **saturate to ±max-finite** (`±0x7B` / `±0x7E`, PTX `cvt.rn.satfinite` semantics), including for ±inf inputs. The E4M3 overflow boundary follows OCP: a rounded magnitude ≥ 480 overflows, while 464 ties *down* to 448 (even significand) and stays finite. Canonical NaNs: `FP8E4M3` `0x7F` under both profiles; `FP8E5M2` `0x7E` riscv / `0x7F` cuda.

  **Literals** follow the context-typing rule above (`let x: FP8E4M3 = 1.5;` folds to `0x3C` at compile time), with one addition: a literal that overflows the fp8 format (`let x: FP8E4M3 = 500.0;`) is a **compile error**, not a silent saturation — the profile-dependent overflow rules above apply only to runtime narrowing. Use an `FP32` value and convert at runtime if saturation/infinity is intended.

**Composite positions (v2).** Floats of every format may appear inside `Vec<T,N>` (element access `v[i]` carries the element's float type, including through `for` loops and reg-of-Vec resets), as `struct` fields (`s.f` carries the field's float type, for both reads and comb writes), and in module-local `function` parameters, locals, and return types. Operator dispatch, context-typed literals (`v[i] + 0.5`, `s.f > 0.25`), and the no-implicit-conversion rule all behave exactly as for scalar float signals; a `Vec`-of-float reg reset takes a float literal broadcast to every element (an integer literal there is rejected — same foot-gun rule as scalar float regs). Float-typed `param`s work for every format (`param HBIAS: BF16 = 0.5;` — the literal default is context-typed to the declared format and the SV emits the rounded bit pattern), and float signals dispatch correctly inside every construct: `fsm` regs/ports, `pipeline` stage regs (including cross-stage `Stage.reg` reads), `thread` bodies (including `wait until` on float compares), `bus` float signals (`m.data = s.data + s.data` dispatches `arch_f32_add`), and `tlm_method` argument/return types (`tlm_method scale(x: FP32, k: FP32) -> FP32` — the synthesized arg-latch registers reset with a typed float zero). Remaining restrictions: `/`, `%`, bitwise and shift operators stay compile errors on floats.

**Floats in `arch formal`.** Float signals participate in `assert`/`cover` properties: they ride as plain bit-vector carriers, and every float operation (`+ - *`, `fma`, ordered compares, `is_nan`, `.to_fp32()` and the `FP32`→narrow conversions) dispatches to the *same machine-proven QF_BV `define-fun`s* the SystemVerilog and the offline SMT equivalence proofs are rendered from — one source, no drift, and **no solver floating-point theory involved**, so any bit-vector solver works. User properties therefore compose over already-proven operators rather than re-deriving IEEE semantics. Float literals in properties are context-typed as usual (`a > 1.0`). Refuted properties render float signals in counterexamples as their carrier bit patterns. Cost guidance: add/compare cones and *any* fp8/BF16 cone discharge in seconds; a property whose cone contains an `FP32` multiplier or `fma` can be SAT-hard — split the property at the multiplier boundary or constrain its inputs. Float→integer conversions inside plain solver properties compose through the proven helpers (`.to_uint<N>()`/`.to_sint<N>()` on floats work).

**Input constraints: `assume`.** `assume Name: expr;` is a sibling of `assert`/`cover` declaring an input constraint. The QF_BV solver path conjoins every assume as a hypothesis at each timestep of the unroll (all asserts and covers see only constrained inputs); `arch build` emits it as a concurrent `assume property` for downstream tools; and the error-bound engine (below) mines range-shaped assumes — conjunctions of `sig >= lit` / `sig <= lit` — into interval hypotheses. Both classes of vacuous proof are guarded (see §12.3): jointly-unsatisfiable assumes and unreachable implication antecedents are reported as VACUOUS rather than PROVED, so an over-constrained design cannot masquerade as verified.

**Numeric error bounds: `assert<bound_err>`.** A second property class states that a comb float signal is close to its *real-valued specification* — the same dataflow evaluated over ℝ with every rounding removed:

```
assume a_rng: (a >= 0.5) and (a <= 1.0);
assume b_rng: (b >= 0.5) and (b <= 1.0);
wire y: FP32;
comb y = fma(a, b, a * b); end comb

assert<bound_err> y_abs: abs(y - exact(y)) <= 0.000001;                  // absolute
assert<bound_err> y_rel: abs(y - exact(y)) <= 0.000001 * abs(exact(y)); // relative
assert<bound_err> y_ulp: abs(y - exact(y)) <= 8.0 * ulp(exact(y));      // in ULPs
```

The spec builtins `exact(sig)`, `abs(e)`, `ulp(e)` are legal only inside `assert<bound_err>` (using them elsewhere is a type error), and cross-format comparisons are permitted there — the property is over reals, not carriers. These properties are **specification-only**: `arch build` emits no SVA for them.

Discharge is by an external error engine (`--error-engine`, default and currently only `gappa` — found via `PATH`, `$GAPPA_BIN`, or `~/bin/gappa`). The compiler renders the signal's cone twice into the engine's language — once *faithfully rounded*, modeling the RTL exactly (each `FP32` op is one RNE rounding; narrow-format arithmetic is the VR(f32) double rounding `rnd_fmt(rnd_f32(·))`; conversions round to their target; `.to_fp32()` widens exactly) — and once bare over ℝ as `exact(·)`. The soundness of modeling each RTL operator as ideal rounding is precisely the per-operator correctly-rounded theorems (§3.8, `tests/fp_v1/smt_proof`). A proved bound reports the engine's *derived enclosure* for the error term (the tightest bound it can establish, typically tighter than the asserted one).

Rules and honest limits:
- **Every input port in the cone must be range-constrained** by assumes (both bounds); error bounds are inherently range-dependent. Missing ranges are a compile error naming the ports.
- ULP goals are checked via the sound relative form `N·2⁻ᵖ` (for normal values `ulp(x) > 2⁻ᵖ·|x|`), conservative by at most 2×.
- Cones are feedforward comb arithmetic: `+ - *`, `fma`, float conversions, signals, float literals. Registers, ternaries, and comparisons inside the cone are rejected (bounded unrolling of accumulators is future work).
- Relative/ULP goals over ranges that permit **cancellation** are legitimately unprovable (relative error is unbounded near zero) — the engine reports INCONCLUSIVE with the best derivable absolute enclosure, never a false proof.
- **A narrowing conversion in the cone must be provably in range.** The engine models each format as `float<precision, min_exponent>`, which bounds precision and the smallest exponent but has **no largest** one — so left to itself it reasons about an idealized format of unbounded range and never sees overflow. Real narrow formats saturate (`FP4`/`FP6`, and fp8 under `--fp-compat=cuda`) or produce NaN/Inf (fp8 under `riscv`), where the error is nothing like a rounding error. Each narrow therefore carries a side condition `|input| ≤ max_finite`, discharged by the engine alongside the goal; a cone whose assumed ranges reach past that point reports INCONCLUSIVE naming the format and its limit, never a proof. (Before this was enforced, a cone narrowing `[1000, 2000]` to `FP8E4M3` — largest finite 448 — proved a bound of 64 while the hardware returned NaN.)
- NaN/Inf are outside the real-valued analysis; the bit-level property classes above cover them.

**Compatibility profile.** `arch build|sim --fp-compat=riscv|cuda` (default `riscv`) selects the special-value corners. Both profiles share an identical RNE arithmetic core and differ only in the canonical NaN bit patterns (`0x7FC00000`/`0x7FC0` vs `0x7FFFFFFF`/`0x7FFF`; for fp8 see the FP8 paragraph above), the NaN→int result (type-max vs `0`), and the fp8 narrowing-overflow behavior (non-saturating vs `satfinite` — see the FP8 paragraph above).

**3.8a Pipelined operators (`<pipelined, N>`)**

The float builtins above (`fma`, and any future registry-backed operator) are
combinational by default: `fma(a, b, c)` lowers to a single comb cone, correct
but capped at whatever clock a same-cycle multiply-add-normalize datapath can
close at. For operators the compiler has a *characterized, staged*
implementation for, an explicit pipelined variant is available:

```
fma<pipelined, N>(a, b, c)
```

`pipelined` is a reserved keyword (shared with `pipeline` / `pipe_reg`); `N`
is the declared pipeline depth, a **compile-time integer literal** (v1
restriction — no const-param-resolvable expressions yet, matching
`pipe_reg<T, N>`'s existing literal-only depth). The compiler looks up
`(operator, type-profile, N)` in a built-in implementation registry; a miss
is a hard error enumerating the depths that *do* exist for that operator/type
pair:

```
error: no pipelined implementation of fma<FP32> with 5 stages
  available depths: {6}      (run `arch ops` to list all)
```

Run `arch ops` (or `arch ops --pipelined`) to list every registered
`(operator, profile, depth)` combination, its verification status, and its
characterized fmax — the concrete set is intentionally kept out of this
normative section (it churns as implementations are added) and lives in the
generated `doc/generated/pipelined_ops.md` instead.

The **block operators** of §3.11 take the same variant:
`scaled_quantize<Fmt, pipelined, N>(v)` and `scaled_dot<pipelined, N>(a, b)`,
for `E8M0`-scale blocks (the boundary-compare `UE4M3` scale is not pipelined
yet). Their critical path is dominated by the per-element FP32 multiplies, so
those are staged while the block-specific work (the shared-scale reduction and
the narrowing) stays combinational. Unlike `fma`, `N` here is **not a free
choice**: each block shape has one fixed staged latency (a quantize is `5`; a
dot is `3` plus its reduction-tree depth — `6` for an 8-element block), and the
type checker reports the required `N` if a different one is written. As with
`fma`, the staged form is emitted only under `arch build --staged-ops`;
otherwise the call lowers to the combinational operator inside the pipe_reg
cascade (correct latency, un-retimed).

`scaled_dot<pipelined, N>` is available for any block size `N`: the coarse
per-level staging pipelines the `f32_add` reduction tree one level per stage,
and for a non-power-of-two count the tree carries an odd element across a
round. The emitter inserts delay-balancing pass-through registers on carried
paths so every element crosses the same number of stages (registers delay,
they do not add — unlike zero-padding, which would turn `-0.0` into `+0.0`, a
real value change). The combinational `scaled_dot` (drop `pipelined`) likewise
handles any `N`. `scaled_quantize` has no such restriction — its per-element
multiplies run in parallel at a uniform depth.

**The call's depth is authoritative; the tap is a consistency check.** A
`<pipelined, N>` call produces a value with latency `N` — it must be bound
into a `pipe_reg<T, N>`-typed target via the matching `@N` tap, exactly like
any other pipe_reg write:

```
port acc_out: out pipe_reg<FP32, 6>;
seq on clk rising
  acc_out@6 <= fma<pipelined, 6>(a, b, acc_in);
end seq
```

The `6` in `<pipelined, 6>` is the single source of truth for the operator's
latency — it is *not* inferred from the `pipe_reg` declaration or the `@N`
tap. If the tap and the call disagree, it's an error naming both numbers:

```
acc_out@6 <= fma<pipelined, 4>(a, b, c);
// error: latency-4 result bound at @6
```

An untapped (bare) target is likewise an error — a latency-`N` (`N > 0`)
result has no cycle to land on without an explicit `@N`. And a `<pipelined,
N>` call is rejected outright in a `comb` block or a `let` binding (both are
always combinational, latency-0 contexts):

```
let x: FP32 = fma<pipelined, 6>(a, b, c);
// error: `fma<pipelined, 6>(...)` produces a latency-6 result and cannot be
//        used in a `let` binding (always combinational); bind it in a `seq`
//        block via `target@6 <= fma<pipelined, 6>(...)`
```

**No auto-alignment (v1).** Combining operands that materialize at different
cycle offsets in one expression — including a `<pipelined, N>` call's own
arguments — is a compile error naming both cycles; there is no automatic
delay-line insertion to align them. If you need aligned operands, tap each
one explicitly at the same `@N` first:

```
let bad: FP32 = fadd(acc@6, x);   // error: operands at cycle 6 and cycle 0
```

**The delay-line trap.** `pipe_reg<T, N>` is a delay line — N flops shifting
a *value* — not an operator retimer. Writing a bare comb call into a pipe_reg
tap still compiles and is still correct (the flops just delay the comb
result), but it does **not** distribute the operator's logic across the
stages, so it does not get the pipelined variant's timing benefit. This is
almost always a mistake, so the compiler warns (not errors — the form stays
legal, matching existing `pipe_reg` delay-line semantics):

```
acc_out@6 <= fma(a, b, c);
// warning: comb `fma` delayed 6 cycles via `@6`; did you mean
//          `fma<pipelined, 6>(...)`?
```

**Codegen status.** `arch build` / `arch sim` bind every registry entry that
carries a codegen implementation (currently `fma<FP32, 6>`) to the following
shape: the ordinary combinational operator (`fma(a, b, c)` — the same helper
bare `fma` calls) feeds the `pipe_reg<T, N>` register cascade the call is
bound to, i.e. the emitted RTL is *comb operator + N register stages*, not a
hand-split staged datapath:

```systemverilog
always_ff @(posedge clk) begin
  acc_out_stg1 <= arch_fma_f32(a, b, acc_in);  // stage 1: the comb operator
  acc_out_stg2 <= acc_out_stg1;                // stages 2..N-1: passthrough
  ...
  acc_out      <= acc_out_stg5;                // final tap
end
```

The native-sim backend mirrors this exactly (the same N-deep shift structure,
evaluated on the same clock-edge semantics). **Sequential equivalence to the
comb operator holds by construction**: the staged form is a pure N-cycle
delay of a value computed by the same already-verified comb IR node, not an
independently written pipeline that could diverge from it — there is no
separate "staged datapath" to prove equivalent, only the comb operator (already
verified — see the FP correctness work referenced in §3.8) plus an ordinary
register cascade (already verified — same as any other `pipe_reg` write).
Cross-backend (native-sim ⇄ Verilator-on-emitted-SV) lock-step agreement is
regression-tested (random operands, back-to-back throughput, mid-stream
reset).

The **timing win** (the entire point of `<pipelined, N>` over a delay-lined
comb call) comes from downstream synthesis retiming the register cascade
across the comb cone — the compiler emits the *shape* that synthesis can
retime, it does not perform the retiming itself. A registry entry's
characterized fmax (`arch ops`, `doc/generated/pipelined_ops.md`) reflects
that downstream synthesis result, not something visible in the emitted RTL
directly; see `tests/fp_v1/synth/README.md` for the characterization flow and
its current reproducibility caveats.

A registry row that typechecks but has no codegen binding wired yet (a future
row landed ahead of its codegen support) still refuses explicitly at `arch
build` / `arch sim` — "not yet implemented" — rather than silently falling
back to an un-retimed comb cone; there is no such row today.

**3.11 ScaledVec --- block-scaled vectors (OCP MX / NVFP4)**

```arch
ScaledVec<Elem, N, Scale>
```

`N` narrow elements sharing one scale --- the unit of meaning in the OCP
Microscaling (MX) formats. The scale is a **parameter, not a fixed type**,
because the two ecosystems genuinely differ --- MX uses `E8M0`, NVFP4 uses a
`UE4M3` that is *not* our `FP8E4M3` (unsigned, 7 significant bits, NaN
`0x7F`). Both scales are supported:

```arch
type MXFP4 = ScaledVec<FP4E2M1, 32, E8M0>;
type NVFP4 = ScaledVec<FP4E2M1, 16, UE4M3>;
```

The three arguments are constrained:

  - **`Elem`** must be `FP4E2M1`, `FP6E2M3`, `FP6E3M2`, `FP8E4M3` or
    `FP8E5M2`. `FP32`/`BF16` and integer types are rejected --- a shared
    scale has no meaning over wider or integer elements.
  - **`N`** is a const expression `>= 1`. A block with no elements is just a
    bare scale.
  - **`Scale`** must be `E8M0` (OCP MX) or `UE4M3` (NVFP4, §3.10a).
    `FP8E4M3` is **not** a stand-in for `UE4M3` --- that one is signed and
    its NaN is sign-agnostic. The two scales differ in more than width:
    `E8M0` is a pure power of two with no zero, `UE4M3` carries three
    mantissa bits, *has* a zero at `0x00`, and reserves `0x7F` (not `0xFF`)
    for NaN. Those differences reach the surface, so they are spelled out
    per operation below rather than left implicit.

**A block is one packed word, not an array.** Layout is
`{ scale[w-1:0], P[N-1], …, P[1], P[0] }` --- scale in the high bits,
element `0` in the low bits, matching the `Vec` convention above. Width is
`scale_w + N × elem_w`, so `ScaledVec<FP4E2M1, 32, E8M0>` is
8 + 128 = **136 bits**.

**No arithmetic, no ordering, no indexing.** OCP MX §6 defines exactly one
operation on blocks --- the dot product `X^A · X^B · Σᵢ(Pᵢ^A × Pᵢ^B)`, exposed
as `scaled_dot` (§3.11.2) --- and no add, multiply or ordered compare. ARCH
refuses all of them at the type checker rather than inventing semantics:

```arch
y = a + b;    // error: no arithmetic on a block-scaled vector
y = a < b;    // error: an encoding order is not a value order
e = a[0];     // error: a block is one packed value, not an array
```

**`==` and `!=` are available, as an ENCODING compare.** They lower to a
plain SV `==` on the packed word --- a bit compare, exactly as for `Vec` and
struct. This is what makes formal properties and testbench checks about
blocks writable at all.

Read the result carefully, because it differs from `Vec<UInt<N>, K>`, where
bit equality *is* value equality:

  - equal bits **always** mean equal values;
  - unequal bits do **not** mean unequal values.

The same numbers can be encoded with a different (scale, element) split ---
scale `2^1` with element `1.0` denotes the same value as scale `2^0` with
element `2.0` --- and a NaN block (`scale = 0xFF`) ignores its element bits
on load, so two semantically identical NaN blocks can differ bitwise. `==` is
therefore sound but **not complete** as a value test; for a value comparison,
`scaled_dequantize` both operands and compare the `FP32` results.

An element read only has meaning as `X × Pᵢ`, so reading one goes through the
whole-block conversion: `scaled_dequantize(b)[i]`. Refusing `a[0]` is
deliberate --- silently returning the raw code `Pᵢ` without its scale would be
a numeric bug with no diagnostic.

**`split` ports.** A port may opt into a two-signal SV boundary:

```arch
port b: in MXFP4;         // one packed `logic [135:0] b`
port c: in split MXFP4;   // `logic [7:0] c_scale` + `logic [127:0] c_elems`
```

`split` is an **SV-boundary shape only** --- it changes no ARCH-level
semantics, and the module body refers to the block by its single name either
way (the compiler emits the concatenation/part-select glue). It exists
because a real datapath feeds the scale into the exponent path and the
elements into the mantissa path, so packing and unpacking a 136-bit word per
block is pure overhead. Only legal on a `ScaledVec` type. `arch sim` has no
SV boundary and so keeps the packed member.

**Named formats** are ordinary type aliases; declare them once in a package
(§3.12):

```arch
package MxFormats
  type MXFP4 = ScaledVec<FP4E2M1, 32, E8M0>;
  type MXFP6 = ScaledVec<FP6E3M2, 32, E8M0>;
  type MXFP8 = ScaledVec<FP8E4M3, 32, E8M0>;
end package MxFormats
```

The MX named formats all fix `N = 32` and an `E8M0` scale. Other `N` values
are legal in the framework --- `ScaledVec<FP4E2M1, 16, E8M0>` is a well-formed
type --- they simply may not be called MXFP4.

**3.11.1 `scaled_quantize` / `scaled_dequantize`**

The two conversions between a `Vec<FP32, N>` and a block:

```arch
scaled_quantize<Fmt>(v)                      // Vec<FP32,N> -> Fmt
scaled_quantize<Fmt, policy, rounding>(v)    // ... with explicit selectors
scaled_dequantize(b)                         // block -> Vec<FP32,N>
```

**The output format is spelled, never inferred.** A `Vec<FP32, N>` operand
says nothing about which element format or scale to quantize into --- MXFP4
and MXFP8 are equally valid results --- so `Fmt` is a required type argument.
It may be an alias (`scaled_quantize<MXFP4>(v)`, the normal form) or written
inline. The operand's length must equal the format's `N`; quantizing 32
values into a 16-element block is a compile error, not a truncation.

`scaled_dequantize` needs no annotation: `N` and the formats all come from
the block's own type. It yields `Vec<FP32, N>` with the scale already
applied, and is the only way to read an element (§3.11).

| Selector | Values | Default |
|---|---|---|
| `policy` | `floor_pow2`, `ceil_pow2`, `exact` | **scale-dependent** --- see below |
| `rounding` | `rne` (`rtz`, `rna` reserved) | `rne` |

`floor_pow2` is the OCP §6.3 rule: the shared scale is the largest power of
two that normalizes the block maximum into the element format's top binade.
Because that binade's largest *representable* value is below its top, some
elements saturate --- routine under this policy, not a corner case.
`ceil_pow2` rounds the scale up instead when the block maximum is not already
a power of two, trading the top element codes for fewer saturations. `exact`
takes `X = RNE(amax / elem_max)`, using the scale's mantissa instead of
discarding it; it is **refused for `E8M0`**, where every value is already a
power of two and there is no mantissa to use.

**The default policy depends on the scale**, because one default cannot serve
both: `floor_pow2` for `E8M0` (OCP §6.3), `exact` for `UE4M3`. Defaulting a
UE4M3 block to `floor_pow2` would discard all three of its mantissa bits and
silently produce a power-of-two-scale block where NVFP4 was asked for ---
numerically a different format from the one every NVFP4 implementation ships.
Write the policy explicitly if you want the other behaviour; both remain
available under either scale.

Semantics. The first two differ between the scales, and the difference is not
cosmetic --- `E8M0` has no zero and reserves `0xFF`, `UE4M3` has a zero and
reserves `0x7F`:

  - An **all-zero** block gets scale code `0x00` and zero elements. For
    `E8M0` that code denotes the *minimum scale* `2^-127` (the element plane
    is what makes the block zero); for `UE4M3` it is a genuine **zero**,
    which is sound precisely because every element is zero too.
  - A block containing **any NaN or infinity** gets the NaN scale --- `0xFF`
    for `E8M0`, `0x7F` for `UE4M3` (`0xFF` would set the padding bit `UE4M3`
    requires to be zero). Its element bits are then don't-care, and
    `scaled_dequantize` yields NaN in every lane regardless of them.
  - Where the block maximum is nonzero but the scale would **underflow**, it
    clamps to the smallest scale that is not zero: `0x00` for `E8M0`, `0x01`
    for `UE4M3`. Clamping a `UE4M3` scale to `0x00` would set it to zero and
    erase a block that has a nonzero maximum.
  - Dequantizing a finite element under a finite scale **saturates** to
    ±`FP32` max rather than overflowing to infinity. An element that is
    itself Inf or NaN (`FP8E5M2` / `FP8E4M3` can be) keeps its own result.
  - Element narrowing inherits the element format's own overflow rule and the
    `--fp-compat` profile --- so an out-of-range value saturates for the
    all-finite formats (`FP4E2M1`, `FP6E2M3`, `FP6E3M2`) and becomes that
    format's NaN for `FP8E4M3`.

**Each element is rounded exactly once, from the true `vᵢ / X`, under both
scales** --- but for different reasons, and neither involves a division.

  - Under `E8M0` the reciprocal `1/X` is itself a scale code (`2^-(c-127)` is
    `2^((254-c)-127)`), so the scaling is one exact FP32 multiply and the
    element narrow is the only rounding.
  - Under `UE4M3` there is no such identity --- a mantissa-bearing scale has
    no exactly representable reciprocal, and substituting `vᵢ × fl(1/X)`
    changes the result on 4.76% of tie-aligned inputs. So the quantizer never
    forms the quotient at all: it compares `|vᵢ|` against `X × m` for each
    decision boundary `m` of the element grid, and picks the code the
    comparisons land in. **Every such product is exact in FP32** --- the
    scale carries 4 significand bits and a boundary at most 5, so the product
    needs at most 9 of FP32's 24 --- which makes the comparison a decision
    rather than an approximation, and the selected code correctly rounded by
    construction. The scale itself is chosen the same way, against constant
    thresholds. Ties resolve to even.

A consequence worth stating: the error bounds of §3.11.3 rest on
single-rounding, so they apply unchanged to `UE4M3` blocks.

The division-free ladder costs one comparison per element-grid boundary: 8
for `FP4E2M1` (NVFP4's element format), 32 for the `FP6` pair, and 127/124
for `FP8E4M3`/`FP8E5M2`. A `UE4M3`-scaled block with 8-bit elements is
therefore legal and correct but comparatively large; the sub-8-bit element
formats the MX line is actually built on are cheap.

Both conversions are combinational and must be the whole right-hand side of
an assignment. To index an element, bind the result first:

```arch
wire all: Vec<FP32, 32>;
comb
  blk = scaled_quantize<MXFP4, ceil_pow2, rne>(v);
  all = scaled_dequantize(blk);
  e   = all[3];
end comb
```

**3.11.2 `scaled_dot` --- the block dot product**

```arch
scaled_dot(a, b)      // two blocks of the SAME type -> FP32
```

The one operation OCP MX §6.2 defines normatively. Both operands must have the
same `ScaledVec` type; a dot across different element formats or block sizes
has no spec meaning and is a compile error. The result is `FP32` --- the spec
leaves accumulator precision implementation-defined and ARCH picks `FP32`.

The value is the spec's factored form:

> `X^A · X^B · Σᵢ (Pᵢ^A × Pᵢ^B)`

**Every element-pair product is exact**, so all rounding in a block dot happens
in the summation and none in the multiplies. This is not an approximation
argument: the widest element significand is `FP8E4M3`'s 4 bits, needing at most
8 of `FP32`'s 24, and the widest exponent span is `FP8E5M2`'s `2⁻³² … 2³¹·⁶`,
comfortably inside `FP32`'s normals. It is machine-checked exhaustively for all
five element formats (`fp_smt_proof::MX_DOT`), jointly with `arch_f32_mul`
returning that exact product.

**Accumulation order is defined, not left open.** `FP32` addition is not
associative, so an unstated order would be an unstated result. ARCH sums
**balanced pairwise**: each round adds adjacent values, a lone trailing value
passes through untouched, repeat until one remains. This is `⌈log₂ N⌉` deep
rather than `N` --- what a dot-product datapath synthesizes to anyway --- and
pairwise summation's error grows as `O(log N)` against a serial accumulator's
`O(N)`. A lone value is *carried*, never padded with a zero: adding `0.0` is
not a no-op in `FP32` (it turns `-0.0` into `+0.0`).

**The two scales are applied one at a time**, as `(Σ ⊗ X^A) ⊗ X^B`, not as a
pre-formed `X^A · X^B`. Under `E8M0` each scale is a power of two, so each
multiply is exact absent overflow --- but the two scales span `2⁻¹²⁷ … 2¹²⁷`,
so their *product* spans `2⁻²⁵⁴ … 2²⁵⁴` and can overflow to infinity or flush
to zero even when the final result is perfectly representable. Applying them
separately has a strictly wider exact domain.

Under `UE4M3` the same order is used, and the reason is stronger rather than
weaker: a `UE4M3` scale is not a power of two, so each scale multiply
**rounds**. Applying the scales separately means two roundings of a
correctly-rounded multiply each; pre-forming `X^A · X^B` would round that
product too and then round again, and the pre-formed product has the narrower
exact domain besides. The element-pair products stay exact either way --- that
argument is about the *elements*, which the scale does not touch.

A NaN scale on either operand makes the result NaN, which falls out of the
scale multiply rather than needing a rule. An all-zero block dots to `+0`, not
NaN, under both scales: `E8M0`'s minimum-scale path multiplies a zero sum by
the finite `2⁻¹²⁷`, and `UE4M3`'s zero scale multiplies a zero sum by zero.

**The per-tensor scale of NVFP4 is deliberately not part of the type.** NVFP4
pairs its per-block `UE4M3` scale with a second, per-*tensor* `FP32` scale. A
`ScaledVec` is one block, so carrying that value in the block type would
replicate a per-tensor quantity once per block. Apply it with an ordinary
`FP32` multiply on the result, or divide it out of the operand before
quantizing. There is no accuracy lost by keeping it outside: folding it into
the quantizer would mean comparing against `S × X × m`, and unlike `X × m`
that product is not exact for an arbitrary `S`, so the fused form would round
where the split form does not.

**3.11.3 Quantization error bounds**

Block quantization error is a per-element question once the shared scale `X`
is fixed, and it is scale-invariant: writing `u = v/X` (exact, since `X` is a
power of two), the round trip is `X · widen(narrow(u))` and the error in units
of `X` is `|narrow(u) − u|`. `assert<bound_err>` (§3.8) discharges that
directly, with the `assume` range on `u` encoding which binade the scale
policy put the block maximum in:

| policy | block maximum lands in |
|---|---|
| `floor_pow2` (OCP §6.3) | `[2^emax, 2^(emax+1))` |
| `ceil_pow2` (NVIDIA) | `(2^(emax−1), 2^emax]` |

where `emax` is the element format's top binade exponent. Machine-checked
bounds, in units of the block's shared scale — each is half the grid spacing
of the binade the policy lands in (`tests/fp_v1/MxQuantBound.arch`):

| element | `emax` | max finite | `ceil_pow2` | `floor_pow2` |
|---|---|---|---|---|
| `FP4E2M1` | 2 | 6.0 | 0.5 | 1.0 |
| `FP6E3M2` | 4 | 28.0 | 1.0 | 2.0 |
| `FP8E4M3` | 8 | 448.0 | 8.0 | 16.0 |

**Read the two columns carefully: they are the same error.** `ceil_pow2`'s
bound is half of `floor_pow2`'s in units of *its own* scale, but its scale is
twice as large, so both policies have the same worst-case rounding error in
real terms. Choosing `ceil_pow2` does not buy accuracy.

What actually separates them is **saturation**. `floor_pow2` normalizes the
block maximum into `[2^emax, 2^(emax+1))`, and the format's largest
representable value — `(2 − 2^−mant) · 2^emax` — sits strictly inside that
interval, so any element above it clamps. `ceil_pow2` lands one binade lower
and structurally cannot reach it. That is why saturation is routine under
`floor_pow2` rather than a corner case, and it is the real trade-off: the top
element codes go unused under `ceil_pow2` in exchange for never clamping.

The bound is only claimed where no element saturates; extending a
`floor_pow2` range across the saturation point makes it INCONCLUSIVE rather
than silently wrong (§3.8, in-range side condition).

**Not yet implemented:** `rtz` / `rna` rounding (they need their own element
rounders in each backend, with their own overflow rules --- arch#890) and
`stochastic` rounding (it needs an entropy source, which is a datapath
question rather than a rounding-mode one).

**3.12 Package-scope type aliases**

`type Name = TypeExpr;` may be declared inside a `package` body as well as a
module body. A package alias is published **file-wide**, exactly like a
package's structs and enums --- a package is a grouping, not a namespace ---
so a shared vocabulary of named types is written once instead of being
redeclared in every module that mentions one:

```arch
package MxFormats
  type MXFP4 = ScaledVec<FP4E2M1, 32, E8M0>;
end package MxFormats

module Consumer
  port a: in MXFP4;        // no redeclaration needed
end module Consumer
```

A later package alias may build on an earlier one. A module-scope alias that
reuses a package alias name is an **error**, not a silent shadow --- package
contents are global, so the collision is a genuine ambiguity, exactly as it
already is for a package struct.

**4. Modules**

A module is the fundamental unit of design in Arch. Every module follows the same four-section schema --- params, ports, body, optional verification. This regularity is intentional: an AI encountering any Arch construct can immediately orient itself using the same mental model.

**4.1 Declaration Schema**

+--------------------------------------------------------------------------------+
| *module_schema.arch*                                                           |
|                                                                                |
| // The universal Arch schema --- identical across every first-class construct: |
|                                                                                |
| //                                                                             |
|                                                                                |
| // keyword Name                                                                |
|                                                                                |
| // param NAME: const = value;       // untyped int — emits `parameter int`     |
|                                                                                |
| // param NAME: const = value where ConstExpr; // optional compile-time        |
| //                                  constraint — see §4.1a                     |
|                                                                                |
| // param NAME[hi:lo]: const = value; // width-qualified — emits `parameter [hi:lo]` |
|                                                                                |
| // param NAME: UInt<W> = value;     // logic-typed — emits `parameter [W-1:0]`  |
| // param NAME: SInt<W> = value;     // logic-typed signed — emits `parameter signed [W-1:0]` |
| // param NAME: FP32 = value;        // FP32-typed — emits `parameter [31:0]` with bit pattern |
| // param NAME: BF16 = value;        // BF16-typed — emits `parameter [15:0]` with bit pattern |
| // param NAME: Bool = value;        // Bool-typed — emits `parameter` (1-bit)   |
|                                                                                |
| // param NAME: type = SomeType;     // type alias — emits `parameter type`     |
|                                                                                |
| // param NAME: EnumName = EnumName::Variant; // enum-typed — emits `parameter EnumName` |
|                                                                                |
| // param NAME: Vec<T, N> = {a, b, c, ...}; // fixed-length array of consts;  |
| //                                  emits packed `parameter logic [N*W-1:0]`,  |
| //                                  `NAME[i]` reads as a packed part-select.   |
|                                                                                |
| // local param NAME: const = expr;  // derived — emits `localparam` (not overridable) |
| // local param NAME: FP32 = expr;   // FP32-typed derived — emits `localparam [31:0]` |
| // local param NAME: BF16 = expr;   // BF16-typed derived — emits `localparam [15:0]` |
|                                                                                |
| //                                                                             |
|                                                                                |
| // port name: dir Type; // section 2: ports                                   |
|                                                                                |
| //                                                                             |
|                                                                                |
| // \<construct-specific body\> // section 3: logic / structure                 |
|                                                                                |
| //                                                                             |
|                                                                                |
| // assert / cover / assume \...; // section 4: verification (optional)         |
|                                                                                |
| //                                                                             |
|                                                                                |
| // end keyword Name                                                            |
|                                                                                |
| **module** Adder                                                               |
|                                                                                |
| **param** T: **const** = 8;                                                |
|                                                                                |
| **port** clk: **in** Clock\<SysDomain\>;                                       |
|                                                                                |
| **port** rst: **in** Reset\<Sync\>;                                            |
|                                                                                |
| **port** a: **in** UInt\<T\>;                                              |
|                                                                                |
| **port** b: **in** UInt\<T\>;                                              |
|                                                                                |
| **port** sum: **out** UInt\<T+1\>;                                         |
|                                                                                |
| **comb**                                                                       |
|                                                                                |
| sum = a.zext\<T+1\>() + b.zext\<T+1\>();                               |
|                                                                                |
| **end** **comb**                                                               |
|                                                                                |
| **end** **module** Adder                                                       |
+--------------------------------------------------------------------------------+

**4.1a Compile-Time Parameter Constraints (`where`)**

A `const`-kind `param` declaration (plain or width-qualified) may carry an
optional `where` clause naming a compile-time Boolean predicate on that
param:

```
ParamDecl := 'param' IDENT ':' ParamKind '=' ConstExpr ('where' ConstExpr)? ';'
```

`where` is only legal on `const` / width-qualified `const` params — a `where`
clause on a `type`, `Vec<T,N>`, enum-typed, or logic-typed (`UInt<W>`/`SInt<W>`)
param is a compile error at parse time.

The constraint expression:

- Is evaluated at compile time using the same rules as param defaults —
  literals, earlier `const` params declared in the same block, and
  compile-time intrinsics such as `$clog2`.
- May reference the declared param itself (its own name resolves to its
  effective value at each check site — the default at the definition site,
  the concrete override at an instantiation site).
- Must type-check as `Bool`. A non-Bool result (e.g. an arithmetic
  expression) is a compile error at the definition site.

Two check sites enforce the constraint:

1. **Definition site.** After type-checking the construct, the compiler
   const-evaluates the constraint against the declared default. A violated
   default is a compile error naming the param, its default value, and the
   constraint source verbatim:
   ```
   error: default value SIZE=3 violates constraint: (SIZE & (SIZE - 1)) == 0
   ```
2. **Instantiation site.** At every `inst ... param NAME = VALUE;` override
   (including instances produced by `generate_for` elaboration and
   derived-param chains — a later param whose default expression reads an
   overridden earlier param, e.g. `param B: const = A * 2 where B <= 64;`,
   is re-evaluated with the effective value of `A`), the compiler
   const-evaluates the constraint with the concrete override in effect and
   reports a violation naming the param, its evaluated value, the
   instantiating `inst`, and the declaring construct:
   ```
   error: param `SIZE`=3 in inst `l1d` violates constraint declared on `Cache`: (SIZE & (SIZE - 1)) == 0
   ```
   There is no custom message-string syntax in v1 — the error always quotes
   the constraint expression verbatim rather than a user-supplied string.

**Separate compilation.** `arch build` emits the `where` clause verbatim in
the `.archi` interface file alongside the param's kind and default, so a
downstream compilation unit that only sees the `.archi` stub (no access to
the original `.arch` source) still enforces the constraint at its own
instantiation sites.

**Erased before codegen.** The constraint exists purely as a compile-time
check — for a design whose params satisfy every `where` clause, the emitted
SystemVerilog (`arch build`), SMT-LIB2 (`arch formal`), and sim C++ (`arch
sim`) are byte-identical to the same design with the `where` clauses removed.

`where` applies uniformly wherever a `const` param is legal: `module`,
`fsm`, `fifo`, `ram`, `arbiter`, `pipeline`, `bus`, and the other first-class
constructs that share the `ParamDecl` schema. For `bus` params, whose
overrides happen at port declarations rather than inst sites, the
instantiation-site check runs at every `port p: initiator/target
BusName<PARAM=value>;` override:

```
error: param `DATA_W`=48 on bus port `b` violates constraint declared on `MiniBus`: ...
```

Example, from the motivating case (cache sizing):

```arch
module Cache
  param SIZE:   const = 1024 where SIZE > 0 and (SIZE & (SIZE - 1)) == 0;
  param DATA_W: const = 32   where DATA_W == 8 or DATA_W == 16 or DATA_W == 32 or DATA_W == 64;
  param STAGES: const = 2    where STAGES >= 1 and STAGES <= 8;
  ...
end module Cache
```

`where` is complementary to `assert` (a runtime/formal property checked
during `arch sim` / `arch formal`) and to `generate if` (which routes
codegen around a condition but never rejects) — it is the compile-time,
always-on rejection of invalid parameter values, checked by `arch check`,
`arch build`, `arch sim`, and `arch formal` alike.

**4.2 Combinational vs Registered Blocks**

Arch has exactly two assignment forms. Mixing operators between them is a compile error.

  --------------------------------------------------------------------------------------------------------------------------
  **Block**           **Keyword**          **Operator**   **Hardware Meaning**
  ------------------- -------------------- -------------- ------------------------------------------------------------------
  **Combinational**   comb \... end comb   =              Continuous assignment; no flip-flop inferred.

  **Registered**      seq \... end seq            \<=            Clocked assignment; flip-flop inferred on the active clock edge. Reset is declared on each `reg` declaration, not on the `seq` block.
  --------------------------------------------------------------------------------------------------------------------------

+--------------------------------------------------------------------+
| *counter.arch*                                                     |
|                                                                    |
| **module** Counter                                                 |
|                                                                    |
| **param** T: **const** = 8;                                    |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| **port** en: **in** Bool;                                          |
|                                                                    |
| **port** count: **out** UInt\<T\>;                             |
|                                                                    |
| **reg** count_r: UInt\<T\> **reset** rst=\>0;                  |
|                                                                    |
| **always** **on** clk rising                                       |
|                                                                    |
| **if** en                                                          |
|                                                                    |
| count_r \<= count_r + 1;                                           |
|                                                                    |
| **end** **if**                                                     |
|                                                                    |
| **end** **always**                                                 |
|                                                                    |
| **comb**                                                           |
|                                                                    |
| count = count_r;                                                   |
|                                                                    |
| **end** **comb**                                                   |
|                                                                    |
| **end** **module** Counter                                         |
+--------------------------------------------------------------------+

> *⚑ The clock is named in `seq on clk rising`; reset is declared per register (`reset rst => 0 sync high` or `reset none`). The `reset SIGNAL=>VALUE` syntax requires an explicit reset value after the signal name. `init` is optional and only sets the SV declaration initializer (`logic x = VALUE;`). The compiler auto-generates the `if (rst)` guard and propagates domain membership automatically through all downstream logic in the module.*

**Default Clock for seq Blocks**

When a module or FSM has only one clock, the `seq on clk rising/falling` header can be factored out into a default declaration:

```
default seq on clk rising;
```

This sets the default clock and edge for all `seq` blocks in the construct. With this default in place, `seq` blocks no longer need the `on clk rising` clause:

```
module Counter
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port count: out pipe_reg<UInt<8>, 1> reset rst => 0;

  default seq on clk rising;

  seq
    count@1 <= (count +% 1);
  end seq
end module Counter
```

With a `default seq` declaration, seq blocks still use the ordinary `seq ... end seq` delimiters; the default only removes the repeated `on clk rising/falling` header.

Combinational blocks use the ordinary `comb ... end comb` delimiters, even for a single assignment:

```
comb
  y = a & b;
end comb
```

The block body may contain assignments, `if/else`, or `for` loops.

**4.2.1 Conditional Statements: if / elsif / else**

A statement condition is followed directly by its body: **no `then` keyword** after `if` or `elsif`. Use `elsif` for a chained branch and close the chain with `end if`.

```text
if <condition> <statements>
{ elsif <condition> <statements> }
[ else <statements> ]
end if
```

Here `{ ... }` means zero or more repetitions and `[ ... ]` means optional syntax; these brackets are grammar notation, not source code.

An `if` is a statement, not an expression. For a conditional value, use `<condition> ? <true_expression> : <false_expression>`, for example `let selected: UInt<8> = sel ? a : b;`. Do not write `let selected: UInt<8> = if sel then a else b;`.


Arch uses `elsif` (one word) for chained conditionals, not `else if` (two words). In a brace-free language, `else if` is ambiguous — does `else` start a new body block, or does `else if` chain? The `elsif` keyword resolves this unambiguously:

```
if condition_a
  r <= val_a;
elsif condition_b
  r <= val_b;
elsif condition_c
  r <= val_c;
else
  r <= val_default;
end if
```

The same syntax applies in both `seq` and `comb` blocks. A chain begins with `if`, continues with zero or more `elsif` branches, optionally ends with `else`, and is always closed by a single `end if`. The compiler emits standard SystemVerilog `if / else if / else` from this syntax.

**4.2.1a For Loops in comb and seq Blocks**

A `for` loop iterates over an inclusive integer range inside a `comb` or `seq` block. The syntax is:

```
for VAR in START..END
  // body — VAR is an integer variable usable as an index
end for
```

The range `START..END` is inclusive (both endpoints are visited). The compiler emits a SystemVerilog `for` loop:

```systemverilog
for (int VAR = START; VAR <= END; VAR++) begin
  // body
end
```

Example in a `comb` block:

```
comb
  for i in 0..7
    out[i] = data[7 - i];
  end for
end comb
```

Example in a `seq` block:

```
seq on clk rising
  for i in 0..3
    shift_r[i] <= shift_r[i + 1];
  end for
  shift_r[3] <= data_in;
end seq
```

> *⚑ This `for` construct is a runtime loop emitted as a SV `for` statement. It differs from `generate for`, which is a compile-time unrolling that creates distinct ports and instances.*

**4.2.1b For Loops with Value Lists**

A `for` loop may also iterate over an explicit value list enclosed in braces. The syntax is:

```
for VAR in {val1, val2, val3}
  // body — VAR takes each value in turn
end for
```

The compiler unrolls the loop at compile time, emitting one copy of the body per value. This is useful when the iteration values are non-contiguous or follow no simple range pattern.

Example in a `comb` block:

```
comb
  for i in {0, 3, 7, 15}
    mask[i] = true;
  end for
end comb
```

The compiler emits one assignment per value:

```systemverilog
mask[0] = 1'b1;
mask[3] = 1'b1;
mask[7] = 1'b1;
mask[15] = 1'b1;
```

> *⚑ Value-list `for` is compile-time unrolled (like `generate for`), not a runtime SV `for` loop. Use range-based `for i in 0..N` for runtime loops.*

**4.2.1c The `inside` Set Membership Operator**

The `inside` operator tests whether an expression matches any value or falls within any range in a set. It returns `Bool`.

```
expr inside {val1, val2, lo..hi}
```

`inside` has relational precedence: arithmetic and shifts bind before the membership test. For example, `a + b inside {3}` means `(a + b) inside {3}` and tests whether the sum is three. Use parentheses to make this grouping explicit:

```
let sum_is_three: Bool = (a + b) inside {3};
```

Individual values and inclusive ranges (`lo..hi`) may be freely mixed inside the braces. The compiler emits the SystemVerilog `inside` operator directly:

```systemverilog
expr inside {val1, val2, [lo:hi]}
```

Example:

```
let is_special: Bool = opcode inside {3, 7, 16..31};
```

Emits:

```systemverilog
assign is_special = opcode inside {3, 7, [16:31]};
```

The `inside` expression can be used anywhere a `Bool` expression is valid — in `if` conditions, ternary operands, `comb` assignments, `transition when` guards, etc.

**4.2.1d The `unique` Modifier for `if` and `match`**

The `unique` keyword may be prepended to any `if` or `match` statement to assert to the synthesis tool that all conditions are mutually exclusive. The compiler passes the `unique` qualifier directly to SystemVerilog, enabling parallel mux inference instead of priority encoding.

```
unique if sel == 0
  y = a;
else
  y = b;
end if
```

```
unique match opcode
  0 => result <= a;
  1 => result <= b;
  _ => result <= 0;
end match
```

The emitted SystemVerilog uses `unique if (...)` and `unique case (...)` respectively. Use `unique` when you know the conditions cannot overlap and want the synthesis tool to optimize accordingly. Omit it when conditions may overlap and priority resolution is required.

Because `match` arms resolve by priority, a `_` wildcard must be the final arm (§3.4). This holds for `unique match` as well: a non-final `_` would overlap every following arm, contradicting the mutual exclusivity that `unique` asserts.

**4.2.2 Bit Concatenation and Replication**

Arch uses standard SystemVerilog syntax for bit concatenation and replication:

```
let word: UInt<16> = {high_byte, low_byte};       // concatenation (MSB first)
let sign_ext: UInt<8> = {8{sign_bit}};            // replication
let sext32: UInt<32> = {{24{sign_bit}}, byte_val}; // replication inside concat
```

`{a, b, c}` concatenates operands MSB-first, producing a `UInt` whose width is the sum of all operand widths. `{N{expr}}` replicates `expr` N times. Replication may be nested inside concatenation.

**4.2.3 Signal Declarations: let, wire, and reg**

Arch has three kinds of module-scope signal declarations. Each has a distinct syntax, assignment location, and SV equivalent.

| Construct | Syntax | Assigned in | SV equivalent |
|-----------|--------|-------------|---------------|
| `let` (declare) | `let x: T = expr;` | declaration — type required | `logic [W-1:0] x; assign x = expr;` |
| `let` (assign) | `let x = expr;` | declaration — x must already exist as output port or wire | `assign x = expr;` (no new declaration) |
| `wire` | `wire x: T;` | `comb` block (`=`) | `logic [W-1:0] x;` (driven in `assign`/`always_comb`) |
| `reg` | `reg x: T [init V] [reset R=>V];` | `seq` block (`<=`) | `logic [W-1:0] x = V;` (driven in `always_ff`) |

Signal `let` bindings belong at module or FSM scope, outside `comb`, `seq`, and state bodies. They define continuous combinational expressions, not procedural temporary variables. For a conditional intermediate value, declare a `wire` at scope level and assign it with `=` inside `comb`; for stored state, declare a `reg` at scope level and assign it with `<=` inside `seq`. Function-local `let` declarations are a separate supported case.

**`let`** has two forms:

- `let x: T = expr;` — declares a new combinational wire `x` of type `T`, fixed to `expr`. Emits `logic [W-1:0] x; assign x = expr;` in SV. Type annotation is required when declaring.
- `let x = expr;` — assigns to an **already-declared** output port or wire named `x`. No new signal is created; the type is taken from the existing declaration. Emits `assign x = expr;`. This replaces the old one-liner `comb x = expr;` form. Errors if `x` is not in scope, is an input port, or is a `reg` (use `seq` for those).

**`wire`** declares an explicitly-typed combinational net with no initializer. It must be driven by a `let x = expr;` assignment or inside a `comb ... end comb` block. Use `wire` when the value is conditionally assigned (`if/elsif/else`) — `let x: T = expr;` only supports a single fixed expression. The type checker enforces that only `wire` declarations and output ports are valid comb targets — assigning to a `reg` in `comb` is a compile error.

**`reg`** declares a flip-flop. It must be assigned inside a `seq` block using `<=`. Reset polarity and mode are declared per register. The syntax is `reg x: T [init VALUE] [reset SIGNAL=>VALUE];` where `init` is optional (sets only the SV declaration initializer `logic x = VALUE;`) and `reset SIGNAL=>VALUE` specifies both the reset signal and the value to load on reset. Use `reset none` for registers that should not be reset. A `reg default:` declaration sets the default init and reset for all subsequent registers in scope: `reg default: [init VALUE] reset SIGNAL=>VALUE;`.

For `Vec<T, N>` registers, the scalar reset value is broadcast to all N elements (matching SV semantics).

**`port reg`** *(deprecated — prefer `port X: out pipe_reg<T, 1>`)*. Declares an output port that is also a register. The syntax is `port reg name: out T [init V] [reset R=>V];`. It can only be used on output ports (`in` direction is a compile error). The port is assigned with `<=` inside a `seq` block. Still accepted by the compiler and emits byte-identical SV to `pipe_reg<T, 1>`, but using `port reg` now triggers a deprecation warning at `arch check` time. Suppress the warning for migration windows with `ARCH_NO_DEPRECATIONS=1`. The replacement form makes latency visible in the port signature; see §18a below for the full rationale.

**`pipe_reg<T, N>` port type** — the preferred spelling for a registered output port, with latency `N` visible in the port signature. This is the recommended replacement for `port reg`; `port reg` remains accepted and is exactly equivalent to `port q: out pipe_reg<T, 1>`.

```
port q: out pipe_reg<UInt<8>, 1> reset rst => 0;    // 1-cycle registered output (same as `port reg q: out UInt<8>`)
port q: out pipe_reg<UInt<8>, 3> reset rst => 0;    // 3-cycle output pipe (cascade of 3 flops)
port q: out pipe_reg<UInt<8>, 2> init 0;            // 2-cycle pipe with init (no reset)
```

The `N` parameter is a compile-time integer literal (≥ 1). `pipe_reg<T, 0>` is a compile error — use the plain `port q: out T;` form for a combinational output.

**Assignment uses the `@N` operator** to make latency visible at every write site. The assignment `q@N <= Y` reads as "Y will appear at q's output N cycles from now," and `N` must equal the port's declared depth:

```
port q: out pipe_reg<UInt<8>, 3> reset rst => 0;
seq on clk rising
  q@3 <= next_q;      // next_q reaches q in 3 cycles
end seq
```

For N = 1, the bare assignment form `q <= Y` is also accepted (same flop count as `port reg`). For N > 1, only `q@N <= Y` is valid — bare `q <= Y` is a compile error (*"assignment to pipe_reg port `q` is ambiguous — write `q@N <= ...` to state the latency"*).

**Reading** a `pipe_reg` port or module-scope `pipe_reg` decl on the RHS supports tap-line indexing: `q@K` reads the value at K cycles of delay from the input. For `pipe_reg q: src stages N`:

| Read | Value |
|---|---|
| `q@0` | `src` (raw input, no flop) |
| `q@1` | after 1 flop |
| `q@K` (1 ≤ K < N) | after K flops |
| `q@N` | after N flops = same as bare `q` (final output) |
| bare `q` | final output (= `q@N`) |

`q@K` for K > N is a compile error (`q@N+1 exceeds pipe_reg depth N`). `name@K` on a non-pipe_reg signal is rejected with the legacy "only `@0` is allowed" message. The classic 4-tap FIR pattern collapses from three separate delay regs to one declaration:

```
pipe_reg sample_pipe: input_sample stages 3;

comb
  prod0 = sample_pipe@0 * coeff0;   // input_sample
  prod1 = sample_pipe@1 * coeff1;   // 1-cycle-delayed
  prod2 = sample_pipe@2 * coeff2;   // 2-cycle-delayed
  prod3 = sample_pipe@3 * coeff3;   // 3-cycle-delayed = bare sample_pipe
end comb
```

**Uniform reset / init across stages.** A single `reset R => V` or `init V` clause applies to every flop in the chain. When `rst` asserts, all N stages simultaneously drop to the reset value; one cycle after deassert, a new write to `q@N` begins propagating. This matches today's module-scope `pipe_reg` semantics.

**Lowering**. For N = 1, the SV output is byte-identical to `port reg`: a single `always_ff` with one assignment. For N > 1, the compiler synthesizes `N - 1` intermediate registers named `q_stg1` ... `q_stg{N-1}` and emits a cascade inside one `always_ff` block, with the reset branch covering every stage.

**Module-scope `pipe_reg NAME: SRC stages N;` takes its reset from the construct's reset port.** The statement form carries no reset clause of its own, so the compiler resets all N stages to `0` off the enclosing construct's `Reset<Kind, Level>` port — honoring both halves of that type, exactly as an ordinary `reg` with `reset R => 0` would. An `Async` port puts the reset edge in the sensitivity list (`always_ff @(posedge clk or negedge rst_ni)` for `Low`, `or posedge rst` for `High`); a `Sync` port keeps a clock-only sensitivity list. A construct with no reset port emits no reset branch at all.

*Why `pipe_reg<T, N>`* — registered outputs have tripped LLM agents because the keyword `port reg` places the latency information *outside* the signature. With `pipe_reg<T, N>`, every reader of the port list sees the depth in the type; every writer sees it in the `@N` at the assignment. This eliminates a common off-by-one class of testbench bugs.

**`guard` clause** — `reg NAME: T guard VALID_SIG [init V] [reset R=>V];` declares that the register is intentionally uninitialized as long as `VALID_SIG` is low. This is the canonical valid-data pattern: a wide data register stays reset-free (saving area and power) while a companion valid flag gates consumers. The `guard` clause goes right after the type, before any `init` or `reset` clause. `VALID_SIG` must be a single identifier — for multi-signal predicates, combine them via a `let` binding first. `port reg` supports the same clause.

```
reg  axi_rdata: UInt<512> guard axi_rvalid;        // no reset — intentional
reg  axi_rvalid: Bool reset rst => false;
port reg dout:  out UInt<32> guard dout_valid;     // port form
```

The clause has three observable effects:

1. **Documents intent** in the source — the reader sees immediately that `axi_rdata` is valid-gated.
2. **Silences spurious `--check-uninit` warnings** at the consumer read site — a plain `reset none` reg reads as "WARNING: read of uninitialized reg 'axi_rdata'", but a guarded reg does not, since consumers are expected to qualify the read with `if axi_rvalid`.
3. **Catches the producer bug** at simulation runtime — if the guard asserts (`axi_rvalid == true`) but the data reg was never written, `--check-uninit` emits a warning. This is the bug the annotation is specifically designed to find: the valid flag goes live but the data bus still carries an uninitialized value.

```
module Mux2
  port sel: in Bool;
  port a:   in UInt<8>;
  port b:   in UInt<8>;
  port y:   out UInt<8>;

  wire result: UInt<8>;   // declared here, driven in comb below

  comb
    if sel
      result = a;
    else
      result = b;
    end if
    y = result;
  end comb
end module Mux2
```

> *⚑ The type checker enforces: `reg` cannot be a `comb` target (error: "cannot assign to register `x` in a comb block; use `<=` inside a seq block"). Only `wire` declarations and output ports are valid comb targets.*

**`multicycle` reg annotation (implemented in Phase A; sim valid-tracking deferred to Phase B)** — `reg result: UInt<32> multicycle 3 reset rst => 0;` declares that the combinational path feeding this register has a multi-cycle timing budget. Unlike `pipe_reg` (which inserts N physical flip-flop stages), a `multicycle` register remains a single flop — no extra area or power. The compiler emits an SDC constraint (`set_multicycle_path N -to result`) and can statically verify that consumers only sample the value at the correct rate. This is useful for slow-settling operations (multipliers, dividers, complex ALU) where the path does not affect end-to-end throughput.

The Counter example from §4.2 can be simplified using a `pipe_reg<T, 1>` output port:

```
module Counter
  param T: const = 8;
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port en: in Bool;
  port count: out pipe_reg<UInt<T>, 1> reset rst => 0;

  seq on clk rising
    if en
      count@1 <= (count +% 1);
    end if
  end seq
end module Counter
```

> *⚑ `pipe_reg<T, 1>` eliminates the intermediate `reg count_r` and the `comb count = count_r; end comb` wiring block while keeping the one-cycle latency visible in the port type and write site. This is the preferred style when the output port is a straightforward registered value.*

**Timing implication of `pipe_reg` vs plain `port` outputs:**

| Output style | Declaration | Driven in | SV codegen | Output latency |
|---|---|---|---|---|
| **Registered** | `port o: out pipe_reg<T, 1> reset ...` | `seq` block (`o@1 <= ...`) | `always_ff: o <= f(state)` | 1-cycle lag — output reflects state from the **previous** clock edge |
| **Combinational** | `port o: out T` | `comb` block (`=`) or `let o = expr;` | `assign o = f(state)` or `always_comb` | 0-cycle — output reflects **current** state immediately |

For FSM outputs that must change in the **same cycle** as a state transition (e.g., when a testbench model updates state and outputs simultaneously), use a plain `port` with `comb` assignment:

```
port o_active: out Bool;

comb
  o_active = (state_ff == 3);  // combinational: changes same cycle as state_ff
end comb
```

For FSM outputs that should be **registered** (glitch-free, timing-clean, but 1-cycle delayed):

```
port o_active: out pipe_reg<Bool, 1> reset rst => false;

seq on clk rising
  o_active@1 <= (state_ff == 3);  // registered: reflects state_ff from previous edge
end seq
```

> *⚑ Choose carefully: `pipe_reg<T, 1>` adds a pipeline stage to the output path. If a testbench or downstream module expects zero-latency output response to state changes, use combinational `port` + `comb` instead.*

**`multicycle` reg annotation (implemented in Phase A; sim valid-tracking deferred to Phase B)** — `reg result: UInt<32> multicycle 3 reset rst => 0;` declares that the combinational path feeding this register has a multi-cycle timing budget. Unlike `pipe_reg` (which inserts N physical flip-flop stages), a `multicycle` register remains a single flop — no extra area or power. The compiler auto-detects all input signals feeding the register by walking the assignment expression tree. Three modes of enforcement: (1) **Simulation** (`--check-uninit`): hidden valid tracking with input change detection and latency counter; reads before the counter expires return poison/X. (Phase B; not yet implemented.) (2) **Synthesis**: SDC constraint generation — `arch build` writes a companion `<output>.sdc` file containing one `set_multicycle_path N -setup -to [get_cells {*reg_reg*}]` and one `set_multicycle_path N-1 -hold -to [get_cells {*reg_reg*}]` per annotation. The `*`-prefixed glob is portable across flat and hierarchical synthesis netlists and across the major STA tools (OpenSTA, DC, Genus, Vivado, Quartus). (Phase A; landed.) (3) **Formal**: optional `assert property` to verify the multicycle timing assumption holds. (Phase C; not yet implemented.)

**4.2.4 Width-Qualified Parameters**

An untyped `param NAME: const = value` emits `parameter int NAME = value` in SystemVerilog (32-bit signed). When a parameter is compared or assigned against a specific-width signal, this width mismatch produces Verilator `WIDTHEXPAND` warnings. Use the bracket form to declare the parameter's bit width explicitly:

```
param H_ACTIVE[9:0]: const = 640;   // emits: parameter [9:0] H_ACTIVE = 640
param H_FRONT[9:0]:  const = 16;    // emits: parameter [9:0] H_FRONT  = 16
```

The compiler validates that the default value fits within the declared range. Comparisons with `UInt<10>` signals are now width-matched and Verilator-clean.

**4.3 Module Instantiation**

+--------------------------------------------------------------------+
| *instantiation.arch*                                               |
|                                                                    |
| **module** Top                                                     |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| **port** a: **in** UInt\<8\>;                                      |
|                                                                    |
| **port** b: **in** UInt\<8\>;                                      |
|                                                                    |
| **port** **out**: **out** UInt\<9\>;                               |
|                                                                    |
| **inst** add: Adder                                                |
|                                                                    |
| **param** T = 8;                                               |
|                                                                    |
| **clk \<- clk;                                           |
|                                                                    |
| **rst \<- rst;                                           |
|                                                                    |
| **a \<- a;                                               |
|                                                                    |
| **b \<- b;                                               |
|                                                                    |
| **sum -\> **out**;                                       |
|                                                                    |
| **end** **inst** add                                               |
|                                                                    |
| **end** **module** Top                                             |
+--------------------------------------------------------------------+

> ◈ port \<- signal drives an input. port -\> signal reads an output. The arrow direction always shows which way data flows --- a property that makes the design readable to both humans and AI without any context lookup.
>
> ◈ **Connection types.** A connection is checked like an assignment: the signal's type must equal the port's, evaluated with the inst's `param` overrides. There is no implicit extension or truncation, so a `UInt<4>` into a `UInt<8>` port is an error; write `d <- x.zext<8>();`. Signedness and `Vec` length must match too. A `Reset` port also keeps its kind and polarity: a `Reset<Async, Low>` signal into a `Reset<Sync, High>` port is an error, since it would silently invert the reset. If the re-type is intended, state it: `rst <- rst_n as Reset<Sync, High>;`. These are the same rules `auto;` applies, with one exception: **clock domains**. Connecting a clock of another domain rebinds the instance's domain and is legal (see "Clock domain rebind is not a crossing"). An unsized integer literal (`total <- 1;`) takes the port's width, as in any other context-typed position. Only definite mismatches are reported. When either side's width stays param-dependent and cannot be evaluated at the inst site, the check stays silent.
>
> ◈ **Instantiation graph is acyclic.** Module and pipeline instantiation graphs must be strictly acyclic (a directed acyclic graph). Recursive instantiation — whether direct self-instantiation or mutual recursion across multiple modules or pipeline stages — is rejected by the compiler during elaboration.
>
> ◈ **Port group member syntax.** For constructs with named port groups (e.g. `regfile` with `ports[N] read`), connections use dot notation: `write.en <- wr_en;` (flattened to `write_en`). For indexed port groups, use bracket-dot notation: `read[0].addr <- sel;` (flattened to `read0_addr`). The index must be an integer literal. Both forms are resolved at parse time --- the rest of the compiler sees only the flattened name.
>
> ◈ **`auto;` --- auto-connect by name.** A single `auto;` line inside an `inst` body connects every child port that the explicit connections left unconnected to the **identically-named** signal in the enclosing scope. Explicit connections always win, wherever they appear relative to the directive:
>
> ```
> inst alu0: Alu
>   a <- Decode.rs1_fwd;    // explicit where the names differ
>   b <- Decode.rs2_val;
>   auto;                   // clk <- clk, rst <- rst, en <- en, result -> result, ...
> end inst alu0
> ```
>
> `auto;` is a **front-end desugar**: elaboration rewrites it into ordinary connections before every later pass, so emitted SystemVerilog, simulation, and formal output are byte-identical to the hand-written connection list. Run `arch check --explain-auto` (also on `build` / `sim` / `formal`) to print exactly what each directive expanded to.
>
> **What it fills:** ordinary ports (including `Clock`, `Reset`, `Vec`, struct and enum types), whole `bus` ports (`initiator` / `target`, including `Vec<Bus, N>`), and `ports[N]` groups by their flattened names (`read0_addr`, and `write_en` for a literal count-1 group).
>
> **In scope** are the enclosing construct's ports, its `reg` / `wire` / `let` / `pipe_reg` declarations, the flattened fields of its bus ports and bus wires, and the targets of *explicit* inst output connections. Names created by another inst's `auto;` are deliberately **not** in scope, so expansion never depends on inst order.
>
> **Both safety invariants are preserved, not weakened.** A port with no identically-named signal in scope is a compile error (*"auto-connect: no signal \`a\` in scope for input port \`a\` of \`Alu\` in inst \`u0\`"*) --- `auto;` never leaves a port dangling, and never silently declares a new net. And before each fill the port type is compared against the declared signal type: a definite mismatch --- differing width, signedness, `Vec` length, reset kind or polarity, clock domain, or named type --- is an error naming both sides, with the `rst <- rst as Reset<Async, Low>` override suggested for the reset case. The comparison is deliberately conservative: when a width stays param-dependent, or the name comes from an inst-output wire with no declaration, `auto;` defers to the ordinary connection checks rather than inventing a type rule.
>
> `auto` is a **contextual** keyword recognized only as a complete `auto;` statement inside an inst body --- it remains a legal identifier everywhere else, so a port genuinely named `auto` still connects as `auto <- en;`. Two `auto;` lines in one inst body, or an `auto;` inside an inst-body `for` loop, are compile errors.
>
> ◈ **Whole-bus connections.** When an inst's bus port connects to a parent bus port (or wire), a single connection expands to all signals in the bus definition: `axi_rd -> m_axi_mm2s;` expands to `axi_rd_ar_valid -> m_axi_mm2s_ar_valid`, etc. Signal directions are derived from the bus definition and the port's perspective (`initiator` or `target`). This works for both `module` and `fsm` constructs.
>
> ◈ **Prototype TLM connect sugar.** For early design-phase TLM binding, a module may write `connect cpu.mem -> ram.mem;` after both instances are declared. The left endpoint must be an instantiated `initiator` bus port and each right endpoint an instantiated `target` bus port of the same bus type. Elaboration creates private bus wires and appends ordinary whole-bus inst connections, so generated SV remains the same flattened req/rsp signal protocol. `connect` is legal at module scope and inside `generate_for` / `generate_if`; generated suffix names are expanded first (`connect src_i.m -> dst_i.s;` becomes independent `src_0.m -> dst_0.s`, `src_1.m -> dst_1.s`, ... links). Blocking TLM buses also support one-initiator-to-many-target address decode by repeating ordinary connect statements and overriding each target instance's address-map params:
>
> ```
> inst ram0: MemTarget
>   param SLAVE_START_ADDR = 32'h0000_0000;
>   param SLAVE_END_ADDR = 32'h7fff_ffff;
> end inst ram0
>
> inst ram1: MemTarget
>   param SLAVE_START_ADDR = 32'h8000_0000;
>   param SLAVE_END_ADDR = 32'hffff_ffff;
> end inst ram1
>
> connect cpu.mem -> ram0.mem;
> connect cpu.mem -> ram1.mem;
> ```
>
> Repeated connects from one initiator endpoint decode the TLM method argument named `addr`, which must be present on every effective method exposed by the initiator bus port. The enclosing module must have exactly one `Clock` port and one `Reset` port; elaboration uses them for the generated response-route registers. The `SLAVE_START_ADDR` / `SLAVE_END_ADDR` overrides must be literal ranges that cover the full decode width. A target endpoint may be a method-subset subtype of the initiator endpoint when the subtype is expressed with bus params, for example a `Mem<WRITE=0>` read-only target on a full `Mem` interconnect. The router forwards each method only to targets that implement it; if a request decodes to a target range that lacks that method, the router accepts the request and synthesizes a response locally. Scalar missing-method responses are zero/false; struct responses are zero-filled except for a field named `resp`, which is set to `1`. Tagged `out_of_order` routing is deferred; use an explicit router module for OOO, arbitration, or custom routing policy.
>
> ◈ **Indexed bus port expressions.** Generated bus port arrays (via `generate for i in 0..N / port m_axi_i: initiator Bus`) can be referenced in comb/seq blocks using bracket-dot syntax: `m_axi[0].ar_valid = true;` flattens to `m_axi_0_ar_valid`. The index must be an integer literal.
>
> ◈ **Hierarchical instance references are forbidden.** Expressions like `inst_name.port_name` (e.g. `add.sum`) are a compile error. To read an instance output, use `port -> wire_name` inside the `inst` block and reference `wire_name` in the enclosing scope. Error message: *"hierarchical reference \`u.y\` is not allowed; use \`y -> wire_name\` in the inst block instead."*
>
> ◈ **Port connection completeness.** Every input port of an instantiated construct must appear in the connection list --- a missing input port is a compile error. Unconnected output ports produce a warning (discarding an output is sometimes intentional). Clock and Reset ports are exempt from this check.
>
> ◈ **SV codegen notes.** The SystemVerilog backend applies the following transformations for correctness across simulators and lint tools: (1) signed casts emit `$signed(x)` (not `logic signed [N-1:0]'(x)`) for Verilator compatibility; (2) right-shift `>>` on an `SInt` operand emits arithmetic shift `>>>` (correct SRA behavior); (3) `.zext<N>()` emits `N'($unsigned(x))` to prevent context-dependent width expansion; (4) `.resize<N>()` emits `N'($unsigned(x))` for unsigned/Bool base types and `N'($signed(x))` for signed base types — SV handles both widening (padding) and narrowing (truncation) via the size cast; (5) width literals are constant-folded into ranges: `UInt<8>` emits `logic [7:0]` (not `logic [8-1:0]`), while parameter-dependent widths like `UInt<XLEN>` emit `logic [XLEN-1:0]` and are preserved symbolically — Yosys and Verilator both accept both forms, but the folded form avoids expression evaluation during elaboration.

> ◈ **Sim codegen notes.** The C++ simulation backend applies the following fixes for correctness: (1) `.sext<N>()` properly replicates the MSB of the source value into all upper bits of the result — previously it was treated identically to `.zext<N>()` (plain C++ cast, no sign extension); the correct formula is `((val & ((1<<src)-1)) ^ (1<<(src-1))) - (1<<(src-1))` where `src` is the source width; (2) bit-slice `expr[Hi:Lo]` correctly computes the inferred width as `Hi-Lo+1` for subsequent operations.

**5. Clock Domains and CDC Safety**

Every Clock signal in Arch carries a domain tag as part of its type. The compiler tracks which domain every signal belongs to. Crossing domain boundaries without a `synchronizer` (§8.3) or an async `fifo` (§8.2) is a compile-time error --- never a simulation-time surprise.

**5.1 Declaring Domains**

**Built-in domain: `SysDomain`.** The domain `SysDomain` is always available without an explicit declaration. It is the conventional default clock domain. You may still declare `domain SysDomain freq_mhz: 200 end domain SysDomain` to set a specific frequency, but the domain name itself is pre-registered and can be used in `Clock<SysDomain>` without any domain block.

**Domain name resolution.**

- **Built-in.** `SysDomain` is visible in every source file. Declaring it, at the top level or inside a `package`, only supplies attributes such as `freq_mhz`, which replace the built-in defaults. A declaration never makes `SysDomain` less visible: it needs no `use`, even when the declaring package is not imported.
- **Declared.** A top-level `domain` is visible file-wide. A domain declared inside a `package` follows package visibility (§29.2): it is visible in the file that declares the package and in files that `use` it. In any other file it is an error (*"undefined name"*).
- **Re-declaration.** A domain may be declared more than once (multi-file projects commonly repeat one). The declarations merge: a declared `freq_mhz` fills in one an earlier declaration omitted. Two *different* `freq_mhz` values for the same domain are an error (*"conflicting `freq_mhz` for domain ..."*), never a silent first-wins.
- **Implicit.** A `Clock<D>` naming a domain that is declared nowhere is accepted as an *implicit domain* with no attributes. It still takes full part in clock-domain tracking and CDC checking. It just has no `freq_mhz`, so for example the multi-clock simulation `tick()` driver, which needs every clock's frequency, is not generated.

+-------------------------------------------------------------------------------+
| *domains.arch*                                                                |
|                                                                               |
| // Domains are declared at the top level --- before any module that uses them |
|                                                                               |
| **domain** SysDomain                                                          |
|                                                                               |
| freq_mhz: 200                                                                |
|                                                                               |
| **end** **domain** SysDomain                                                  |
|                                                                               |
| **domain** UsbDomain                                                          |
|                                                                               |
| freq_mhz: 48                                                                 |
|                                                                               |
| **end** **domain** UsbDomain                                                  |
|                                                                               |
| **domain** PcieDomain                                                         |
|                                                                               |
| freq_mhz: 250                                                                |
|                                                                               |
| **end** **domain** PcieDomain                                                 |
+-------------------------------------------------------------------------------+

**5.2 Clock Domain Crossing**

+---------------------------------------------------------------------------+
| *cdc.arch*                                                                |
|                                                                           |
| **module** UsbBridge                                                      |
|                                                                           |
| **port** sys_clk: **in** Clock\<SysDomain\>;                              |
|                                                                           |
| **port** usb_clk: **in** Clock\<UsbDomain\>;                              |
|                                                                           |
| **port** rst: **in** Reset\<Async\>;                                      |
|                                                                           |
| **port** sys_data: **in** UInt\<32\>;                                     |
|                                                                           |
| **port** usb_data: **out** UInt\<32\>;                                    |
|                                                                           |
| // ✗ COMPILE ERROR --- signal crosses domains without a declared crossing |
|                                                                           |
| // comb                                                                   |
|                                                                           |
| // usb_data = sys_data;                                                   |
|                                                                           |
| // end comb                                                               |
|                                                                           |
| // ✓ Explicit CDC --- a synchronizer instance is the declared crossing    |
|                                                                           |
| // SysToUsbSync: synchronizer kind ff, src_clk Clock<SysDomain>,          |
| //               dst_clk Clock<UsbDomain> (declared as in §8.3.2)         |
|                                                                           |
| **inst** sys_to_usb: SysToUsbSync                                         |
|                                                                           |
| src_clk \<- sys_clk; dst_clk \<- usb_clk;                                 |
|                                                                           |
| data_in \<- sys_data; data_out -\> usb_data;                              |
|                                                                           |
| **end** **inst** sys_to_usb                                               |
|                                                                           |
| **end** **module** UsbBridge                                              |
+---------------------------------------------------------------------------+

> *⚑ The shipped crossing mechanisms are the first-class `synchronizer` construct (§8.3; kinds `ff`, `gray`, `handshake`, `reset`, `pulse`) and the dual-clock `fifo` (§8.2). A direct cross-domain assignment is a compile error whose message names both. Engineers choose the kind; the structure of the crossing is generated by the compiler, not written by hand.*
>
> *A declarative `crossing … end crossing` block (`from`/`to`/`sync`/`data` clauses) appeared in earlier drafts of this section and in the multi-domain example of the simulation chapter. It is not in the grammar (`arch.ebnf`) and is not implemented; it is retained in that example only as a design note. Do not use it.*

**5.2a Reconvergent CDC Path Detection** *(shipped — see §5.4 phase 2c)*

A reconvergent CDC hazard occurs when multiple bits of a source-domain signal cross independently through separate synchronizers, then recombine in the destination domain. Each bit is individually synchronized, but they may arrive on different clock cycles, causing the receiver to see a value that never existed in the source domain.

```
// BAD: two bits of 'data' cross through independent synchronizers
inst sync_lo: FfSync
  data_in <- data[0];     // from DomainA
  data_out -> synced_lo;  // in DomainB
end inst sync_lo

inst sync_hi: FfSync
  data_in <- data[1];     // from DomainA
  data_out -> synced_hi;  // in DomainB
end inst sync_hi

// synced_lo and synced_hi may arrive on different cycles
// → reconvergent CDC hazard
let result: UInt<2> = {synced_hi, synced_lo};  // may see a value that never existed
```

The compiler detects this by:

1. At each synchronizer instance, recording `(source_signal, source_domain) → synchronizer_instance`.
2. Tracing `source_signal` back to its originating register (through bit-slices and simple combinational logic).
3. If two or more synchronizer instances in the same destination domain trace back to the same source register (or bits of it), emitting a warning:

> *warning: `sync_lo` and `sync_hi` both originate from register `data` in DomainA but cross independently --- reconvergent CDC hazard. Use a single `kind gray` or `kind handshake` synchronizer for multi-bit coherence.*

The compiler already warns when `kind ff` is used on multi-bit data (suggesting `kind gray` or `kind handshake`). Reconvergent path detection extends this to catch the case where a designer splits a multi-bit signal into individual bits and synchronizes each separately.

> *⚑ Detected by the §5.4 phase-2c reconvergent-sync check, which covers RDC and CDC variants uniformly. Each synchroniser's `data_in` connection is walked through bit-slice (`x[i]`, `x[hi:lo]`, `x[s +: w]`), concat (`{a, b}`), unary/binary operators, ternary, function/method calls, and `let`-binding indirection back to its terminal source register(s). Two synchronisers in the same destination domain that share at least one terminal source — even after splitting via different combinational paths — trip the same diagnostic. Closes the Aldec article 2140 patterns (bit-slice splitting, common-source register, comb-fanout).*

**5.3 Clock Output Ports**

`Clock<Domain>` may appear as an output port direction in any module, enabling clock passthrough, gating, and division:

```
// Passthrough
module ClkPassthrough
  port clk_in:  in Clock<SysDomain>;
  port clk_out: out Clock<SysDomain>;
  comb
    clk_out = clk_in;
  end comb
end module ClkPassthrough

// Inline gate (AND with enable)
module ClkGate
  port clk_in:  in Clock<SysDomain>;
  port enable:  in Bool;
  port clk_out: out Clock<SysDomain>;
  comb
    clk_out = clk_in & enable;
  end comb
end module ClkGate

// Divide-by-2
module ClkDiv2
  port clk_in:  in Clock<SysDomain>;
  port rst:     in Reset<Sync>;
  port clk_out: out Clock<SysDomain>;
  reg toggle: Bool reset rst=>false;
  default seq on clk_in rising;
  seq
    toggle <= ~toggle;
  end seq
  comb
    clk_out = toggle;
  end comb
end module ClkDiv2
```

A `Clock<>` output port emits `output logic` in SV and may be driven by a `comb` assignment. For dedicated clock gating with integrated latch, use the first-class `clkgate` construct instead.

**5.4 Reset Domain Crossing (RDC)**

A reset's domain is **inferred from usage** — there is no explicit `Domain` annotation on `Reset<>`; the type stays `Reset<Kind, Polarity>`. The compiler treats each async reset signal as originating its own domain (by name). Sync and reset-none flops are *transparent* to the analysis: they originate no domain themselves, just propagate whatever async domains reach their data input. The metastability "chain" only breaks at another async-reset flop.

**RDC violations detected at compile time (shipped):**

1. **Cross-clock-domain async reset (structural, phase 1).** An `Reset<Async, ...>` signal appears in the reset clause of registers in two different clock domains. An async reset signal is *bound to one clock domain* — the one its deassertion edge was synchronised to. Reusing it in a second domain re-creates the original RDC hazard there, regardless of whether the data paths in the two domains interact. The check is data-flow-insensitive because the rule applies even when each domain's flop subset is independent. The same rule applies when the upstream signal is itself a synchroniser output: a `synchronizer kind reset` for clock A is *not* valid as a reset source for clock B's flops — synchronisation is per-destination-domain. The fix is one synchroniser instance per receiving clock domain, each driving its own per-domain `Reset<Async>` port. Suppress with `pragma cdc_safe;` or `pragma rdc_safe;` (either alone disables this structural rule).

2. **Cross-async-reset-domain data path (data-flow, phase 2a).** Per-flop reach-set analysis. Sync and reset-none flops are *transparent* — they originate no domain, just propagate whatever async domains reach their data input. The textbook strict rule applies: a flop downstream of an async-reset flop must itself be async-reset by the **same** signal (or have a synchroniser in between). Sync and reset-none flops can't gate their data input on the source's async reset event, so they capture mid-deassert transients and propagate metastability downstream.

   ```
   reach[f] = { f.reset }            if f.reset_kind == Async
            = ⋃ reach[srcs]            otherwise

   violation:
     f.Async   and any reach[src] contains a domain ≠ f.reset
     f.Sync    and reach[f] is non-empty
     f.None    and reach[f] is non-empty
   ```

   Captures four concrete sub-classes:

   - **Same-clock multi-async-reset metastability** — `reg ra: reset rst_a (async)` driving `reg rb: reset rst_b (async)` under one clock. The asynchronous assertion of `rst_a` can metastabilise `rb` even though both are clocked by the same `clk`.
   - **Async → sync** — async-reset flop driving a sync-reset flop in any clock domain. The sync flop's reset doesn't help: it gates only the *clocked* reset assertion, not the data-input metastability.
   - **Async → reset-none** — async-reset flop driving any reset-less flop. Same hazard, no reset gate at all.
   - **Convergent reset-less / sync paths** — multiple async-reset flops feeding a non-async-reset flop. Even when the upstream domains agree (single source), the receiver still flags because it can't gate on the async event.

   Tests live in `tests/rdc/` (also in `tests/integration_test.rs` `rdc_*` functions). The fix is to either reset the receiving flop async-by the same signal as the source, or insert a `synchronizer kind reset` between them. Phase 2a is intentionally **not** gated by `pragma cdc_safe;` — that pragma silences CDC and the phase-1 cross-clock structural RDC check, but the data-path hazard is structurally distinct (single-clock multi-reset trips it without any CDC concern). The dedicated opt-out is `pragma rdc_safe;`, which suppresses every RDC phase (1 + 2a–2d).

3. **Reset-driven clock gating (phase 2b).** Logic reaching a `clkgate` instance's `enable` input from an async-reset flop causes the gate to glitch on async reset events — `enable` toggles to its reset value mid-cycle, producing partial clock pulses on `clk_out`. The check walks every inst whose target construct is a `clkgate` and reuses phase 2a's reach map: if any async domain reaches the parent-side signal driving `enable`, the inst is flagged. The fix is to drive `enable` from a synchronously-clean source — typically a flop reset by a signal already synchronised to the gated clock's domain, or directly via a `synchronizer kind reset` upstream. Test scenarios live in `tests/rdc/rdc_g*.arch`.

4. **Reconvergent synchronisers — RDC + CDC (phase 2c).** A single source signal routed through **two or more** synchroniser instances all targeting the same destination clock domain produces multiple synchronised outputs that can settle on different cycles. Logic in that domain consuming the outputs ends up in inconsistent state during the convergence window — known in literature as "loss of functional correlation". The hazard's shape is identical for `synchronizer kind reset` (the RDC variant) and the data-synchroniser kinds (`ff`, `gray`, `handshake`, `pulse` — the CDC variant); the same detection covers both, and the diagnostic prefixes the message with `RDC violation`, `CDC violation`, or `RDC/CDC violation` (mixed group) accordingly. Detection: walk every `inst x: Y` where Y is a synchroniser construct, group by `(parent-side data_in source, dst_clk's clock domain)`. Any group with two or more instances is the violation. Targeting a different destination domain per sync is the legitimate fan-out pattern (one synchroniser per receiving domain) and is not flagged. Test scenarios for the reset variant live in `tests/rdc/rdc_h*.arch`; data and mixed scenarios in `tests/rdc/rdc_j*.arch`.

**Scope intentionally narrow:**

- **Async resets only.** Cross-domain `Reset<Sync>` is technically a CDC concern (reset signal propagates through the clock and is treated like data), but in practice rarely a real bug — sync resets meet timing through the receiving clock and don't have the deassertion-edge race that makes async cross-domain reset dangerous.
- **`module` constructs only.** Synchronizer and FIFO constructs are themselves the escape hatches and run their own internal CDC/RDC handling.
- **In-module data flow only (phase 2a).** Cross-instance flow (`inst sub: M; … <- regs in another instance`) is not traced: reach-sets are computed per module and do not propagate through `inst` boundaries. This is a planned extension (cross-instance RDC tracing); it is *not* phase 2d, which is the combiner-glitch check below.

5. **Async-reset glitches from combiners at inst boundaries (phase 2d).** `rst_combined = rst_a | rst_b` (or any combinational expression — bitwise OR, AND, negation, ternary, etc.) produces transient pulses on edge skew between the inputs. The ARCH type system already prevents writing `let combined: Reset = ...` inside a module body, but inst connections accept arbitrary `Expr` in the signal slot, so the hazard can still enter through `inst sub: M; rst <- (rst_a | rst_b);`. The check walks every inst and, for any connection whose target port is `Reset<...>`, requires the parent-side signal to be a simple `Ident` (a port, wire, let-bound name, or another inst's output). Anything more structured (Binary, Unary, FieldAccess, FunctionCall, etc.) is flagged. Idents themselves are trusted — the legal direct routings, including `synchronizer kind reset` outputs, all flow through Idents. Test scenarios live in `tests/rdc/rdc_k*.arch`.

With phase 2d landed, all five of the RDC bug classes below are now covered by the compiler:

  | Phase | Class | Status |
  |---|---|---|
  | 1   | Cross-clock-domain async reset (structural) | ✅ |
  | 2a  | Cross-async-reset-domain data path          | ✅ |
  | 2b  | Reset-driven clock gating                    | ✅ |
  | 2c  | Reconvergent synchronisers (RDC + CDC)       | ✅ |
  | 2d  | Combiner-derived reset glitches at inst      | ✅ |

**Not modeled (stated scope boundaries, not planned features):**

- **Derived and gated clocks keep the parent domain tag.** A `Clock<D>` output driven from `comb` (§5.3) or a `clkgate` output is still `Clock<D>`; a path between a clock and its divided or gated derivative is not a crossing in the type system. This is sound only when downstream STA treats them as related synchronous clocks; enable-timing glitches on gated clocks are not modeled.
- **Combinational logic before a synchronizer is permitted.** Phase 2c deliberately traces *through* combinational logic to find reconvergence; the lint rule "register a crossing signal in the source domain" is not enforced.
- **No static timing reasoning.** `freq_mhz` on a `domain` drives simulation scheduling only. A fast-to-slow level or pulse that is shorter than the destination period is not detected at compile time; `arch sim --cdc-random` can expose it dynamically.
- **Two-clock true-dual `ram` coherency.** Port control domains are checked at the connection (§11.5); read-after-write coherency between ports in different domains is not a language guarantee.
- **Interface stubs are opaque.** Crossings inside `.archi`-declared SystemVerilog are checked only at their declared port domains.
- **Reset recovery/removal timing** is a static-timing property and is never checked by the compiler.

**Per-module opt-out pragmas:**

```
module M
  pragma cdc_safe;     // suppress CDC checks + RDC phase 1
  pragma rdc_safe;     // suppress every RDC phase (1 + 2a–2d); CDC still checked
  ...
end module M
```

`pragma cdc_safe;` is the long-standing CDC opt-out and incidentally suppresses the structural cross-clock RDC rule (phase 1) because the two checks overlap. `pragma rdc_safe;` is the dedicated RDC opt-out — it suppresses *every* RDC phase, including 2a–2d which `cdc_safe` does not touch. **`pragma rdc_safe;` does not affect CDC checking**: a module carrying it is still checked for cross-domain register reads (seq→seq and comb→seq) and for crossings at `inst` boundaries. Only `cdc_safe` silences those. (Fixed in v0.72.3; v0.72.2 and earlier shared one gate between the two checks, so `rdc_safe` suppressed CDC as well.) Either pragma alone is enough to silence phase 1; both can coexist on the same module. Use these only when the design has been externally analysed (Synopsys SpyGlass, Cadence Conformal) and the violations are provably safe in the surrounding integration. Unknown pragma names error at parse time, so a typo on `rdc_safe` is caught before compile.

**5.4a Whole-Design Combinational Feedback Loops**

Beyond the per-module comb-loop check that computes a bounded simulation settle depth, the compiler runs a separate whole-design analysis: it builds one directed combinational-dependency graph spanning the *entire* elaborated design — starting from every top-level module (one never instantiated anywhere) and flattening the full instance hierarchy — and runs Tarjan's strongly-connected-components algorithm over it. Nodes are keyed by `(inst_path, signal)`, so the same signal name at different points in the hierarchy is never conflated. Any SCC with more than one node, or a single node with a self-loop, is a genuine combinational feedback cycle: a signal whose value depends — combinationally, with no register anywhere on the path — on itself.

**This is a compile error.** `arch check`, `arch build`, `arch sim`, and `arch formal` all fail with a nonzero exit and report the cycle (the participating signals, in dependency order, and the modules that own them):

```
error: whole-design combinational feedback cycle (2 nodes) involving modules [Top]; cycle: w1 -> w2 -> w1
```

A combinational cycle has no well-defined steady-state value in general (it depends on gate delays, which ARCH's zero-delay semantics do not model) and synthesis tools flag the equivalent SV as `UNOPTFLAT`. There is no correct simulation or synthesis result to fall back to, so — like `Vec`/bit-select bounds violations and const-expression divide-by-zero — this is a hard error, not a lint.

*(Severity history: this diagnostic shipped in 2026 as a warning while the checker's false-positive rate on real designs was being driven down — same-comb-block read-after-write folding, cross-instance port bugs, and range/element/for-loop granularity all produced spurious cycles early on. Once a full-corpus sweep showed zero remaining false positives on real designs, it was promoted to an error.)*

**Escape hatch for intentional cycles: `pragma comb_loops_allowed;`**

Some designs contain a combinational cycle on purpose — most commonly a caller that has already proven (by construction, or by external timing/formal analysis) that the loop settles within the available combinational budget, or a construct deliberately modeled with an idealized zero-delay feedback path. Bless the owning module:

```
module M
  pragma comb_loops_allowed;
  ...
end module M
```

Any SCC that passes through an instance owned by a module carrying this pragma is suppressed — it does not fail the build, and does not appear as a per-cycle diagnostic. `arch check` still emits one informational summary line reporting the totals:

```
arch check: 1 comb SCC(s) found; 1 suppressed by pragma; 0 unblessed (warnings)
```

Suppression is whole-module, not per-signal-pair — there is no equivalent of `pragma comb_loop a, b;` scoped to a specific signal pair; blessing a module blesses every cycle that touches any of its instances. Use it sparingly and only once the cycle has been independently verified safe (e.g. via `arch formal`, or an external STA/lint pass) — a design that legitimately needs the pragma is rare, and the pragma is a documented escape hatch, not a general-purpose suppression for diagnosing false positives (a false positive should be filed as a compiler bug instead).

**Scope and known limitations:**

- **Interface-only (`.archi`) stub modules are treated as opaque:** every output is assumed to depend on every input except registered (`port reg` / `pipe_reg`) outputs, which are correctly excluded since a register breaks the combinational path. This is a safe over-approximation — it can produce a cycle report when the real (unseen) module body is actually pipelined — but never misses a real cycle.
- **Non-`module`/non-`fsm` constructs** (`fifo`, `ram`, `arbiter`, etc.) use a per-output dependency map where available (arbiters, for example, correctly model that the grant/`ready` outputs depend combinationally on the request `valid` inputs); constructs without a precise per-output map fall back to the same conservative port-set over-approximation as interface stubs.
- **No per-signal-pair blessing.** The pragma is module-scoped only, as described above.

**5.5 Tristate and Bidirectional I/O** *(planned)*

Inside a chip, all signals are unidirectional. Tristate (high-impedance) behavior only exists at the **pad ring** — the boundary between the chip and the outside world. Common examples include I2C (open-drain SDA/SCL), bidirectional data buses, and GPIO pins.

ARCH provides a `Tristate<T>` type and a `tristate` block for modeling pad-level bidirectional I/O:

```
module I2cPad
  port clk:     in Clock<SysDomain>;
  port rst:     in Reset<Sync>;
  port sda:     tristate UInt<1>;     // bidirectional pad
  port sda_oe:  in Bool;              // output enable from core
  port sda_out: in Bool;              // drive value from core
  port sda_in:  out Bool;             // read value to core

  tristate sda
    drive: sda_oe ? sda_out : high_z;
    read:  sda_in;
  end tristate
end module I2cPad
```

**Compiler behavior:**

| Backend | Behavior |
|---------|----------|
| **SV codegen** (`arch build`) | Emits `inout` port with `assign sda = sda_oe ? sda_out : 1'bz` |
| **Simulation** (`arch sim`) | Decomposes into `_out` / `_oe` / `_in` signals (2-state, Verilator-compatible); resolution logic: wire-OR of enables, mux of values; undriven nets default to 0 |
| **Type checker** | Restricts `tristate` ports to top-level modules or pad cells; using `tristate` on internal module ports is a compile error |

**Open-drain modeling (I2C, wire-AND):**

```
tristate sda
  drive: sda_oe ? 1'b0 : high_z;   // can only pull low
  read:  sda_in;                     // pull-up is external
end tristate
```

The sim backend resolves multiple open-drain drivers as `sda = ~(oe_a | oe_b)` — a wire-AND with implicit pull-up. The testbench must model external pull-ups explicitly.

> *⚑ Until tristate support is implemented, bidirectional pads should be modeled manually using separate `_out`, `_oe`, and `_in` ports. The compiler does not yet parse `tristate` blocks.*

**Design decision: pad-only tristate, no internal tristate buses.**

Tristate buses were widely used for on-chip shared buses in older process nodes (250nm and above, 1980s--early 2000s). The appeal was clear: N modules sharing a 32-bit bus needed only 32 wires instead of N×32 point-to-point wires. Early CPU architectures (8086, 68000, early ARM) and FPGAs (Xilinx 4000 TBUFs) relied heavily on this technique.

The industry abandoned internal tristate buses below 130nm for several reasons:

- **Contention and shoot-through current** — overlapping drivers during arbitration cause simultaneous PMOS/NMOS conduction, producing large current spikes that damage reliability at deep submicron.
- **Bus turnaround penalty** — dead cycles or guard time required between drivers became a significant performance cost as clock speeds rose.
- **DFT incompatibility** — tristate nets are difficult to control and observe during scan testing; ATPG tools struggle with bus contention states.
- **STA complexity** — N drivers on one net produce O(N²) timing arcs for static timing analysis.
- **Process scaling** — below 130nm, tristate buffers are physically larger than multiplexers for the same function; leakage through floating nets also becomes problematic.
- **FPGA removal** — Xilinx dropped internal TBUFs after Spartan-3 (~2003); Intel/Altera never supported them. Tools auto-convert to mux-based equivalents.

Modern replacements: crossbar (NxM mux fabric), multiplexed read/write buses, forwarding networks, and switched interconnects (AXI, NoC). These use more wires but are faster, testable, and timing-clean.

ARCH's restriction of `Tristate<T>` to pad-level I/O reflects this industry consensus. Internal buses should use ARCH's `bus` + `arbiter` constructs (mux-based), which the language already provides as first-class citizens. The type checker enforces this boundary: `tristate` on an internal module port is a compile error.

**6. First-Class Construct: pipeline**

A pipeline is a first-class Arch construct --- not a pattern you build from registers and muxes. The compiler understands stall, flush, and forward semantics natively and generates all hazard control logic automatically from declarative annotations.

**6.1 Declaration**

+--------------------------------------------------------------------+
| *pipeline.arch*                                                    |
|                                                                    |
| **pipeline** Decode                                                |
|                                                                    |
| **param** XLEN: **const** = 32;                                    |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| **port** in_pc: **in** UInt\<XLEN\>;                               |
|                                                                    |
| **port** out_pc: **out** UInt\<XLEN\>;                             |
|                                                                    |
| **port** out_instr: **out** UInt\<32\>;                            |
|                                                                    |
| **stage** Fetch                                                    |
|                                                                    |
| **reg** pc: UInt\<XLEN\> **reset** rst => 0;                      |
|                                                                    |
| **seq** **on** clk rising                                          |
|                                                                    |
| pc \<= in_pc;                                                      |
|                                                                    |
| **end** **seq**                                                    |
|                                                                    |
| **end** **stage** Fetch                                            |
|                                                                    |
| **stage** Decode                                                   |
|                                                                    |
| **let** raw: UInt\<32\> = Fetch.pc;                                |
|                                                                    |
| **comb**                                                           |
|                                                                    |
| out_pc = Fetch.pc;                                                 |
|                                                                    |
| out_instr = raw;                                                   |
|                                                                    |
| **end** **comb**                                                   |
|                                                                    |
| **end** **stage** Decode                                           |
|                                                                    |
| **stall** **when** Decode.out_instr == 0;                          |
|                                                                    |
| **flush** Fetch **when** branch_mispred;                           |
|                                                                    |
| **forward** Decode.rs1_val **from** Execute.alu_result             |
|                                                                    |
| **when** Execute.rd == Decode.rs1 **and** Execute.rd != 0;         |
|                                                                    |
| **end** **pipeline** Decode                                        |
+--------------------------------------------------------------------+

Each stage has a compiler-generated `valid_r` register that tracks whether the stage holds valid data. The first stage sets `valid_r <= 1` by default; downstream stages inherit from upstream. Users can override the first stage's valid in a `seq` block (e.g. `valid_r <= start;`) to gate pipeline entry on an input signal. The last stage's `valid_r` can be read in a `comb` block to drive a `done` output.

> ◈ stall, flush, and forward are declarative. The compiler generates all enable signals, bubble insertion logic, and bypass muxes. The designer describes intent; the compiler generates mechanism.

**6.2 Pipeline outputs must be registered (no combinational input→output path)**

A pipeline output port may **not** combinationally depend on an input port --- neither directly (`comb out = in;`) nor transitively through a `let`/`wire`/comb intermediate or an `if`/`match` guard (`let t = in + 1; ... out = t;`). Every output must be driven from a **stage register**; reading a register, whether local (`out = result;`) or cross-stage (`out_pc = Fetch.pc;`), breaks the combinational path and is the intended pattern (see §6.1, where `out_pc`/`out_instr` come from `Fetch.pc`).

This is enforced --- `arch check` rejects a combinational passthrough:

```
pipeline P output port `out` is driven combinationally from input port `in`;
a pipeline output must come from a stage register, not a combinational path
through an input. Move the combinational logic into a wrapping module and
register the result in the pipeline.
```

Two reasons. First, intent: a `pipeline` *stages* a datapath --- it registers data as it advances --- so a pure combinational relay defeats the construct's purpose and belongs in a `module`. Second, soundness: the whole-design combinational-loop checker models a pipeline instance as having registered (combinationally pure) outputs, so a real comb input→output path *inside* a pipeline would let a feedback loop routed through it escape detection. Forbidding the path at the source keeps that model honest by construction. If you need combinational logic at the boundary, wrap the pipeline in a `module` that does the combinational work and feeds the pipeline, which then registers the result.

**6.3 Variable-latency stages: `wait until` / `do..until`**

A stage's `seq` block may contain `wait until cond;` (advance once `cond` becomes true) and `do { ... } until cond;` (hold, driving the loop body each cycle, until `cond` fires) to model variable-latency work (e.g. a memory access with a `ready` signal) without hand-rolled state registers. The compiler lowers each wait boundary to a dedicated FSM state; while the FSM is active the stage asserts its stall term automatically, so upstream stages backpressure with no manual wiring (see `doc/thread_pipeline_spec.md` for the full generated-state-machine reference).

A wait stage exposes a read-only Boolean `fsm_busy` in its stage expressions.
It is true when the wait FSM is outside its idle state. For example,
`waiting = fsm_busy;` in a stage `comb` block exports the status to a parent
module. On the idle dispatch edge it is false, even when the stage will
enter a wait state at that edge. A stall caused solely by a downstream
stage does not assert this bit.

When the stage is idle and upstream data arrives, the compiler takes a **fast path** if the first wait's condition is *already* true that cycle: the stage advances immediately instead of spending a cycle sitting in the dedicated wait state. For a stage with two or more sequential waits, the fast path also executes the assignments that sit between the first and second wait (on the same clock edge as the first wait resolving) — this is the same code the slow path (condition becomes true one or more cycles later) runs when it exits the wait state, so both paths execute identical assignments; they only differ in which cycle the transition lands on.

This has one observable consequence: if a register is assigned **both** immediately before the first wait and immediately after it, and the fast path is taken, both assignments execute on the same clock edge and the second one wins — the pre-wait value is never observable. The compiler emits a warning at this shape (naming the register and the wait it straddles) since it usually indicates the two assignments were meant to be distinguishable by whether the stage actually waited. Use two separate registers if that distinction matters; a single register is correct and warning-free if the two assignments are intentionally meant to collapse to "whichever value applies once the wait resolves."

**7. First-Class Construct: fsm**

An fsm block declares a finite state machine with named states and exhaustive coverage enforced by the compiler. Missing transitions, undriven outputs in any state, and unreachable states are all compile-time errors.

FSMs support a `default ... end default` block that provides default combinational and/or sequential assignments emitted before the state `case` statement. This eliminates boilerplate assignments that would otherwise appear in every state body — states only override what differs. The default block may contain `comb ... end comb` and/or `seq on clk rising ... end seq` sub-blocks. Output ports that are not driven in a state body will naturally be X in the generated Verilog unless a default is provided via this block.

**Datapath Registers and Sequential Logic in FSMs**

FSMs may declare `reg` and `let` bindings at scope level (alongside `port` and `state`), and `seq on clk rising ... end seq` blocks inside state bodies (alongside `comb` and `transition`). This allows co-locating datapath logic with control logic — a significant readability improvement over SystemVerilog, where FSM state and datapath registers must be split across separate `always_ff` and `always_comb` blocks.

The compiler generates clean, separated SystemVerilog:

- A single `always_ff` block containing: reset logic for state register + all datapath registers, then `state_r <= state_next` followed by a `case` dispatching per-state `seq` assignments.
- An `always_comb` block for next-state transitions.
- An `always_comb` block for output logic (per-state `comb` assignments).

**7.1 Declaration**

Declare every FSM state in `state [Idle, Running, Done]` (no trailing semicolon). Then select a declared reset state with `default state Idle;` and define behavior with `state Idle ... end state Idle`. The state list, reset-state selection, and state bodies are separate constructs: neither `default state` nor a state body declares a missing state name.


+--------------------------------------------------------------------+
| *fsm.arch*                                                         |
|                                                                    |
| **fsm** TrafficLight                                               |
|                                                                    |
| **param** TIMER_W: **const** = 8;                                  |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| **port** timer: **in** UInt\<TIMER_W\>;                            |
|                                                                    |
| **port** red:    **out** Bool;                                     |
|                                                                    |
| **port** yellow: **out** Bool;                                     |
|                                                                    |
| **port** green:  **out** Bool;                                     |
|                                                                    |
| **state** [Red, Yellow, Green]                                      |
|                                                                    |
| **default** **state** Red;                                         |
|                                                                    |
| **default**                                                        |
|                                                                    |
|   **comb** red = false; yellow = false; green = false; **end comb**|
|                                                                    |
| **end** **default**                                                |
|                                                                    |
| **state** Red                                                      |
|                                                                    |
| **comb** red = true; **end** **comb**                              |
|                                                                    |
| **transition** **to** Green **when** timer == 0;                   |
|                                                                    |
| **end** **state** Red                                              |
|                                                                    |
| **state** Green                                                    |
|                                                                    |
| **comb** green = true; **end** **comb**                            |
|                                                                    |
| **transition** **to** Yellow **when** timer == 0;                  |
|                                                                    |
| **end** **state** Green                                            |
|                                                                    |
| **state** Yellow                                                   |
|                                                                    |
| **comb** yellow = true; **end** **comb**                           |
|                                                                    |
| **transition** **to** Red **when** timer == 0;                     |
|                                                                    |
| **end** **state** Yellow                                           |
|                                                                    |
| **end** **fsm** TrafficLight                                       |
+--------------------------------------------------------------------+

> *⚑ The compiler verifies: every state has at least one outgoing transition (dead-end states are a compile error); no two transitions from the same state can be simultaneously enabled. If no transition fires in a given cycle, the FSM holds in the current state — a catch-all `-> Self when true` is not required. Output ports not driven in a state and not covered by a `default` block will be X in the generated Verilog.*

**Transitions** use the `->` arrow syntax. The `when <cond>` clause is optional; omitting it produces an unconditional transition that always fires:

```
state Dispense
  seq
    dispense_item <= true;
  end seq
  -> ChangeCheck;        // always advances — no `when` needed
end state Dispense
```

Every state body must be closed with `end state Name`.

**7.2 FSM Default Block**

The `default ... end default` block provides default assignments that are emitted before the state `case` statement. It may contain `comb ... end comb` and/or `seq on clk rising ... end seq` sub-blocks:

```
default
  comb
    out_a = false;
    out_b = 0;
  end comb
  seq on clk rising
    data_reg <= 0;
  end seq
end default
```

**Semantics:**

- Default `comb` assignments are emitted at the top of the output `always_comb` block, before `case (state_r)`. States that override a signal simply reassign it inside their case branch.
- Default `seq` assignments are emitted at the top of the `always_ff` else branch, before the per-state `case`. States with `seq` blocks override as needed.
- Output ports not covered by either a default block or per-state comb assignments will be X (undriven) in the generated Verilog — this matches real hardware behavior.

**Generated SystemVerilog:**

```systemverilog
always_comb begin
  out_a = 1'b0;   // ← from default block
  out_b = 0;      // ← from default block
  case (state_r)
    FOO: begin
      out_a = 1'b1; // state-level override
    end
    default: ;     // other states inherit the defaults
  endcase
end
```

**7a. First-Class Construct: thread**

A `thread` block declares a sequential multi-cycle process inside a module. The compiler lowers each thread to a per-thread integer state register and associated `always_ff`/`always_comb` logic inside an auto-generated `_ModuleName_threads` submodule. The parent module retains non-thread items and wires the submodule outputs back by name.

Use `thread` instead of `fsm` when the behaviour is best expressed as straight-line sequential code with explicit wait points, rather than as a named-state machine with explicit transitions.

**7a.1 Declaration**

```
thread Name on clk rising, rst high
  [default when cond
    <seq assigns>
  end default]
  <body statements>
end thread Name
```

- `Name` — optional; auto-named `thread`, `thread1`, … if omitted
- `on clk rising` — clock port name and edge (`rising` or `falling`)
- `, rst high` — reset port name and active level (`high` or `low`)
  - The level must match the reset port's declared polarity: a `Reset<K, High>` port needs `rst high`, and a `Reset<K, Low>` port needs `rst low`. A contradicting clause is a compile error. It would hold the thread in reset during normal operation and release it during reset, so either the clause or the port declaration is wrong. There is no override in the clause. A reset that really changes polarity is re-typed where it enters the module, at the parent's `inst` connection: `rst <- rst_n as Reset<Sync, High>;` (§4.3 "Connection types"). This applies to every thread form, including TLM target threads (`thread s.read(addr) on clk rising, rst high`). The reset *kind* (`Sync`/`Async`) always comes from the port. A reset named by a non-`Reset` signal declares no polarity and is not checked.
- `default when cond … end default` — optional soft-reset clause (see §7a.4)
- Body is a sequence of statements (see §7a.2)

**Repeating vs once**: by default a thread loops — after the last body statement it returns to state 0. Write `thread once Name on …` to stop in the terminal state instead.

**`implement` clause for TLM methods**: a thread may be declared `implement <port>.<method>()` (initiator side) or `implement target <port>.<method>(args)` (target side) between the thread name and the `on` clock clause. `implement target` is sugar for the dotted target-thread form (`thread s.read(args) ... end thread s.read`) when there is one target implementer. Multiple target implementers require the indexed tagged-lane form (`thread s.read[t](args) ...`) on an `out_of_order tags N` method. Initiator-side `implement m.method()` is accepted as an annotation over the ordinary initiator call-site lowering; multiple initiator implementer threads use the same direct-call/locked cohort machinery as non-`implement` worker threads. This is not a separate TLM pool API and does not make TLM a replacement for hand-written high-performance bus protocols. For AXI-style multi-channel patterns, prefer explicit `thread` + `generate_for` + `lock` + `shared(or)` protocol code such as `tests/axi_dma_thread/ThreadMm2s.arch`.

**Rejected historical syntax: `reentrant`**: the earlier TLM pipelining sketch allowed `thread ... reentrant [max N]`, but that syntax is no longer accepted. Parallel copies of a thread are expressed explicitly with `generate_for`, which gives each lane static ownership of state, destinations, tags, locks, and array indices. This avoids the hidden slot lifetime, shared-write, response-routing, reset, and cancellation semantics that made `reentrant` a poor fit for synthesizable ARCH.

**Multiple threads** in one module are declared independently; they all compile into the same `_ModuleName_threads` submodule and share one `always_ff` block to avoid multi-driver conflicts.

That sharing is between threads only. A `reg` written by a `thread` must not also be written by a `seq` or `latch` block of the module (or driven by any other construct) — the thread's writes move into `_ModuleName_threads` while the `seq` block stays in the parent, so the two would be separate SV drivers. The single-driver rule applies (every signal has exactly one driver), and `arch check` reports a `has multiple drivers` error at the `seq` write. Give such a register one owner: write it from the threads only, or from one `seq` block only.

**`generate_for` over threads:**

```
generate_for i in 0..NUM-1
  thread Worker_i on clk rising, rst high
    wait until active and queue[i].valid;
    // ... body referencing i
  end thread Worker_i
end generate_for
```

Expands to `NUM` independent threads, each with its own state register `_t{N}_state`.

**7a.2 Body Statements**

| Statement | Creates state boundary? | Notes |
|-----------|------------------------|-------|
| `x = expr` | No | Comb assign — drives output while FSM is in this state |
| `x <= expr` | No | Seq assign — register update fires when state exits |
| `if/else (no wait inside)` | No | Same-state conditional |
| `if/else (with wait inside)` | Yes (dispatch + rejoin) | Branches lower to disjoint state ranges; rejoin at exit |
| `wait until cond;` | Yes | Advance when condition true |
| `wait N cycle;` | Yes | Stall exactly N clock cycles (counter-based) |
| `do { … } until cond;` | Yes | Hold state: drive comb outputs until condition fires. Nested `lock` / `wait*` / `for` / `fork`/`join` / `return` inside the body are rejected at elaboration time; nested `if/else` (no waits) is permitted. |
| `for i in s..e { … } end for` | Yes (per iteration) | Runtime bound; `i` becomes per-instance `_t{ti}_loop_cnt_{id}` register (nested `for` loops each get a distinct counter). |
| `lock res { … } end lock res` | Yes (per body state) | Acquire mutex; zero-cycle if uncontended |
| `fork … and … join` | Yes (product expansion) | Parallel branches; compiler generates product-state FSM |

**Trailing seq assigns** after the last `wait` in the body are merged into the preceding state's exit logic (guarded by its transition condition) to avoid a dead cycle.

**`if/else` with wait inside** is supported via *dispatch-and-rejoin* lowering (see `doc/thread_lowering_proof.md §II.10`). The compiler emits a dispatch state that branches to disjoint state ranges for `then_stmts` / `else_stmts`, and both ranges rejoin at the post-`if` continuation. Each branch may contain any combination of `wait until`, `wait N cycle`, `for`, nested `if/else`, comb/seq assigns. The branches need not be the same length.

Use this pattern when a thread needs to take a different number of cycles based on a runtime predicate — e.g., a divide unit's "shortcut on divide-by-zero, otherwise long-divide" or an AXI initiator's "burst-of-1 vs burst-of-N" path. Splitting into multiple threads gated by a predicate is also valid but typically requires `shared(or)` on contended outputs and is harder to reason about; prefer the single-thread + dispatch-and-rejoin form when the branches are mutually exclusive.

**7a.3 Resource Locks**

```
resource chan_name;           // declared in the enclosing module

thread T on clk rising, rst high
  lock chan_name
    x = 1;
    y = 2;
  until accept;
  end lock chan_name
end thread T
```

For each `resource`, the compiler generates a combinational arbiter whose
policy is selected by the `mutex<...>` annotation on the resource
declaration:

In every policy the grant is **hold-stable**: once a thread is granted, it
keeps the grant until it reaches `end lock`, regardless of policy preference
or later-arriving contenders. The policy only decides who wins each
*re-arbitration*: when the holder's request deasserts, re-arbitration is
combinational (release → next grant is zero-latency, same cycle); when the
holder immediately re-requests (back-to-back `lock` in a loop), a release
pulse at the `end lock` boundary still rotates the grant to a waiting
contender on the next cycle, so beat-level interleaving patterns work and a
lone requester streams back-to-back without a bubble.

| Policy | Behaviour | Liveness story |
|---|---|---|
| `mutex<priority>` (default) | Lowest-indexed requester wins each re-arbitration. | Thread 0 always makes progress; thread N waits only for threads with lower index. Acyclic waits-for graph by construction. |
| `mutex<round_robin>` | Rotates the scan-start pointer past each outgoing holder, so consecutive contenders alternate. | Bounded wait: any requester is granted within N release events of asserting its request (N = number of contenders). |
| `mutex<lru>` | Picks the least-recently-granted requester. | Same bounded-wait property as round_robin. |
| `mutex<weighted<W>>` | Token-bucket-weighted across requesters; `W` is the bucket depth. | Long-run fairness in proportion to per-requester weights. |
| `mutex<MyFn>` (custom hook) | The user supplies `hook grant_select(req, last_grant) -> grant: UInt<N>` returning a one-hot grant mask. | The compiler enforces one-hot (mutual exclusion), but liveness is the user's obligation — a hook that returns all-zeros under requests deadlocks the arbiter; a hook that consistently picks the same thread starves the others. |

**Deadlock freedom** is a compile-time guarantee for the built-in
policies (priority, round_robin, lru, weighted) because each enforces a
bounded-wait property and the waits-for graph is acyclic by
construction. For `mutex<MyFn>` the deadlock-freedom obligation is
shifted onto the user-provided hook — see
`doc/thread_lowering_algorithm.md` §Liveness per policy.

Under `arch sim --thread-sim parallel` (the pre-lowering thread
simulator), the scheduler honours the declared mutex policy directly,
so `arch sim --thread-sim both` is an exact cross-check against the
FSM-lowered path for all five policy choices.

**Bounded concurrency: `semaphore<N, policy>`.** A resource may instead be
declared `semaphore<N, policy>`, which admits **up to `N` concurrent
holders** rather than one (the counting generalization of `mutex`):

```
resource pool: semaphore<4, round_robin>;   // at most 4 threads inside a lock at once
```

`N` is a const expression evaluated at elaboration time and may reference a
module param (e.g. `semaphore<WORKERS, round_robin>`); it must fold to `>= 1`
(`semaphore<0, ...>` is a compile error). `policy` reuses the same three-policy
grammar as `mutex` (`round_robin`, `priority`, `lru`) and decides which waiting
thread is admitted when a slot frees. **`semaphore<1, policy>` is semantically
identical to `mutex<policy>`** and the compiler lowers the two identically, so
the hold-stability and same-cycle release→re-grant guarantees above apply
per-slot to a semaphore. The canonical use is limiting concurrency onto a
shared multi-port structure (banked buses, N-port memories, "only 4 of 32
threads in the AR phase"). See `doc/thread_spec_section.md` §20.8.4 for the
per-slot arbitration details. `lock`/`end lock` syntax is unchanged; the `lock`
block simply acquires one of the `N` slots.

**Nested lock blocks are a compile error.** Nesting would allow a higher-priority thread to enter a critical section that a lower-priority thread is already executing (mutual exclusion violation). Sequential (non-nested) lock usage is safe.

Ports driven inside `lock` blocks that are also driven by other threads must be declared `shared(or)`.

> Not to be confused with `shared function`, which shares one
> combinational instance across call sites rather than resolving
> multiple drivers onto a port. See "Shared functions" in the functions
> chapter.

**7a.4 `default when` (Soft Reset)**

```
thread T on clk rising, rst high
  default when start and not active_r
    active_r <= true;
    xfer_ctr <= 0;
  end default
  wait until active_r;
  // ...
end thread T
```

When `cond` is true, the thread executes the seq assigns and resets `_state` to 0, regardless of its current state. Equivalent to a synchronous soft reset that takes priority over all normal FSM transitions. Only seq assigns are permitted inside `default when`; comb assigns are silently ignored.

**7a.5 Shared Output Ports**

When multiple threads drive the same output port, the port must be declared `shared(or)`:

```
port r_ready: out Bool shared(or);
```

Each thread's contribution is OR-merged with the others. The default for all threads is 0; any thread asserting the port drives it high. For data signals where exactly one thread drives the port at a time (ensured by the lock arbiter), `shared(or)` still applies and the OR reduction is equivalent to a mux.

**7a.6 Generated Hardware**

Each thread `ti` with `n` states produces:

- `_t{i}_state`: `UInt<⌈log₂(n)⌉>` state register (reset to 0)
- `always_comb`: per-state `if (_t{i}_state == k)` blocks enabling comb outputs
- `always_ff`: per-state transition and seq-assign logic, merged with all other threads into one block
- `_t{i}_loop_cnt`: `UInt<W>` counter register (only when thread contains a `for` loop)
- `_t{i}_cnt`: `UInt<32>` counter register (only when thread uses `wait N cycle`)

The detailed lowering algorithm — including state partitioning rules, fork/join product expansion, lock state generation, and correctness invariants — is documented in `doc/thread_lowering_algorithm.md`.

**8. First-Class Construct: fifo**

A fifo is a first-class construct with compile-time-verified flow control. The designer specifies depth, width, and domain. The compiler generates the full implementation --- counters, full/empty flags, and gray-code pointer CDC for dual-clock FIFOs.

A **type parameter** is required to set the memory element width. The `push_data` and `pop_data` ports must reference this type parameter (e.g. `in T`), not a concrete type like `UInt<32>`. Omitting the type parameter is a compile error.

The optional `kind` keyword selects the buffering discipline (same syntax as `ram`). If omitted, the default is `fifo`.

| **Kind** | **Behaviour** | **Implementation** |
|----------|---------------|--------------------|
| `fifo` (default) | First-in, first-out (queue) | Circular buffer with read/write pointers |
| `lifo` | Last-in, first-out (stack) | Memory with single stack pointer; push writes at sp, pop reads at sp-1 |

> ◈ `kind lifo` is restricted to single-clock (synchronous) FIFOs and `latency 0`. Dual-clock or registered-output LIFO is a compile error --- stacks are inherently single-domain structures and the FIFO FWFT prefetch scheme does not define LIFO replacement semantics.

**8.1 Single-Clock FIFO**

+--------------------------------------------------------------------+
| *fifo_single.arch*                                                 |
|                                                                    |
| **fifo** TxQueue                                                   |
|                                                                    |
| **param** DEPTH: **const** = 16;                                   |
|                                                                    |
| **param** T: **type** = UInt\<32\>;                            |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| **port** push_valid: **in** Bool;                                  |
|                                                                    |
| **port** push_ready: **out** Bool;                                 |
|                                                                    |
| **port** push_data: **in** T;                                  |
|                                                                    |
| **port** pop_valid: **out** Bool;                                  |
|                                                                    |
| **port** pop_ready: **in** Bool;                                   |
|                                                                    |
| **port** pop_data: **out** T;                                  |
|                                                                    |
| **port** **full**: **out** Bool;                                   |
|                                                                    |
| **port** **empty**: **out** Bool;                                  |
|                                                                    |
| **end** **fifo** TxQueue                                           |
+--------------------------------------------------------------------+

**8.2 Dual-Clock (Async) FIFO**

+--------------------------------------------------------------------+
| *fifo_async.arch*                                                  |
|                                                                    |
| **fifo** AsyncBridge                                               |
|                                                                    |
| **param** DEPTH: **const** = 32;                                   |
|                                                                    |
| **param** T: **type** = UInt\<8\>;                             |
|                                                                    |
| **port** wr_clk: **in** Clock\<FastDomain\>;                       |
|                                                                    |
| **port** rd_clk: **in** Clock\<SlowDomain\>;                       |
|                                                                    |
| **port** rst: **in** Reset\<Async\>;                               |
|                                                                    |
| **port** push_valid: **in** Bool;                                  |
|                                                                    |
| **port** push_ready: **out** Bool;                                 |
|                                                                    |
| **port** push_data: **in** T;                                  |
|                                                                    |
| **port** pop_valid: **out** Bool;                                  |
|                                                                    |
| **port** pop_ready: **in** Bool;                                   |
|                                                                    |
| **port** pop_data: **out** T;                                  |
|                                                                    |
| **end** **fifo** AsyncBridge                                       |
+--------------------------------------------------------------------+

> ◈ When two different Clock domains are detected on wr_clk and rd_clk, the compiler automatically selects gray-code pointer synchronisation. This can be overridden with an explicit sync: policy annotation inside the fifo body.

**8.2a LIFO (Stack)**

+--------------------------------------------------------------------+
| *lifo_stack.arch*                                                  |
|                                                                    |
| **fifo** LifoStack                                                 |
|                                                                    |
| **kind** lifo;                                                     |
|                                                                    |
| **param** DEPTH: **const** = 16;                                   |
|                                                                    |
| **param** TYPE: **type** = UInt\<8\>;                              |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| **port** push_valid: **in** Bool;                                  |
|                                                                    |
| **port** push_ready: **out** Bool;                                 |
|                                                                    |
| **port** push_data: **in** TYPE;                                   |
|                                                                    |
| **port** pop_valid: **out** Bool;                                  |
|                                                                    |
| **port** pop_ready: **in** Bool;                                   |
|                                                                    |
| **port** pop_data: **out** TYPE;                                   |
|                                                                    |
| **port** **full**: **out** Bool;                                   |
|                                                                    |
| **port** **empty**: **out** Bool;                                  |
|                                                                    |
| **end** **fifo** LifoStack                                         |
+--------------------------------------------------------------------+

> ◈ The LIFO uses a single stack pointer `sp`. Push writes at `mem[sp]` and increments; pop decrements and reads `mem[sp-1]`. Simultaneous push+pop replaces the top of stack without changing the pointer. The same push/pop handshake protocol (valid/ready) is used for both FIFO and LIFO.

**8.2b Output Latency and FWFT**

The optional `latency` keyword controls how `pop_data` is driven:

| **Latency** | **pop_data source** | **Use case** |
|-------------|---------------------|--------------|
| `latency 0` (default) | Combinational read from memory array | Shallow FIFOs (depth <= 16); simple, lowest area |
| `latency 1` | Registered output with FWFT (first-word fall-through) prefetch | Deep FIFOs (depth > 16); timing-clean `pop_data` from a flop |

```
fifo DeepQueue
  param DEPTH: const = 256;
  param TYPE: type = UInt<64>;
  latency 1;                      // registered output + FWFT prefetch
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port push_valid: in Bool;
  port push_ready: out Bool;
  port push_data: in TYPE;
  port pop_valid: out Bool;
  port pop_ready: in Bool;
  port pop_data: out TYPE;
end fifo DeepQueue
```

**`latency 0` behavior:**

`pop_data` is driven by a combinational read from the memory array: `assign pop_data = mem[rd_ptr]`. Data is available on `pop_data` one cycle after a push to a previously empty FIFO (the `empty` flag clears on the next rising edge, exposing the combinational read). For large depths, this combinational read path through the memory array mux tree becomes a timing bottleneck.

**`latency 1` behavior (FWFT prefetch):**

The FIFO maintains a registered head-data path and automatically **prefetches** the front word. The memory array is accessed only from reset-free synchronous clocked processes using portable simple-dual-port or dual-clock RAM inference shapes. A single-clock FIFO keeps the inferred RAM's output register dedicated to memory reads and uses a separate registered write-data bypass when a push creates or replaces the visible front word; subsequent pops schedule the next synchronous read. A dual-clock FIFO fills the output register after the synchronized write pointer shows that data is available in the read domain.

From the consumer's perspective, the interface is identical: when `pop_valid` is high, `pop_data` holds valid data and asserting `pop_ready` consumes it. The difference is purely timing --- `pop_data` comes from a flop, not a memory read mux, giving a clean registered output suitable for deep FIFOs.

The emitted SystemVerilog is vendor-neutral: it does not instantiate Xilinx XPM/RAMB or Intel memory primitives. The synchronous memory-access shape is intentionally suitable for FPGA block-RAM inference; `latency 0` retains its combinational-read shape and therefore normally maps to distributed/LUT RAM instead.

> ◈ The compiler does not auto-select latency --- the designer must choose explicitly. This follows ARCH's principle of no hidden behavior that affects timing.

**8.3 First-Class Construct: synchronizer**

A synchronizer is a first-class construct for clock domain crossing (CDC) of individual signals. While a dual-clock fifo handles bulk data transfer between domains, a synchronizer handles single signals --- control bits, status flags, counters, and event pulses. The designer declares the synchronization strategy via `kind` and the compiler generates the correct CDC logic, including all intermediate flip-flop stages, encoding/decoding, and protocol handshaking.

The `kind` keyword selects the synchronization strategy (same syntax as `ram`). If omitted, the default is `ff`. The `param STAGES` controls the flip-flop chain depth (default 2).

**8.3.1 Synchronizer Kinds**

| Kind | Signal Type | Description |
|------|-------------|-------------|
| `ff` (default) | `Bool` or 1-bit | N-stage flip-flop shift chain clocked on `dst_clk`. Best for single-bit level signals (e.g. status flags, enables). |
| `gray` | `UInt<N>` (multi-bit) | Binary-to-gray encode in source domain, N-stage FF chain, gray-to-binary decode in destination domain. Safe for multi-bit counters and pointers where only one bit changes per cycle. |
| `handshake` | Any type | Req/ack toggle protocol with synchronized control signals. Safe for arbitrary multi-bit data that changes infrequently. Higher latency than `gray` but works for any data pattern. |
| `reset` | `Bool` only | Reset synchronizer: asynchronous assert (immediate propagation), synchronous deassert through N-stage FF chain. Used for synchronizing reset deassertion to a clock domain. Compile error if data type is not `Bool`. |
| `pulse` | `Bool` only | Pulse synchronizer: converts a single-cycle pulse in the source domain into a level toggle, syncs the toggle through the N-stage FF chain, then edge-detects in the destination domain to regenerate a single-cycle pulse. Used for events, interrupts, and triggers across clock domains. Compile error if data type is not `Bool`. |

**8.3.2 Declaration**

+--------------------------------------------------------------------------+
| *sync_ff.arch --- 1-bit FF synchronizer (default kind)*                  |
|                                                                          |
| **synchronizer** StatusSync                                              |
|                                                                          |
| **param** STAGES: **const** = 2;                                         |
|                                                                          |
| **port** src_clk: **in** Clock\<SrcDomain\>;                             |
|                                                                          |
| **port** dst_clk: **in** Clock\<DstDomain\>;                             |
|                                                                          |
| **port** rst: **in** Reset\<Async\>;                                     |
|                                                                          |
| **port** data_in: **in** Bool;                                           |
|                                                                          |
| **port** data_out: **out** Bool;                                         |
|                                                                          |
| **end** **synchronizer** StatusSync                                      |
+--------------------------------------------------------------------------+

+--------------------------------------------------------------------------+
| *sync_gray.arch --- multi-bit gray-code synchronizer*                    |
|                                                                          |
| **synchronizer** PtrSync                                                 |
|                                                                          |
| **kind** gray;                                                           |
|                                                                          |
| **param** STAGES: **const** = 2;                                         |
|                                                                          |
| **port** src_clk: **in** Clock\<WrDomain\>;                              |
|                                                                          |
| **port** dst_clk: **in** Clock\<RdDomain\>;                              |
|                                                                          |
| **port** rst: **in** Reset\<Async\>;                                     |
|                                                                          |
| **port** data_in: **in** UInt\<5\>;                                      |
|                                                                          |
| **port** data_out: **out** UInt\<5\>;                                    |
|                                                                          |
| **end** **synchronizer** PtrSync                                         |
+--------------------------------------------------------------------------+

+--------------------------------------------------------------------------+
| *sync_handshake.arch --- multi-bit handshake synchronizer*               |
|                                                                          |
| **synchronizer** ConfigSync                                              |
|                                                                          |
| **kind** handshake;                                                      |
|                                                                          |
| **param** STAGES: **const** = 2;                                         |
|                                                                          |
| **port** src_clk: **in** Clock\<CpuDomain\>;                             |
|                                                                          |
| **port** dst_clk: **in** Clock\<AccelDomain\>;                           |
|                                                                          |
| **port** rst: **in** Reset\<Sync\>;                                      |
|                                                                          |
| **port** data_in: **in** UInt\<32\>;                                     |
|                                                                          |
| **port** data_out: **out** UInt\<32\>;                                   |
|                                                                          |
| **end** **synchronizer** ConfigSync                                      |
+--------------------------------------------------------------------------+

+--------------------------------------------------------------------------+
| *sync_reset.arch --- reset synchronizer*                                 |
|                                                                          |
| **synchronizer** RstSync                                                 |
|                                                                          |
| **kind** reset;                                                          |
|                                                                          |
| **param** STAGES: **const** = 3;                                         |
|                                                                          |
| **port** src_clk: **in** Clock\<PllDomain\>;                             |
|                                                                          |
| **port** dst_clk: **in** Clock\<CoreDomain\>;                            |
|                                                                          |
| **port** rst: **in** Reset\<Async\>;                                     |
|                                                                          |
| **port** data_in: **in** Bool;                                           |
|                                                                          |
| **port** data_out: **out** Bool;                                         |
|                                                                          |
| **end** **synchronizer** RstSync                                         |
+--------------------------------------------------------------------------+

+--------------------------------------------------------------------------+
| *sync_pulse.arch --- pulse synchronizer for events*                      |
|                                                                          |
| **synchronizer** EventSync                                               |
|                                                                          |
| **kind** pulse;                                                          |
|                                                                          |
| **param** STAGES: **const** = 2;                                         |
|                                                                          |
| **port** src_clk: **in** Clock\<SrcDomain\>;                             |
|                                                                          |
| **port** dst_clk: **in** Clock\<DstDomain\>;                             |
|                                                                          |
| **port** rst: **in** Reset\<Sync\>;                                      |
|                                                                          |
| **port** data_in: **in** Bool;                                           |
|                                                                          |
| **port** data_out: **out** Bool;                                         |
|                                                                          |
| **end** **synchronizer** EventSync                                       |
+--------------------------------------------------------------------------+

**8.3.3 Compile-Time Checks**

The compiler enforces the following rules for synchronizer constructs:

- The two `Clock<Domain>` ports must reference **different** domains. Same-domain clocks are a compile error --- use a direct assignment instead.
- `kind reset` and `kind pulse` require the data port type to be `Bool`. Multi-bit data is a compile error.
- `kind gray` requires `UInt<N>` data. The compiler warns if the source signal can change by more than one LSB per cycle (e.g. arbitrary data rather than a counter).
- `STAGES` must be at least 2. Values of 2 or 3 are typical; the compiler warns on values above 4 (diminishing returns, increased latency).

**8.3.4 Generated Hardware**

| Kind | SystemVerilog Output |
|------|---------------------|
| `ff` | Chain of `STAGES` flip-flops clocked on `dst_clk`: `always_ff @(posedge dst_clk)` with shift register `sync[0] <= data_in; sync[1] <= sync[0]; ...` |
| `gray` | Source domain: binary-to-gray encoder. Destination domain: `STAGES`-FF chain + gray-to-binary decoder. |
| `handshake` | Req toggle in source domain, req synchronized to destination domain via FF chain, ack toggle back to source domain via FF chain, data latched on ack. |
| `reset` | `always_ff @(posedge dst_clk or posedge data_in)`: async set on assertion, synchronous shift chain for deassertion. |
| `pulse` | Source domain: toggle register flipped on input pulse. Destination domain: `STAGES`-FF chain on toggle + XOR edge detector to regenerate single-cycle pulse. |

> ◈ The synchronizer construct and the dual-clock fifo are the two legal CDC crossing mechanisms in Arch. Any other cross-domain signal access is a compile error, with the error message directing the user to use either a synchronizer or an async fifo.

> ◈ **`--cdc-random` simulation flag.** When `arch sim` is invoked with `--cdc-random`, each synchronizer's FF-chain shift is probabilistically skipped on any given clock edge, adding +1 cycle of latency. This verifies that designs do not depend on exact synchronizer propagation delay. The probability is controlled by the `cdc_skip_pct` public member (0–100, default 25) on each generated C++ model, allowing testbenches to tune randomization intensity at runtime (e.g. `dut.cdc_skip_pct = 50;` for aggressive stress testing). Internally uses a 32-bit LFSR for deterministic pseudo-random sequencing.

> ◈ CDC checking extends across `inst` boundaries. When a parent module instantiates a child, the compiler traces clock port connections to map child domains to parent domains, then verifies that all data connections respect clock domain boundaries. If a signal from DomainA is connected to a port that operates in DomainB inside the child, the compiler reports a CDC violation --- the same error and guidance as for intra-module crossings.
>
> **Clock domain rebind is not a crossing.** Because the mapping is *traced from the connected clock*, connecting a parent clock of one domain to a child clock port declared in a *different* domain (most commonly a reusable child declaring `Clock<SysDomain>` as a placeholder) is **not** a violation: the connected clock fixes the instance's domain at the hierarchy boundary, and the instance is clocked entirely by that one clock --- there is no crossing *inside* it. The domain annotation on the child's clock port is a default that the instantiation rebinds, not a constraint the connection must match. A violation arises only when a *data* signal sourced from one domain reaches a child port that the child clocks in another domain. (Example: `examples/nic400/Nic400GpvRing.arch` instantiates a `Clock<SysDomain>` GPV under the slave clock `s_clk: Clock<SClkDom>` --- a legitimate rebind; the genuine crossing between the master and slave clocks is handled by the explicit async `fifo`-based bridge, not by the rebind.)

**9. First-Class Construct: arbiter**

An arbiter manages N requesters competing for M shared resources. The designer declares port counts and an arbitration policy. The compiler generates all grant logic, stall propagation, and fairness guarantees.

**9.1 Declaration**

+--------------------------------------------------------------------+
| *arbiter_decl.arch*                                                |
|                                                                    |
| **arbiter** BusArbiter                                             |
|                                                                    |
| **param** NUM_REQ: **const** = 4;                                  |
|                                                                    |
| **param** NUM_RSRC: **const** = 1;                                 |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| ports\[NUM_REQ\] **request**                                       |
|                                                                    |
| **valid**: **in** Bool;                                            |
|                                                                    |
| **ready**: **out** Bool;                                           |
|                                                                    |
| **end** ports                                                      |
|                                                                    |
| ports\[NUM_RSRC\] **grant**                                        |
|                                                                    |
| **valid**: **out** Bool;                                           |
|                                                                    |
| requester: **out** UInt\<\$clog2(NUM_REQ)\>;                       |
|                                                                    |
| **end** ports                                                      |
|                                                                    |
| **policy** round_robin;                                            |
|                                                                    |
| **end** **arbiter** BusArbiter                                     |
+--------------------------------------------------------------------+

**9.2 Arbitration Policies**

  ------------------------------------------------------------------------------------------------------------------------------
  **Policy**          **Fairness**                                      **Latency**   **Best For**
  ------------------- ------------------------------------------------- ------------- ------------------------------------------
  **round_robin**     Strong --- every requester served in ≤ N cycles   O(N)          General-purpose bus arbitration

  **priority**        None --- highest-index wins unconditionally       O(1)          Interrupt controllers, emergency paths

  **weighted\<W\>**   Proportional to weight vector W                   O(N)          QoS-aware arbitration, bandwidth shaping

  **lru**             Approximate --- least-recently-used first         O(N)          Cache miss handling, memory controllers

  **custom fn**       User-defined --- compiler checks liveness         O(?)          Specialised protocols
  ------------------------------------------------------------------------------------------------------------------------------

**9.3 Custom Policy with hook**

When a built-in policy does not fit, the designer defines a custom grant function and binds it to the arbiter with a **hook** declaration. A hook is a named function binding inside a construct --- it declares the expected signature and maps it to a user-defined **function** in the same file.

+--------------------------------------------------------------------------------+
| *custom_arbiter.arch*                                                          |
|                                                                                |
| **function** MyGrantFn(req_mask: UInt\<4\>,                                    |
|                        last_grant: UInt\<4\>,                                  |
|                        extra: UInt\<8\>) -\> UInt\<4\>                         |
|   **let** masked: UInt\<4\> = req_mask & (last_grant \^ 0xF);                 |
|   **let** pick: UInt\<4\>   = masked != 0 ? masked : req_mask;                |
|   **let** pick_neg: UInt\<5\> = (pick \^ 0xF).zext\<5\>() + 1;               |
|   **return** pick & pick_neg.trunc\<4\>();                                     |
| **end** **function** MyGrantFn                                                 |
|                                                                                |
| **arbiter** CustomArb                                                          |
|   **policy** MyGrantFn;                                                        |
|   **param** N: **const** = 4;                                                  |
|   **port** clk:        **in** Clock\<SysDomain\>;                              |
|   **port** rst:        **in** Reset\<Sync\>;                                   |
|   **port** extra_port: **in** UInt\<8\>;                                       |
|   ports\[N\] **req**                                                           |
|     **valid**: **in** Bool;                                                    |
|     **ready**: **out** Bool;                                                   |
|   **end** ports **req**                                                        |
|   **port** grant_valid:     **out** Bool;                                      |
|   **port** grant_requester: **out** UInt\<2\>;                                 |
|   **hook** grant_select(req_mask: UInt\<4\>,                                   |
|                         last_grant: UInt\<4\>,                                 |
|                         extra_port: UInt\<8\>) -\> UInt\<4\>                   |
|     = MyGrantFn(req_mask, last_grant, extra_port);                             |
| **end** **arbiter** CustomArb                                                  |
+--------------------------------------------------------------------------------+

**hook semantics:**

- A hook declares a function signature and binds it to a concrete function with `= FnName(args);`.
- Hook arguments bind to: internal signals generated by the construct (e.g. `req_mask`, `last_grant`) or user-declared ports and params on the enclosing construct (e.g. `extra_port`).
- The bound function is emitted inline inside the generated SV module --- no separate module instantiation.
- Missing a required hook in a construct that declares one (or in a module that `implements` a template requiring one) is a compile error.
- Hooks are also used inside **template** contracts (see §24A) to specify required function bindings.

**10. First-Class Construct: regfile**

A regfile declares a structured register file with typed entries, multiple read ports, and multiple write ports. The compiler generates the read mux, write enable logic, and optionally write-before-read forwarding.

**10.1 Declaration**

+--------------------------------------------------------------------+
| *regfile.arch*                                                     |
|                                                                    |
| **regfile** IntRegs                                                |
|                                                                    |
| **param** XLEN: **const** = 32;                                    |
|                                                                    |
| **param** NREGS: **const** = 32;                                   |
|                                                                    |
| **param** NREAD: **const** = 2;                                    |
|                                                                    |
| **param** NWRITE: **const** = 1;                                   |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| ports\[NREAD\] **read**                                            |
|                                                                    |
| addr: **in** UInt\<\$clog2(NREGS)\>;                               |
|                                                                    |
| data: **out** UInt\<XLEN\>;                                        |
|                                                                    |
| **end** ports                                                      |
|                                                                    |
| ports\[NWRITE\] **write**                                          |
|                                                                    |
| en: **in** Bool;                                                   |
|                                                                    |
| addr: **in** UInt\<\$clog2(NREGS)\>;                               |
|                                                                    |
| data: **in** UInt\<XLEN\>;                                         |
|                                                                    |
| **end** ports                                                      |
|                                                                    |
| **init** \[0\] = 0;                                                |
|                                                                    |
| **forward** write_before_read: true;                               |
|                                                                    |
| **end** **regfile** IntRegs                                        |
+--------------------------------------------------------------------+

> ◈ forward write_before_read: true generates bypass muxes so a write and read to the same address in the same cycle returns the new value. Setting it to false generates simpler hardware and surfaces the hazard to the pipeline.

**10.2 Storage kind: flop vs. latch**

A regfile body may declare `kind flop;` (default) or `kind latch;` to choose the storage primitive. With `kind flop` the compiler emits one `always_ff @(posedge clk)` block driving an unrolled flop array — the historical shape, suitable for FPGA and any flow that prefers full timing budget per cycle.

With `kind latch` each row becomes a per-row `always_latch` block with one-hot write-enable decoding. On ASIC this saves area (latches are roughly 30–50% smaller cells than flops) and power (rows whose row-enable stays low draw no clock). FPGA tools will flag the shape during mapping --- this is intentional; ARCH is target-agnostic and the choice belongs in the source. The read path stays a `always_comb` mux. Init-guarded addresses (`init [k] = v`) become constant `assign rf_data[k] = v;` and have no latch.

**10.3 Latch sample timing: flops external vs. internal**

`kind latch` accepts an optional `flops:` sub-config that selects who owns the sample flops protecting the latch's transparency window:

`flops: external` (default). The caller must drive `write.addr` / `write.data` directly from a flop --- a `reg`, a `pipe_reg<T, N>` output port, a legacy `port reg`, a pipeline stage register, an input port, or another instance's output. The type checker rejects `wire` / `let` / arbitrary combinational sources with a diagnostic that names the problematic pin and asks for a flop, since transparent latches can glitch on combinational input churn. The latch enable is `we && (waddr == k)` and write happens with zero added latency.

`flops: internal` (Ibex-style). The regfile auto-emits its own `we_q` / `waddr_q` / `wdata_q` sample flops on the rising edge of `clk` and drives each row's latch with an ICG-equivalent gate `!clk && we_q && (waddr_q == k)` --- transparent only during the clk-low half of the cycle after the sample edge, when the sampled signals are guaranteed stable. This shifts the freshness contract from caller to regfile: the caller may drive write pins from any combinational source, and the static flop-source check is skipped. The trade-off is one extra cycle of write latency: a write asserted in cycle N is captured into `rf_data[k]` during cycle N+1's clk-low phase.

> ◈ Testbench note. Latch register files (either `flops` mode) require stimulus to be driven on `@(negedge clk)` when a TB writes RF inputs directly via blocking assigns at the same simulation time as the rising edge --- that's a TB-pattern race in the latch path, not an RTL race. Integration is fine: when another RTL block drives the RF inputs from `always_ff` (NBA semantics), no race exists. This matches the convention used by the Ibex test bench.

> ◈ Simulation parity. `arch sim` mirrors the SV semantics for both `flops` modes: `external` is a comb-time `if (we) _rf[waddr] = wdata;` inside `eval_comb()`, transparent while `we` is high. `internal` adds private `_we_q` / `_waddr_q` / `_wdata_q` sample flops taken on the rising edge inside `eval_posedge()`, then a half-cycle latch capture `if (!clk && _we_q) _rf[_waddr_q] = _wdata_q;` inside `eval_comb()` --- the same trick used by the `clkgate kind: latch` model. As a result, the 1-cycle write latency of `flops: internal` is preserved in arch sim.

**11. First-Class Construct: ram**

A ram is a first-class construct that maps to a physical memory --- FPGA BRAM, distributed RAM, or ASIC SRAM macro. Unlike regfile (which uses flip-flops or latches in fabric logic), ram targets technology memory primitives. The designer declares the port topology, read timing, and a set of logical variables that live inside the RAM\'s address space. The compiler assigns address ranges, computes total depth and word width, and translates all logical accesses to physical addresses --- no manual address arithmetic required.

**11.1 Port Topologies**

  -------------------------------------------------------------------------------------------------------------------------------------
  **Topology**           **Keyword**        **Simultaneous Access**                        **Typical Mapping**
  ---------------------- ------------------ ---------------------------------------------- --------------------------------------------
  **Single port**        kind single        Read or write, never both                      Small LUT RAM, single-port SRAM macro

  **Simple dual port**   kind simple_dual   Read on one port, write on the other           Standard FPGA BRAM (most common mode)

  **True dual port**     kind true_dual     Any combination on both ports simultaneously   True dual-port BRAM, high-bandwidth caches

  **ROM**                kind rom           Read-only, no write ports                      Lookup tables, microcode, boot ROM
  -------------------------------------------------------------------------------------------------------------------------------------

ROM requires an `init` clause. No write-enable or write-data signals are permitted.

**11.2 Read Timing Modes**

  -------------------------------------------------------------------------------------------------------------------------------------
  **Mode**             **Latency**   **Behaviour**                                              **Use When**
  -------------------- ------------- ---------------------------------------------------------- ---------------------------------------
  **latency 0**        0 cycles      Output is combinationally derived from address             Register files, small look-up tables

  **latency 1**        1 cycle       Address and enable registered; data available next cycle   Standard BRAM, most cache SRAMs

  **latency 2**        2 cycles      Both input and output registered for max frequency         Timing-critical paths, deep pipelines
  -------------------------------------------------------------------------------------------------------------------------------------

**11.3 Single-Port RAM**

+--------------------------------------------------------------------------------+
| *ram_single.arch*                                                              |
|                                                                                |
| // Single-port ROM/RAM --- one port shared for reads and writes                |
|                                                                                |
| ram InstrRom                                                                   |
|                                                                                |
| **param** DEPTH: **const** = 4096;                                             |
|                                                                                |
| **port** clk: **in** Clock\<SysDomain\>;                                       |
|                                                                                |
| kind single;                                                                   |
|                                                                                |
| **read**: **sync**;                                                            |
|                                                                                |
| **write**: first; // write_first \| read_first \| no_change                    |
|                                                                                |
| // One logical variable filling the whole address space                        |
|                                                                                |
| store                                                                          |
|                                                                                |
| instructions: Vec\<UInt\<32\>, DEPTH\>;                                        |
|                                                                                |
| **end** store                                                                  |
|                                                                                |
| **port** access                                                                |
|                                                                                |
| en: **in** Bool;                                                               |
|                                                                                |
| wen: **in** Bool;                                                              |
|                                                                                |
| addr: **in** UInt\<\$clog2(DEPTH)\>;                                           |
|                                                                                |
| wdata: **in** UInt\<32\>;                                                      |
|                                                                                |
| rdata: **out** UInt\<32\>;                                                     |
|                                                                                |
| **end** **port** access                                                        |
|                                                                                |
| **init**: file \"instr_rom.hex\"; // load from hex file at simulation/power-on |
|                                                                                |
| **end** ram InstrRom                                                           |
+--------------------------------------------------------------------------------+

**11.4 Simple Dual-Port RAM**

For a synchronous `simple_dual` RAM (latency 1 or 2), `write: read_first;`
requires a simultaneous same-address read and write to sample the pre-write
word. The new word is visible to subsequent reads. Both native simulation
and the nonblocking SystemVerilog implementation support this mode. Use
a memory primitive that guarantees old data on mixed-port collisions.
Without an explicit policy, avoid relying on collision behavior.

+-----------------------------------------------------------------------------------+
| *ram_simple_dual.arch*                                                            |
|                                                                                   |
| // Simple dual-port --- dedicated read port and write port                        |
|                                                                                   |
| ram DataCache                                                                     |
|                                                                                   |
| **param** DEPTH: **const** = 1024;                                                |
|                                                                                   |
| **param** LINE: **type** = CacheLine; // compiler computes word width from struct |
|                                                                                   |
| **port** clk: **in** Clock\<SysDomain\>;                                          |
|                                                                                   |
| **port** rst: **in** Reset\<Sync\>;                                               |
|                                                                                   |
| kind simple_dual;                                                                 |
|                                                                                   |
| **read**: **sync**;                                                               |
|                                                                                   |
| store                                                                             |
|                                                                                   |
| lines: Vec\<LINE, DEPTH\>;                                                        |
|                                                                                   |
| **end** store                                                                     |
|                                                                                   |
| **port** read_port                                                                |
|                                                                                   |
| en: **in** Bool;                                                                  |
|                                                                                   |
| addr: **in** UInt\<\$clog2(DEPTH)\>;                                              |
|                                                                                   |
| data: **out** LINE;                                                               |
|                                                                                   |
| **end** **port** read_port                                                        |
|                                                                                   |
| **port** write_port                                                               |
|                                                                                   |
| en: **in** Bool;                                                                  |
|                                                                                   |
| addr: **in** UInt\<\$clog2(DEPTH)\>;                                              |
|                                                                                   |
| data: **in** LINE;                                                                |
|                                                                                   |
| mask: **in** Vec\<Bool, \$bytes(LINE)\>; // optional byte-enable mask             |
|                                                                                   |
| **end** **port** write_port                                                       |
|                                                                                   |
| **end** ram DataCache                                                             |
+-----------------------------------------------------------------------------------+

**11.5 True Dual-Port RAM**

A true-dual RAM may declare one clock, shared by both physical ports, or two
per-port clocks. In the two-clock form, each port group `g` maps to a clock
named `clk_g`; for the conventional `a` and `b` groups these are `clk_a` and
`clk_b`. Clock declaration order is never used for mapping. A missing,
partial, or mixed two-clock naming scheme is a compile error.

+---------------------------------------------------------------------------------+
| *ram_true_dual.arch*                                                            |
|                                                                                 |
| // True dual-port --- both ports can read or write independently                |
|                                                                                 |
| ram SharedScratchpad                                                            |
|                                                                                 |
| **param** DEPTH: **const** = 512;                                               |
|                                                                                 |
| **param** T: **type** = UInt\<64\>;                                         |
|                                                                                 |
| **port** clk_a: **in** Clock\<CoreADomain\>;                                    |
|                                                                                 |
| **port** clk_b: **in** Clock\<CoreBDomain\>; // may be same or different domain |
|                                                                                 |
| kind true_dual;                                                                 |
|                                                                                 |
| **read**: **sync**;                                                             |
|                                                                                 |
| store                                                                           |
|                                                                                 |
| data: Vec\<T, DEPTH\>;                                                      |
|                                                                                 |
| **end** store                                                                   |
|                                                                                 |
| // Port A --- full read/write                                                   |
|                                                                                 |
| **port** a                                                                      |
|                                                                                 |
| en: **in** Bool;                                                                |
|                                                                                 |
| wen: **in** Bool;                                                               |
|                                                                                 |
| addr: **in** UInt\<\$clog2(DEPTH)\>;                                            |
|                                                                                 |
| wdata: **in** T;                                                            |
|                                                                                 |
| rdata: **out** T;                                                           |
|                                                                                 |
| **end** **port** a                                                              |
|                                                                                 |
| // Port B --- full read/write                                                   |
|                                                                                 |
| **port** b                                                                      |
|                                                                                 |
| en: **in** Bool;                                                                |
|                                                                                 |
| wen: **in** Bool;                                                               |
|                                                                                 |
| addr: **in** UInt\<\$clog2(DEPTH)\>;                                            |
|                                                                                 |
| wdata: **in** T;                                                            |
|                                                                                 |
| rdata: **out** T;                                                           |
|                                                                                 |
| **end** **port** b                                                              |
|                                                                                 |
| // Collision policy when both ports access the same address simultaneously      |
|                                                                                 |
| collision: port_a_wins; // port_a_wins \| port_b_wins \| undefined              |
|                                                                                 |
| **end** ram SharedScratchpad                                                    |
+---------------------------------------------------------------------------------+

**11.6 Multi-Variable Mapping (compiler-managed address layout)**

A ram\'s store block can declare multiple logical variables of different types and depths. The compiler assigns non-overlapping address ranges automatically and translates all logical accesses to physical addresses. The designer never computes base offsets manually.

+--------------------------------------------------------------------------------------------+
| *ram_multi_var.arch*                                                                       |
|                                                                                            |
| // One physical RAM holding integer registers, FP registers, and CSRs                      |
|                                                                                            |
| ram UnifiedRegRam                                                                          |
|                                                                                            |
| **port** clk: **in** Clock\<SysDomain\>;                                                   |
|                                                                                            |
| kind simple_dual;                                                                          |
|                                                                                            |
| **read**: **async**; // register-file mode --- combinational read                          |
|                                                                                            |
| // Compiler lays these out contiguously and picks the widest type as word width.           |
|                                                                                            |
| // Address map (auto-assigned):                                                            |
|                                                                                            |
| // int_regs → 0x000 .. 0x01F (32 entries)                                                  |
|                                                                                            |
| // fp_regs → 0x020 .. 0x03F (32 entries)                                                   |
|                                                                                            |
| // csr_regs → 0x040 .. 0x43F (1024 entries)                                                |
|                                                                                            |
| // Total depth: 1088, word width: 64 bits                                                  |
|                                                                                            |
| store                                                                                      |
|                                                                                            |
| int_regs: Vec\<UInt\<64\>, 32\>;                                                           |
|                                                                                            |
| fp_regs: Vec\<UInt\<64\>, 32\>;                                                            |
|                                                                                            |
| csr_regs: Vec\<UInt\<64\>, 1024\>;                                                         |
|                                                                                            |
| **end** store                                                                              |
|                                                                                            |
| **port** read_port                                                                         |
|                                                                                            |
| en: **in** Bool;                                                                           |
|                                                                                            |
| addr: **in** UInt\<\$clog2(1088)\>;                                                        |
|                                                                                            |
| data: **out** UInt\<64\>;                                                                  |
|                                                                                            |
| **end** **port** read_port                                                                 |
|                                                                                            |
| **port** write_port                                                                        |
|                                                                                            |
| en: **in** Bool;                                                                           |
|                                                                                            |
| addr: **in** UInt\<\$clog2(1088)\>;                                                        |
|                                                                                            |
| data: **in** UInt\<64\>;                                                                   |
|                                                                                            |
| **end** **port** write_port                                                                |
|                                                                                            |
| **end** ram UnifiedRegRam                                                                  |
|                                                                                            |
| // ── Accessing logical variables by name ─────────────────────────────                    |
|                                                                                            |
| // The compiler translates logical names to physical addresses automatically.              |
|                                                                                            |
| // No manual offset arithmetic ever appears in Arch source.                                |
|                                                                                            |
| **inst** regram: UnifiedRegRam                                                             |
|                                                                                            |
| **clk \<- clk;                                                                   |
|                                                                                            |
| // Access int_regs\[rs1\] --- compiler emits physical address rs1 + base(int_regs)         |
|                                                                                            |
| **read_port.en \<- true;                                                         |
|                                                                                            |
| **read_port.addr \<- int_regs\[rs1_addr\];                                       |
|                                                                                            |
| **read_port.data -\> rs1_val;                                                    |
|                                                                                            |
| // Access csr_regs\[csr_idx\] --- compiler emits physical address csr_idx + base(csr_regs) |
|                                                                                            |
| **write_port.en \<- csr_wen;                                                     |
|                                                                                            |
| **write_port.addr \<- csr_regs\[csr_idx\];                                       |
|                                                                                            |
| **write_port.data \<- csr_wdata;                                                 |
|                                                                                            |
| **end** **inst** regram                                                                    |
+--------------------------------------------------------------------------------------------+

> *⚑ The logical variable syntax int_regs\[index\] in a connect address expression is resolved entirely at compile time to physical_base + index. The generated SystemVerilog contains only numeric address expressions --- no overhead, no indirection.*

**11.7 Struct Types as RAM Words**

Any Arch struct can be used as the word type of a ram. The compiler packs the struct fields into the physical word width and generates the appropriate bit-slice assignments in the output SystemVerilog.

+-----------------------------------------------------------------------------+
| *ram_struct.arch*                                                           |
|                                                                             |
| **struct** CacheLine                                                        |
|                                                                             |
| **valid**: Bool,                                                            |
|                                                                             |
| dirty: Bool,                                                                |
|                                                                             |
| tag: UInt\<20\>,                                                            |
|                                                                             |
| data: Vec\<UInt\<32\>, 16\>, // 16-word cache line                          |
|                                                                             |
| **end** **struct** CacheLine                                                |
|                                                                             |
| // Compiler computes: word width = 1+1+20+(32×16) = 534 bits                |
|                                                                             |
| ram L1Cache                                                                 |
|                                                                             |
| **param** SETS: **const** = 256;                                            |
|                                                                             |
| **port** clk: **in** Clock\<SysDomain\>;                                    |
|                                                                             |
| kind simple_dual;                                                           |
|                                                                             |
| **read**: **sync**;                                                         |
|                                                                             |
| store                                                                       |
|                                                                             |
| lines: Vec\<CacheLine, SETS\>;                                              |
|                                                                             |
| **end** store                                                               |
|                                                                             |
| **port** read_port                                                          |
|                                                                             |
| en: **in** Bool;                                                            |
|                                                                             |
| addr: **in** UInt\<8\>;                                                     |
|                                                                             |
| data: **out** CacheLine; // returned as a fully decoded struct              |
|                                                                             |
| **end** **port** read_port                                                  |
|                                                                             |
| **port** write_port                                                         |
|                                                                             |
| en: **in** Bool;                                                            |
|                                                                             |
| addr: **in** UInt\<8\>;                                                     |
|                                                                             |
| data: **in** CacheLine;                                                     |
|                                                                             |
| **end** **port** write_port                                                 |
|                                                                             |
| **end** ram L1Cache                                                         |
|                                                                             |
| // Field access on the read result --- compiler emits the correct bit slice |
|                                                                             |
| **let** line: CacheLine = l1_rdata;                                         |
|                                                                             |
| **let** hit: Bool = line.**valid** **and** (line.tag == req_tag);           |
+-----------------------------------------------------------------------------+

> ◈ When a struct is the word type, the compiler automatically generates the packing/unpacking bit slices in the emitted SystemVerilog. Designers work entirely with named fields --- no manual \[hi:lo\] indexing into packed words.

**11.8 RAM Initialization**

Initialization clauses end with a semicolon. Use `init: none;` to explicitly leave writable RAM contents uninitialized, or `init: zero;` for zero initialization. ROMs require initialized contents and cannot use `init: none;`.

  ----------------------------------------------------------------------------------------------------------------------------
  **Annotation**                **Behaviour**                                 **Supported In**
  ----------------------------- --------------------------------------------- ------------------------------------------------
  **init: zero**                All words set to zero at reset                Simulation and FPGA (BRAM init)

  **init: none**                Words undefined until written                 ASIC default; simulation X-propagation enabled

  **init: file("path", hex)**   Load hex file (`$readmemh`)                   Simulation and FPGA bitstream

  **init: file("path", bin)**   Load binary file (`$readmemb`)                Simulation and FPGA

  **init: value expr**          All words set to the given const expression   Simulation and FPGA

  **init: [v0, v1, ...]**       Inline array of integer literals              Simulation and FPGA (ROM tables)
  ----------------------------------------------------------------------------------------------------------------------------

**11.9 RAM vs regfile --- When to Use Which**

  -----------------------------------------------------------------------------------------------------------
                         **regfile**              **ram**
  ---------------------- ------------------------ -----------------------------------------------------------
  **Implementation**     Flip-flops (always)      Technology memory primitive (BRAM / SRAM macro)

  **Read latency**       Zero (async only)        Zero (async), one cycle (sync), two cycles (sync_out)

  **Depth**              Small (≤ 64 typically)   Any --- limited by target technology

  **Variable mapping**   Single flat array        Multiple typed logical variables, compiler assigns layout

  **Struct word type**   No                       Yes --- compiler packs/unpacks fields automatically

  **Byte enable mask**   No                       Yes --- mask port on write_port

  **FPGA primitive**     LUT / distributed RAM    BRAM18 / BRAM36 / URAM

  **ASIC target**        Std-cell array           SRAM macro (requires technology library)
  -----------------------------------------------------------------------------------------------------------

**12. First-Class Construct: linklist**

A linklist is a first-class Arch construct that maps a hardware-native linked list to a physical node pool RAM plus a compiler-generated controller IP. In hardware, pointers do not exist --- a linklist uses slot indices into a fixed-depth node pool as its internal references. The designer declares the pool depth, payload type, list topology, and a latency budget per operation. The compiler generates the node pool RAM, free-list FIFO, head/tail registers, and a controller FSM that meets the declared latency constraints.

**12.1 Physical Implementation Model**

Every linklist declaration compiles to the following hardware components, generated and wired automatically:

  ---------------------------------------------------------------------------------------------------------------------------------
  **Component**        **Implementation**                                      **Purpose**
  -------------------- ------------------------------------------------------- ----------------------------------------------------
  **Node pool RAM**    simple_dual RAM, depth × (\|data\| + \|ptr\| × links)   Stores payload and next/prev pointer per slot

  **Free list**        fifo, depth entries of UInt\<\$clog2(depth)\>           Tracks available slot indices for alloc/free

  **Head register**    reg, UInt\<\$clog2(depth)\>                             Points to the first node

  **Tail register**    reg, UInt\<\$clog2(depth)\>                             Points to the last node (if tail tracking enabled)

  **Length counter**   reg, UInt\<\$clog2(depth+1)\>                           Optional; tracks current list length

  **Controller FSM**   fsm, compiler-generated                                 Sequences all multi-cycle operations
  ---------------------------------------------------------------------------------------------------------------------------------

> *⚑ The slot index width is always \$clog2(depth) --- computed automatically. Designers never declare or manipulate raw pointer widths.*

**12.2 List Topology**

  -------------------------------------------------------------------------------------------------------------------------------------------
  **kind**              **Links per node**       **delete cost**                              **Best For**
  --------------------- ------------------------ -------------------------------------------- -----------------------------------------------
  **singly**            next only                O(N) --- must traverse to find predecessor   Queues, stacks, simple ordered lists

  **doubly**            next + prev              O(1) --- predecessor known directly          LRU lists, priority queues, reorderable lists

  **circular_singly**   next (tail→head)         O(N)                                         Token ring, round-robin scheduling

  **circular_doubly**   next + prev (circular)   O(1)                                         High-performance scheduling, deques
  -------------------------------------------------------------------------------------------------------------------------------------------

**12.2a Multi-Head (homogeneous chains, shared pool)**

`linklist` accepts an optional `param NUM_HEADS: const = N;` that turns a single list into *K* homogeneous linked chains sharing one node pool and one free list. Every chain has the same DATA type and the same topology kind; they differ only in which entries belong to which chain. The canonical use case is a **miss status holding register (MSHR)**, **per-flow queue array**, or any "one logical list per index, total capacity N across all indices" pattern.

- Default is `NUM_HEADS = 1` → single-head behaviour, byte-identical SV emission.
- `NUM_HEADS > 1` → every head-addressed op (`insert_head`, `insert_tail`, `insert_after`, `delete_head`, `delete`) **must** declare an input port `req_head_idx: in UInt<$clog2(NUM_HEADS)>`. The compiler latches the index at the accept cycle and indexes the per-head head / tail / length registers on subsequent busy cycles. Head-independent ops (`alloc`, `free`, `read_data`, `write_data`, `next`, `prev`) take no `req_head_idx`.
- A `NUM_HEADS` that is not a power of two leaves `req_head_idx` values that name no head (`NUM_HEADS = 3` has a two-bit index, so 3 is one). A request with `req_valid` high and such an index is out of bounds, like a `Vec` index: `arch sim` aborts with `ARCH-ERROR: <List>.<op>_req_head_idx: index 3 out of bounds [0..3)`, and `arch build` emits one assertion per head-addressed op, `_auto_bound_head.<op>`, inside `synopsys translate_off/on`. The synthesized logic does not check the index, so the caller must keep it below `NUM_HEADS`.

```
linklist MshrChains
  param DEPTH: const = 32;           // total slots in the shared pool
  param NUM_HEADS: const = 16;       // 16 chains share those 32 slots
  param DATA: type = UInt<64>;
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  kind singly;
  track tail: true;

  op insert_tail
    latency: 2;
    port req_valid:    in Bool;
    port req_ready:    out Bool;
    port req_head_idx: in UInt<4>;   // 0..NUM_HEADS-1
    port req_data:     in UInt<64>;
    port resp_valid:   out Bool;
    port resp_handle:  out UInt<5>;
  end op insert_tail

  op delete_head
    latency: 2;
    port req_valid:    in Bool;
    port req_ready:    out Bool;
    port req_head_idx: in UInt<4>;
    port resp_valid:   out Bool;
    port resp_data:    out UInt<64>;
  end op delete_head
end linklist MshrChains
```

Distinction from §12.6 `linklist_pool`: `linklist_pool` declares *heterogeneous* named lists (different depths / types) sharing a pool; `NUM_HEADS` declares an *array of identical chains* inside a single `linklist`. Use `linklist_pool` when lists differ; use `NUM_HEADS` when they're uniform and indexed.

Current implementation supports `insert_tail` and `delete_head` with `NUM_HEADS > 1`; the other head-addressed ops are staged in a follow-up.

**12.3 Operation Latency**

Every operation on a linklist has a latency declaration --- the number of clock cycles from the cycle a request is accepted to the cycle `resp_valid` is high. `arch check` accepts the latencies the compiler builds and rejects any other with an error that names them:

  ------------------------------------------------------------------------------------------------------------------
  **Operation**         **`latency:`**        **Notes**
  --------------------- --------------------- ------------------------------------------------------------------------
  **alloc**             1                     Pop from the free list

  **free**              1                     Push to the free list

  **insert_head**       1 or 2                Write the node, update the head register

  **insert_tail**       1 or 2                Write the node, link it behind the tail, update the tail register

  **insert_after(h)**   2                     Write the node, patch the next/prev links

  **delete_head**       1 or 2                Read the head word, advance the head, free the slot

  **delete(h)**         2                     doubly: 2 cycles. singly: 2 cycles or more, see §12.3b

  **next(h)**           1                     Read the next link

  **prev(h)**           1                     doubly only; read the prev link

  **read_data(h)**      1                     Read the payload at slot h

  **write_data(h)**     1                     Write the payload at slot h

  **length**            0                     Status port, not an op
  ------------------------------------------------------------------------------------------------------------------

A one-cycle `insert_head`, `insert_tail` or `delete_head` does all its writes at the clock edge that accepts the request and answers in the next cycle; it reads and writes the link memories in the same cycle. The two-cycle form splits that over two edges and is in flight for the cycle in between (§12.3a). The queue and stack shapes whose ops overlap (§12.3a) need the two-cycle forms.

`alloc`, `free`, `insert_head`, `insert_tail`, `insert_after`, `delete_head` and `delete` **must** declare `port req_ready: out Bool;`. A request is taken only in a cycle where `req_valid` and `req_ready` are both high, and any of these ops can be refused in any cycle (§12.3a).

**12.3a Overlapping Operations**

`alloc`, `free`, `insert_head`, `insert_tail`, `insert_after`, `delete_head` and `delete` change the free list or a chain. A linklist runs **one of them at a time**:

- An op is accepted (`req_valid && req_ready`) only while no such op is in flight. A two-cycle op is in flight for the cycle after it is accepted, and a singly linked `delete` for as long as its walk runs (§12.3b); a one-cycle op is never in flight.
- When several are requested in the same cycle, the op **declared first** in the linklist is accepted and the others see `req_ready` low. `req_ready` of an op therefore depends, in the same cycle, on `req_valid` of the ops declared before it. Declare first the op that must not wait; an op whose request is held high can keep the ops declared after it waiting.
- A request is acted on only when it is accepted, which is why these ops must declare `req_ready` (§12.3).
- `next`, `prev`, `read_data` and `write_data` are not held back; they read or write the slot they name in any cycle.

A parent cannot close a loop through this path. The compiler already treats every output of a linklist as depending on every input in the same cycle, so parent `comb` logic or a `let` that leads from a list output (such as a `req_ready`) to an input of the same list (such as a `req_valid`) is rejected as a combinational feedback cycle. Register the output first.

Three shapes are exempt because their two ops may overlap in every phase, and their `req_ready` does not depend on the other op. All are `kind singly` with exactly two ops, both with latency 2:

- a queue, `insert_tail` and `delete_head` with `track tail: true`, single-head;
- the same queue with `NUM_HEADS` above 1;
- a stack, `insert_head` and `delete_head`, single-head, whose order for overlapping ops is given in §12.4.

**12.3b Handles: `insert_after` and `delete`**

`insert_after(h)` links a new node behind node `h`, and `delete(h)` unlinks node `h` and returns its slot to the pool. On a multi-head list both take `req_head_idx`, the chain that `h` is on. `h` must be a node of that chain. A handle held through `alloc`, a freed handle or a node of another chain is an error of the caller, reported like an index out of bounds (below).

- **`delete` on `kind doubly`** unlinks through the node's `prev` link. The response comes two cycles after the accept.
- **`delete` on `kind singly`** has no link back, so the controller walks from the head to the node before `h`, one node per cycle. `latency: 2` is the shortest case, the head or the second node; a node further down takes one more cycle for each node between the head and the node before it, up to `DEPTH` cycles. The answer is the `resp_valid` pulse. While the walk runs the op is in flight and no other state-changing op is accepted.
- **A singly linked `delete` whose handle is not on the chain** reaches the tail without finding it. The list is left unchanged and `resp_valid` still pulses. It is reported like an index out of bounds: `arch sim` aborts with `ARCH-ERROR: <List>.delete_req_handle: handle N is not on the chain`, and the emitted SV carries the assertion `_auto_bound_delete`.
- **`insert_after`, or a doubly linked `delete`, whose handle is not on the chain.** The hardware keeps no record of which slot is on which chain, so it acts on the handle as given and the list is left in an undefined state. The request is caught in simulation and formal runs instead: `arch sim` aborts with `ARCH-ERROR: <List>.<op>_req_handle: handle N is not on the chain`, and the emitted SV carries the assertions `_auto_bound_insert_after` and `_auto_bound_delete`. Both check a record of the chain each slot is on. The record exists for checking only: in the SV it sits inside `synopsys translate_off/on` and adds no synthesized logic.
- `insert_after` on the last node makes the new node the tail.
- `insert_after_req_ready` is low while the chain has no node, so a request on an empty chain waits.

**The tail register.** `track tail: true` asks for a tail register. The compiler also keeps one, whatever the declaration says, when an op cannot be built without knowing the last node: `insert_tail`, `delete`, and `insert_after` on a list with `prev` links.

**Links that are not defined.** The `next` link of the last node and the `prev` link of the first node are never written; `next(h)` on the tail and `prev(h)` on the head return an unspecified handle.

**12.4 Declaration --- Singly-Linked Queue**

+-----------------------------------------------------------------------------+
| *linklist_singly.arch*                                                      |
|                                                                             |
| // A hardware task queue --- singly linked, 64 nodes, 2-cycle insert/delete |
|                                                                             |
| linklist TaskQueue                                                          |
|                                                                             |
| **param** DEPTH: **const** = 64;                                            |
|                                                                             |
| **param** DATA: **type** = TaskDescriptor;                                  |
|                                                                             |
| **port** clk: **in** Clock\<SysDomain\>;                                    |
|                                                                             |
| **port** rst: **in** Reset\<Sync\>;                                         |
|                                                                             |
| kind singly;                                                                |
|                                                                             |
| track tail: true; // maintain a tail pointer for O(1) insert_tail           |
|                                                                             |
| track length: true; // maintain a length counter                            |
|                                                                             |
| // ── Operation port bundles ────────────────────────────────────           |
|                                                                             |
| // Each op has a valid/ready handshake and a declared latency.              |
|                                                                             |
| // The compiler generates the controller FSM to meet each budget.           |
|                                                                             |
| op alloc                                                                    |
|                                                                             |
| latency: 1;                                                                 |
|                                                                             |
| **port** req_valid: **in** Bool;                                            |
|                                                                             |
| **port** req_ready: **out** Bool;                                           |
|                                                                             |
| **port** resp_valid: **out** Bool;                                          |
|                                                                             |
| **port** resp_handle: **out** UInt\<\$clog2(DEPTH)\>; // the new slot index |
|                                                                             |
| **end** op alloc                                                            |
|                                                                             |
| op free                                                                     |
|                                                                             |
| latency: 1;                                                                 |
|                                                                             |
| **port** req_valid: **in** Bool;                                            |
|                                                                             |
| **port** req_ready: **out** Bool;                                           |
|                                                                             |
| **port** req_handle: **in** UInt\<\$clog2(DEPTH)\>;                         |
|                                                                             |
| **end** op free                                                             |
|                                                                             |
| op insert_tail                                                              |
|                                                                             |
| latency: 2;                                                                 |
|                                                                             |
| **port** req_valid: **in** Bool;                                            |
|                                                                             |
| **port** req_ready: **out** Bool;                                           |
|                                                                             |
| **port** req_data: **in** DATA;                                             |
|                                                                             |
| **port** resp_valid: **out** Bool;                                          |
|                                                                             |
| **port** resp_handle: **out** UInt\<\$clog2(DEPTH)\>;                       |
|                                                                             |
| **end** op insert_tail                                                      |
|                                                                             |
| op delete_head                                                              |
|                                                                             |
| latency: 2;                                                                 |
|                                                                             |
| **port** req_valid: **in** Bool;                                            |
|                                                                             |
| **port** req_ready: **out** Bool;                                           |
|                                                                             |
| **port** resp_valid: **out** Bool;                                          |
|                                                                             |
| **port** resp_data: **out** DATA;                                           |
|                                                                             |
| **end** op delete_head                                                      |
|                                                                             |
| op read_data                                                                |
|                                                                             |
| latency: 1;                                                                 |
|                                                                             |
| **port** req_valid: **in** Bool;                                            |
|                                                                             |
| **port** req_handle: **in** UInt\<\$clog2(DEPTH)\>;                         |
|                                                                             |
| **port** resp_valid: **out** Bool;                                          |
|                                                                             |
| **port** resp_data: **out** DATA;                                           |
|                                                                             |
| **end** op read_data                                                        |
|                                                                             |
| // Combinational status --- no latency                                      |
|                                                                             |
| **port** **empty**: **out** Bool;                                           |
|                                                                             |
| **port** **full**: **out** Bool;                                            |
|                                                                             |
| **port** length: **out** UInt\<\$clog2(DEPTH+1)\>;                          |
|                                                                             |
| **end** linklist TaskQueue                                                  |
+-----------------------------------------------------------------------------+

**Status ports and `alloc`.** `alloc` takes a slot from the shared pool without linking it, and `free` returns one; a handle held this way is not a list node. On a list that declares `alloc` together with an insert or delete op, the pool and the list are counted apart:

- `length` is the number of list nodes and `empty` is `length == 0`. An insert counts from the cycle its request is accepted, a delete from the cycle its response is valid. Handles held through `alloc` are not counted.
- `full` means the pool has no free slot, whether the slots are list nodes or allocated handles. `alloc_req_ready` and the insert `req_ready` follow the pool.
- `delete_head_req_ready` (and `delete_req_ready`) is high only when the list has a node. `insert_after_req_ready` needs both a free slot and a node.

A list with no `alloc` op, and a list with only `alloc`/`free`, have one population, so there `length`, `empty` and `full` all describe it.

**Overlapping `insert_head` and `delete_head` (a stack).** On a single-head `kind singly` list that declares exactly these two ops, each with `latency: 2`, a request of one op may be accepted in any cycle of the other. Each op takes effect in the cycle its request is accepted:

- A delete returns the word of the latest accepted insert that no earlier delete has taken.
- When an insert and a delete are accepted in the same cycle, the delete goes first: it returns the word that was on top before that cycle, and the inserted word is on top afterwards. This is the rule of a simultaneous push and pop on a `kind lifo` FIFO.
- A delete accepted one cycle after an insert returns that insert's word.
- `length`, `empty` and `full` count a word from the cycle after its insert is accepted until the cycle its delete response is valid.

**12.5 Declaration --- Doubly-Linked LRU List**

+------------------------------------------------------------------------------------+
| *linklist_doubly.arch*                                                             |
|                                                                                    |
| // Doubly-linked list for an LRU cache eviction policy.                            |
|                                                                                    |
| // O(1) delete anywhere --- no traversal needed because prev pointer is available. |
|                                                                                    |
| linklist LruList                                                                   |
|                                                                                    |
| **param** DEPTH: **const** = 256;                                                  |
|                                                                                    |
| **param** DATA: **type** = UInt\<\$clog2(DEPTH)\>; // payload = cache set index    |
|                                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                                           |
|                                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                                |
|                                                                                    |
| kind doubly;                                                                       |
|                                                                                    |
| track tail: true;                                                                  |
|                                                                                    |
| track length: false; // not needed for LRU                                         |
|                                                                                    |
| op insert_head                                                                     |
|                                                                                    |
| latency: 2;                                                                        |
|                                                                                    |
| **port** req_valid: **in** Bool;                                                   |
|                                                                                    |
| **port** req_ready: **out** Bool;                                                  |
|                                                                                    |
| **port** req_data: **in** DATA;                                                    |
|                                                                                    |
| **port** resp_valid: **out** Bool;                                                 |
|                                                                                    |
| **port** resp_handle: **out** UInt\<\$clog2(DEPTH)\>;                              |
|                                                                                    |
| **end** op insert_head                                                             |
|                                                                                    |
| // delete(h): O(1) because prev pointer known --- doubly-linked                    |
|                                                                                    |
| op delete                                                                          |
|                                                                                    |
| latency: 2; // read prev+next, write two pointer patches                           |
|                                                                                    |
| **port** req_valid: **in** Bool;                                                   |
|                                                                                    |
| **port** req_ready: **out** Bool;                                                  |
|                                                                                    |
| **port** req_handle: **in** UInt\<\$clog2(DEPTH)\>;                                |
|                                                                                    |
| **port** resp_valid: **out** Bool;                                                 |
|                                                                                    |
| **end** op delete                                                                  |
|                                                                                    |
| // Evict: read and remove the tail node (LRU victim)                               |
|                                                                                    |
| op evict_tail                                                                      |
|                                                                                    |
| latency: 2;                                                                        |
|                                                                                    |
| **port** req_valid: **in** Bool;                                                   |
|                                                                                    |
| **port** req_ready: **out** Bool;                                                  |
|                                                                                    |
| **port** resp_valid: **out** Bool;                                                 |
|                                                                                    |
| **port** resp_data: **out** DATA;                                                  |
|                                                                                    |
| **end** op evict_tail                                                              |
|                                                                                    |
| **port** **empty**: **out** Bool;                                                  |
|                                                                                    |
| **port** **full**: **out** Bool;                                                   |
|                                                                                    |
| **end** linklist LruList                                                           |
+------------------------------------------------------------------------------------+

**12.6 Multi-List Shared Node Pool**

Multiple linklists can share a single physical node pool RAM --- directly analogous to the ram construct\'s multi-variable store block. The compiler manages a unified free list across all lists declared in the pool, computes the total depth, and assigns non-overlapping slot ranges. This is the hardware equivalent of a shared heap.

+--------------------------------------------------------------------+
| *linklist_pool.arch*                                               |
|                                                                    |
| // Shared node pool for two independent lists.                     |
|                                                                    |
| // Physical RAM: depth = 64 + 32 = 96 nodes.                       |
|                                                                    |
| // Unified free list: 96-entry FIFO of 7-bit slot indices.         |
|                                                                    |
| // Compiler assigns:                                               |
|                                                                    |
| // high_pri → slots 0 .. 63                                        |
|                                                                    |
| // low_pri → slots 64 .. 95                                        |
|                                                                    |
| linklist_pool SchedPool                                            |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| // The store block declares all lists that share this pool.        |
|                                                                    |
| // DATA type must be identical across all lists in a pool.         |
|                                                                    |
| store                                                              |
|                                                                    |
| high_pri: linklist\<TaskDescriptor, **depth** 64, kind singly\>;   |
|                                                                    |
| low_pri: linklist\<TaskDescriptor, **depth** 32, kind singly\>;    |
|                                                                    |
| **end** store                                                      |
|                                                                    |
| // Each list gets its own operation port set, prefixed by its name |
|                                                                    |
| op high_pri.insert_tail                                            |
|                                                                    |
| latency: 2;                                                        |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **port** req_ready: **out** Bool;                                  |
|                                                                    |
| **port** req_data: **in** TaskDescriptor;                          |
|                                                                    |
| **port** resp_valid: **out** Bool;                                 |
|                                                                    |
| **port** resp_handle: **out** UInt\<7\>;                           |
|                                                                    |
| **end** op high_pri.insert_tail                                    |
|                                                                    |
| op high_pri.delete_head                                            |
|                                                                    |
| latency: 2;                                                        |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **port** req_ready: **out** Bool;                                  |
|                                                                    |
| **port** resp_valid: **out** Bool;                                 |
|                                                                    |
| **port** resp_data: **out** TaskDescriptor;                        |
|                                                                    |
| **end** op high_pri.delete_head                                    |
|                                                                    |
| op low_pri.insert_tail                                             |
|                                                                    |
| latency: 2;                                                        |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **port** req_ready: **out** Bool;                                  |
|                                                                    |
| **port** req_data: **in** TaskDescriptor;                          |
|                                                                    |
| **port** resp_valid: **out** Bool;                                 |
|                                                                    |
| **port** resp_handle: **out** UInt\<7\>;                           |
|                                                                    |
| **end** op low_pri.insert_tail                                     |
|                                                                    |
| op low_pri.delete_head                                             |
|                                                                    |
| latency: 2;                                                        |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **port** req_ready: **out** Bool;                                  |
|                                                                    |
| **port** resp_valid: **out** Bool;                                 |
|                                                                    |
| **port** resp_data: **out** TaskDescriptor;                        |
|                                                                    |
| **end** op low_pri.delete_head                                     |
|                                                                    |
| **port** high_pri.**empty**: **out** Bool;                         |
|                                                                    |
| **port** high_pri.**full**: **out** Bool;                          |
|                                                                    |
| **port** low_pri.**empty**: **out** Bool;                          |
|                                                                    |
| **port** low_pri.**full**: **out** Bool;                           |
|                                                                    |
| **end** linklist_pool SchedPool                                    |
+--------------------------------------------------------------------+

> ◈ The shared pool\'s free list is unified --- an alloc from either list draws from the same physical slot space. The compiler prevents a slot assigned to high_pri from ever being accessed via low_pri addresses. Overflow of the shared pool is a compile-time warning if the total declared depth exceeds the physical RAM.

**12.7 Latency Contract and Pipelining**

*Not built:* the latencies `arch check` accepts are those of §12.3; a latency of 3 or more and `pipelined: true`, as in the example below, are rejected today. The rest of this section describes the intended contract.

The latency declaration on each op is a binding contract. The compiler selects an implementation that guarantees results arrive within the declared number of cycles. For operations that naturally require multiple RAM accesses, the compiler generates a pipelined controller sub-FSM.

+-------------------------------------------------------------------------------+
| *latency_contract.arch*                                                       |
|                                                                               |
| // Example: insert_after with latency 3 on a doubly-linked list.              |
|                                                                               |
| // The compiler generates a 3-stage controller pipeline:                      |
|                                                                               |
| // cycle 1: read current node\'s next pointer                                 |
|                                                                               |
| // cycle 2: write new node (data, next=old_next, prev=current)                |
|                                                                               |
| // cycle 3: patch old_next\'s prev pointer to new node                        |
|                                                                               |
| //                                                                            |
|                                                                               |
| // The designer only declares the interface and budget:                       |
|                                                                               |
| op insert_after                                                               |
|                                                                               |
| latency: 3;                                                                   |
|                                                                               |
| pipelined: true; // allow multiple outstanding requests                       |
|                                                                               |
| **port** req_valid: **in** Bool;                                              |
|                                                                               |
| **port** req_ready: **out** Bool;                                             |
|                                                                               |
| **port** req_handle: **in** UInt\<\$clog2(DEPTH)\>; // insert after this node |
|                                                                               |
| **port** req_data: **in** DATA;                                               |
|                                                                               |
| **port** resp_valid: **out** Bool;                                            |
|                                                                               |
| **port** resp_handle: **out** UInt\<\$clog2(DEPTH)\>; // handle of new node   |
|                                                                               |
| **end** op insert_after                                                       |
+-------------------------------------------------------------------------------+

> *⚑ pipelined: true tells the compiler the controller may accept a new request before the previous one completes. The compiler generates hazard detection for conflicting accesses to the same slot. pipelined: false (default) generates a simpler blocking controller.*

**12.8 Search with Predicate**

The search operation traverses the list and returns the first node whose payload satisfies a declared predicate. Worst-case latency is DEPTH cycles. The predicate is a pure combinational expression over the payload type.

+--------------------------------------------------------------------+
| *linklist_search.arch*                                             |
|                                                                    |
| op search                                                          |
|                                                                    |
| latency: DEPTH; // worst case --- full traversal                   |
|                                                                    |
| pipelined: false; // one search at a time                          |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **port** req_ready: **out** Bool;                                  |
|                                                                    |
| // Inline predicate: compiler generates comparator hardware        |
|                                                                    |
| **port** req_key: **in** UInt\<16\>; // search key                 |
|                                                                    |
| predicate: payload.task_id == req_key;                             |
|                                                                    |
| **port** resp_valid: **out** Bool;                                 |
|                                                                    |
| **port** resp_found: **out** Bool;                                 |
|                                                                    |
| **port** resp_handle: **out** UInt\<\$clog2(DEPTH)\>;              |
|                                                                    |
| **port** resp_data: **out** DATA;                                  |
|                                                                    |
| **end** op search                                                  |
+--------------------------------------------------------------------+

> ◈ The predicate expression is combinationally evaluated against the payload at each visited node. It may reference any field of the DATA struct and the req\_\* ports. The compiler verifies the predicate is pure --- no side effects, no register access.

**12.9 Generated Hardware Summary**

For a linklist of kind doubly, depth D, and payload type T, the compiler generates the following hardware automatically:

  ------------------------------------------------------------------------------------------------------------------
  **Generated Component**   **Size / Type**                    **Notes**
  ------------------------- ---------------------------------- -----------------------------------------------------
  **Data RAM**              simple_dual, D × \|T\| bits        Payload storage

  **Next pointer RAM**      simple_dual, D × \$clog2(D) bits   Forward links

  **Prev pointer RAM**      simple_dual, D × \$clog2(D) bits   Backward links (doubly only)

  **Free list FIFO**        depth D, width \$clog2(D)          Available slot tracking; pre-loaded 0..D-1 at reset

  **Head register**         reg, \$clog2(D) bits               Points to first node

  **Tail register**         reg, \$clog2(D) bits               Points to last node (track tail: true, or an op that needs it, §12.3b)

  **Length counter**        reg, \$clog2(D+1) bits             Current occupancy (if track length: true)

  **Controller FSM**        1 per declared op                  Meets each op\'s declared latency contract

  **Search engine**         Linear scan FSM                    Generated only if op search declared
  ------------------------------------------------------------------------------------------------------------------

> *⚑ All generated components are named after the linklist instance in the output SystemVerilog, making the generated code fully auditable. For example: SchedPool_high_pri_data_ram, SchedPool_free_list, SchedPool_ctrl_insert_tail_fsm.*

**12.10 linklist vs fifo vs ram --- When to Use Which**

  ------------------------------------------------------------------------------------------------------
                           **fifo**         **ram**         **linklist**
  ------------------------ ---------------- --------------- --------------------------------------------
  **Order**                FIFO only        Random access   Any --- insert/delete anywhere

  **Access pattern**       Head/tail only   Any address     By handle (slot index)

  **Insertion**            Tail only        Any address     Head, tail, or after any node

  **Deletion**             Head only        Any address     Head, tail, or any node (doubly: O(1))

  **Physical impl**        Counters + RAM   BRAM / SRAM     RAM + free list + controller FSM

  **Latency**              1 cycle          1--2 cycles     1--N cycles per op (declared)

  **Dynamic allocation**   No               No              Yes --- alloc/free per node

  **Reordering**           No               N/A             Yes --- move nodes without copying payload
  ------------------------------------------------------------------------------------------------------

**13. First-Class Construct: cam**

A cam (Content-Addressable Memory) is a first-class construct that searches by content rather than by address. Instead of \'return the value at address X,\' a CAM answers \'is key X present, and if so at which index?\' The designer declares the CAM kind, depth, key and value types, match policy, and a lookup latency budget. The compiler generates the comparator array, priority encoder, replacement logic, and pipeline registers to meet the declared constraints.

> *⚑ Implementation status (v1): the surface in **§13.0** is implemented end-to-end — parser, type-check, SV codegen (Verilator-clean), and arch-sim. The richer surface in §13.1 onward (kind: ternary/associative, replace: lru/fifo/random, value_type, op-style lookup/insert with latency budgets) is aspirational design and not yet accepted by the compiler.*

**13.0 v1 Surface --- Combinational Binary Match**

The v1 \`cam\` is a stateless-controller helper: a vector of (valid, key) entries with a single write port (set or clear by index) and a combinational search port returning a one-hot match mask, an any-match flag, and the LSB-priority first-match index.

```
cam Mshr_Addr_Cam
  param DEPTH: const = 32;
  param KEY_W: const = 10;

  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync, High>;

  // Write port: set or clear an entry
  port write_valid: in Bool;
  port write_idx:   in UInt<5>;       // $clog2(DEPTH)
  port write_key:   in UInt<10>;      // KEY_W
  port write_set:   in Bool;          // true = insert valid+key, false = clear valid

  // Search port: combinational
  port search_key:   in  UInt<10>;
  port search_mask:  out UInt<32>;    // bitmask of matches; zero if no match
  port search_any:   out Bool;
  port search_first: out UInt<5>;     // LSB-priority first match (0 when search_any == 0)
end cam Mshr_Addr_Cam
```

**Required params:** \`DEPTH\` and \`KEY_W\` (both \`const\`). The compiler rejects a \`cam\` declaration that omits either.

**Semantics:**
- **Storage:** internal \`entry_valid_r [DEPTH]\` (1 bit per entry) and \`entry_key_r [DEPTH]\` (KEY_W bits per entry). Both reset to zero.
- **Write:** when \`write_valid\` is high on a clock edge, \`entry_valid_r[write_idx]\` is set to \`write_set\`; if \`write_set\` is true the corresponding \`entry_key_r[write_idx]\` is updated to \`write_key\`. Multiple writes per cycle are not supported (single write port; the user serializes).
- **Search:** combinational. \`search_mask[i] = entry_valid_r[i] && (entry_key_r[i] == search_key)\`. \`search_any = OR(search_mask)\`. \`search_first\` is the LSB-priority first set bit of \`search_mask\` (0 when there is no match; gate consumers with \`search_any\`).
- **Read-during-write:** the search port reflects the *pre-write* state on the same cycle as a write; the write commits on the next clock edge. Same convention as ARCH \`reg\`.

**Typical use:** content-keyed lookup in cache MSHR, per-flow tables, scoreboard tag CAM, or any design that today hand-rolls \`Vec<reg>\` + a comb match loop. Compose with \`linklist\` (CAM finds head index → linklist owns the chain) for content-keyed multi-list designs.

**Limitations of v1 (deferred to follow-ups):**
- No ternary (TCAM) kind --- exact match only.
- No \`value_type\` --- key only; pair with a \`ram\` indexed by \`search_first\` to recover an associated value.
- No replacement policy --- the user picks the index to write (typically a free-slot priority encoder driven by \`~entry_valid_r\`).
- No multi-cycle pipelined comparator --- a single combinational compare. Adequate for DEPTH ≤ 64; larger CAMs should pipeline manually for now.
- No multiple search ports --- instantiate two CAMs.

**13.0a Dual-Write Port (v2)**

Designs with two concurrent state-update streams --- the canonical example is a cache MSHR with simultaneous \`allocate\` (insert) and \`finalize\` (clear) --- need to commit two independent writes per cycle. A v1 CAM cannot express this without an external mux that serializes one of the writers. v2 adds an optional second write port:

```
cam Mshr_Addr_Cam_Dual
  param DEPTH: const = 32;
  param KEY_W: const = 10;

  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync, High>;

  // Port 1 (e.g. finalize/clear path)
  port write_valid: in Bool;
  port write_idx:   in UInt<5>;
  port write_key:   in UInt<10>;
  port write_set:   in Bool;

  // Port 2 (e.g. allocate/insert path) — wins on same-index conflict
  port write2_valid: in Bool;
  port write2_idx:   in UInt<5>;
  port write2_key:   in UInt<10>;
  port write2_set:   in Bool;

  port search_key:   in  UInt<10>;
  port search_mask:  out UInt<32>;
  port search_any:   out Bool;
  port search_first: out UInt<5>;
end cam Mshr_Addr_Cam_Dual
```

**Activation:** the four \`write2_*\` ports are optional and **all-or-nothing** --- declaring any one of them requires declaring all four. A CAM with only \`write_*\` is v1 single-write (no behavioral change).

**Conflict semantics:** when both \`write_valid\` and \`write2_valid\` are asserted on the same edge:
- **Different indices:** both writes commit independently.
- **Same index:** port 2 wins (last-write semantics --- the SV codegen processes port 1 then port 2 in the same \`always_ff\` block, so the port-2 assignment overwrites). Use this to encode "allocate beats finalize" or "set beats clear" --- pick which side maps to port 2 based on which should win the race in your design.

**13.0b Value Payload (v3)**

By default a cam stores only \`(valid, key)\` per slot --- callers that want an associated value typically pair the cam with a \`Vec\` indexed by \`search_first\`. v3 absorbs that pattern into the construct itself: an optional \`VAL_W\` param + \`write_value\` / \`read_value\` ports adds a parallel value array.

```
cam Tag_Value_Cam
  param DEPTH: const = 8;
  param KEY_W: const = 16;
  param VAL_W: const = 32;       // ← activates the value bundle

  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync, High>;

  port write_valid: in Bool;
  port write_idx:   in UInt<3>;
  port write_key:   in UInt<16>;
  port write_value: in UInt<32>;  // ← required when VAL_W is present
  port write_set:   in Bool;

  port search_key:   in  UInt<16>;
  port search_mask:  out UInt<8>;
  port search_any:   out Bool;
  port search_first: out UInt<3>;
  port read_value:   out UInt<32>; // ← required when VAL_W is present
end cam Tag_Value_Cam
```

**Activation:** \`VAL_W\`, \`write_value\`, and \`read_value\` are **all-or-nothing** --- declaring any one of them requires all three. With v2 dual-write, \`write2_value\` is also required. A cam without \`VAL_W\` keeps v1/v2 semantics (key-only); existing CAMs are byte-identical.

**Semantics:**
- **Storage:** internal \`entry_value_r [DEPTH]\` parallel to \`entry_key_r\`. Both reset to zero.
- **Write:** \`write_valid && write_set\` updates \`entry_key_r[write_idx]\` AND \`entry_value_r[write_idx]\` together. Clear (\`write_set=false\`) only invalidates --- the value is left as-is, but unreachable until the slot is re-set.
- **Read:** \`read_value = entry_value_r[search_first]\` --- combinational mux into the same priority-encoded slot the rest of the search-port outputs reference. **Caller must qualify with \`search_any\`**: when no entry matches, \`search_first\` reads as 0 and \`read_value\` reflects whatever's at slot 0 (typically stale or zero), so consumers should gate with \`if search_any\`.

**When to use:** any design that previously paired a cam with \`Vec<UInt<W>, DEPTH>\` indexed by \`cam.search_first\` --- TLBs (key=virtual page → value=physical page), MAC learning tables (key=MAC → value=port), scoreboards (key=tag → value=in-flight state), reservation stations.

**When not to use:** designs that need to read the value at an index *other* than \`search_first\` (e.g. designs that apply an external valid mask and re-priority-encode the result --- see [tests/cvdp/TLB.arch](tests/cvdp/TLB.arch) for an example where a flush-gated valid_bits AND'd with \`search_mask\` selects a different index than the cam's own \`search_first\`). Those designs should keep using a separate \`Vec\` indexed by their own hit_idx.

**13.1 CAM Kinds** *(aspirational --- not yet implemented)*

  ----------------------------------------------------------------------------------------------------------------------------------------------------------
  **kind**          **Match Semantics**                             **Don\'t-Care Bits**   **Typical Applications**
  ----------------- ----------------------------------------------- ---------------------- -----------------------------------------------------------------
  **binary**        Exact match only --- every key bit must match   No                     TLBs, MAC address tables, exact-match classifiers

  **ternary**       Each key bit may be 0, 1, or X (wildcard)       Yes                    Longest-prefix-match routing, firewall ACLs, packet classifiers

  **associative**   Exact match; lookup returns value directly      No                     Cache tag arrays, register rename tables, forwarding tables
  ----------------------------------------------------------------------------------------------------------------------------------------------------------

**13.2 Lookup Latency and Implementation**

The latency parameter is the number of clock cycles from lookup request assertion to resp_valid. The compiler uses this budget to select a comparator implementation:

  ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Latency Budget**   **Comparator Strategy**                                               **Area**                    **Fmax**   **Best For**
  -------------------- --------------------------------------------------------------------- --------------------------- ---------- -----------------------------------------------------------------
  **1 cycle**          Fully parallel --- all entries compared simultaneously in one clock   High (O(depth × \|key\|))   Moderate   Small CAMs (≤ 64 entries), critical-path TLBs

  **2 cycles**         Two-stage pipelined comparator tree --- half in each stage            Medium                      High       Medium CAMs (64--256 entries)

  **N cycles**         N-stage pipeline --- compiler partitions comparator tree evenly       Lower                       Highest    Large TCAMs (256--4096 entries)

  **banked**           Entries divided into B banks; one bank checked per cycle (rotating)   Lowest                      High       Very large CAMs where not all entries need checking every cycle
  ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------

> *⚑ The compiler always meets the declared latency exactly. If the requested latency is unachievable on the target technology given the key width and depth, it emits a compile-time error with the minimum achievable latency.*

**13.3 Binary CAM --- Exact Match**

+--------------------------------------------------------------------------------+
| *cam_binary.arch*                                                              |
|                                                                                |
| // TLB: 64-entry binary CAM mapping virtual page numbers to physical addresses |
|                                                                                |
| cam Tlb                                                                        |
|                                                                                |
| **param** DEPTH: **const** = 64;                                               |
|                                                                                |
| **param** VPN_W: **const** = 27; // virtual page number width (Sv39)           |
|                                                                                |
| **param** PPN_W: **const** = 44; // physical page number width                 |
|                                                                                |
| **port** clk: **in** Clock\<SysDomain\>;                                       |
|                                                                                |
| **port** rst: **in** Reset\<Sync\>;                                            |
|                                                                                |
| kind binary;                                                                   |
|                                                                                |
| **match**: first_match; // first_match \| all_matches                          |
|                                                                                |
| key_type: UInt\<VPN_W\>;                                                       |
|                                                                                |
| value_type: TlbEntry; // struct: PPN, flags, ASID, \...                        |
|                                                                                |
| // Replacement policy when CAM is full and a new entry is inserted             |
|                                                                                |
| replace: lru; // lru \| fifo \| random \| none                                 |
|                                                                                |
| op lookup                                                                      |
|                                                                                |
| latency: 1;                                                                    |
|                                                                                |
| **port** req_valid: **in** Bool;                                               |
|                                                                                |
| **port** req_key: **in** UInt\<VPN_W\>;                                        |
|                                                                                |
| **port** resp_valid: **out** Bool;                                             |
|                                                                                |
| **port** resp_hit: **out** Bool;                                               |
|                                                                                |
| **port** resp_index: **out** UInt\<\$clog2(DEPTH)\>;                           |
|                                                                                |
| **port** resp_value: **out** TlbEntry;                                         |
|                                                                                |
| **end** op lookup                                                              |
|                                                                                |
| op insert                                                                      |
|                                                                                |
| latency: 2;                                                                    |
|                                                                                |
| **port** req_valid: **in** Bool;                                               |
|                                                                                |
| **port** req_ready: **out** Bool;                                              |
|                                                                                |
| **port** req_key: **in** UInt\<VPN_W\>;                                        |
|                                                                                |
| **port** req_value: **in** TlbEntry;                                           |
|                                                                                |
| **port** resp_valid: **out** Bool;                                             |
|                                                                                |
| **port** resp_index: **out** UInt\<\$clog2(DEPTH)\>; // slot used              |
|                                                                                |
| **end** op insert                                                              |
|                                                                                |
| op invalidate                                                                  |
|                                                                                |
| latency: 1;                                                                    |
|                                                                                |
| **port** req_valid: **in** Bool;                                               |
|                                                                                |
| **port** req_index: **in** UInt\<\$clog2(DEPTH)\>;                             |
|                                                                                |
| **end** op invalidate                                                          |
|                                                                                |
| op invalidate_all                                                              |
|                                                                                |
| latency: 1;                                                                    |
|                                                                                |
| **port** req_valid: **in** Bool;                                               |
|                                                                                |
| **port** resp_valid: **out** Bool;                                             |
|                                                                                |
| **end** op invalidate_all                                                      |
|                                                                                |
| **port** **full**: **out** Bool;                                               |
|                                                                                |
| **port** **empty**: **out** Bool;                                              |
|                                                                                |
| **end** cam Tlb                                                                |
+--------------------------------------------------------------------------------+

**13.4 Ternary CAM --- Wildcard Match**

A TCAM stores a key and a mask per entry. During lookup, a key bit matches if the stored mask bit is X (don\'t-care) or if the stored key bit equals the lookup key bit. Entries are evaluated in priority order; the first matching entry wins unless all_matches is specified.

+-------------------------------------------------------------------------------+
| *cam_ternary.arch*                                                            |
|                                                                               |
| // IPv4 longest-prefix-match routing table                                    |
|                                                                               |
| cam RoutingTable                                                              |
|                                                                               |
| **param** DEPTH: **const** = 1024;                                            |
|                                                                               |
| **param** PREFIX_W: **const** = 32; // IPv4 address width                     |
|                                                                               |
| **port** clk: **in** Clock\<SysDomain\>;                                      |
|                                                                               |
| **port** rst: **in** Reset\<Sync\>;                                           |
|                                                                               |
| kind ternary;                                                                 |
|                                                                               |
| **match**: first_match; // priority-ordered; first hit wins (longest prefix)  |
|                                                                               |
| // TCAM key: the prefix bits to match                                         |
|                                                                               |
| // TCAM mask: X on don\'t-care bits (host portion of the prefix)              |
|                                                                               |
| key_type: UInt\<PREFIX_W\>;                                                   |
|                                                                               |
| mask_type: UInt\<PREFIX_W\>; // 1 = must match, 0 = don\'t-care               |
|                                                                               |
| value_type: RouteEntry; // struct: next_hop, port, metric, \...               |
|                                                                               |
| // Higher priority index = higher priority in first_match resolution          |
|                                                                               |
| priority: index_ascending; // index_ascending \| index_descending \| explicit |
|                                                                               |
| replace: none; // routing table managed explicitly by control plane           |
|                                                                               |
| op lookup                                                                     |
|                                                                               |
| latency: 2; // 1024 entries --- 2-stage pipelined comparator tree             |
|                                                                               |
| **port** req_valid: **in** Bool;                                              |
|                                                                               |
| **port** req_key: **in** UInt\<PREFIX_W\>;                                    |
|                                                                               |
| **port** resp_valid: **out** Bool;                                            |
|                                                                               |
| **port** resp_hit: **out** Bool;                                              |
|                                                                               |
| **port** resp_index: **out** UInt\<\$clog2(DEPTH)\>;                          |
|                                                                               |
| **port** resp_value: **out** RouteEntry;                                      |
|                                                                               |
| **end** op lookup                                                             |
|                                                                               |
| // TCAM insert: provide key, mask, value, and priority slot                   |
|                                                                               |
| op insert                                                                     |
|                                                                               |
| latency: 2;                                                                   |
|                                                                               |
| **port** req_valid: **in** Bool;                                              |
|                                                                               |
| **port** req_ready: **out** Bool;                                             |
|                                                                               |
| **port** req_key: **in** UInt\<PREFIX_W\>;                                    |
|                                                                               |
| **port** req_mask: **in** UInt\<PREFIX_W\>;                                   |
|                                                                               |
| **port** req_value: **in** RouteEntry;                                        |
|                                                                               |
| **port** req_index: **in** UInt\<\$clog2(DEPTH)\>; // explicit priority slot  |
|                                                                               |
| **port** resp_valid: **out** Bool;                                            |
|                                                                               |
| **end** op insert                                                             |
|                                                                               |
| op delete                                                                     |
|                                                                               |
| latency: 1;                                                                   |
|                                                                               |
| **port** req_valid: **in** Bool;                                              |
|                                                                               |
| **port** req_index: **in** UInt\<\$clog2(DEPTH)\>;                            |
|                                                                               |
| **end** op delete                                                             |
|                                                                               |
| // TCAM-specific: read back the stored key and mask at a given index          |
|                                                                               |
| op read_entry                                                                 |
|                                                                               |
| latency: 1;                                                                   |
|                                                                               |
| **port** req_valid: **in** Bool;                                              |
|                                                                               |
| **port** req_index: **in** UInt\<\$clog2(DEPTH)\>;                            |
|                                                                               |
| **port** resp_valid: **out** Bool;                                            |
|                                                                               |
| **port** resp_key: **out** UInt\<PREFIX_W\>;                                  |
|                                                                               |
| **port** resp_mask: **out** UInt\<PREFIX_W\>;                                 |
|                                                                               |
| **port** resp_value: **out** RouteEntry;                                      |
|                                                                               |
| **end** op read_entry                                                         |
|                                                                               |
| **port** occupancy: **out** UInt\<\$clog2(DEPTH+1)\>;                         |
|                                                                               |
| **end** cam RoutingTable                                                      |
+-------------------------------------------------------------------------------+

**13.5 Associative CAM --- Direct Value Return**

An associative CAM combines lookup and value retrieval in a single operation. It is the most common form in processor micro-architecture. The lookup key and its associated value are stored together; a hit returns the value directly without a separate RAM read.

+-------------------------------------------------------------------------------------+
| *cam_associative.arch*                                                              |
|                                                                                     |
| // Register rename table: maps architectural register numbers to physical registers |
|                                                                                     |
| cam RenameTable                                                                     |
|                                                                                     |
| **param** DEPTH: **const** = 128; // number of in-flight physical registers         |
|                                                                                     |
| **param** ARCH_W: **const** = 5; // architectural register number width (32 regs)   |
|                                                                                     |
| **param** PHYS_W: **const** = 7; // physical register number width (128 regs)       |
|                                                                                     |
| **port** clk: **in** Clock\<SysDomain\>;                                            |
|                                                                                     |
| **port** rst: **in** Reset\<Sync\>;                                                 |
|                                                                                     |
| kind associative;                                                                   |
|                                                                                     |
| **match**: first_match;                                                             |
|                                                                                     |
| key_type: UInt\<ARCH_W\>;                                                           |
|                                                                                     |
| value_type: UInt\<PHYS_W\>;                                                         |
|                                                                                     |
| replace: none; // rename table managed explicitly by rename stage                   |
|                                                                                     |
| // Two simultaneous lookups for rs1 and rs2 each cycle                              |
|                                                                                     |
| op lookup                                                                           |
|                                                                                     |
| latency: 1;                                                                         |
|                                                                                     |
| ports\[2\] req                                                                      |
|                                                                                     |
| **valid**: **in** Bool;                                                             |
|                                                                                     |
| key: **in** UInt\<ARCH_W\>;                                                         |
|                                                                                     |
| **end** ports                                                                       |
|                                                                                     |
| ports\[2\] resp                                                                     |
|                                                                                     |
| **valid**: **out** Bool;                                                            |
|                                                                                     |
| hit: **out** Bool;                                                                  |
|                                                                                     |
| value: **out** UInt\<PHYS_W\>;                                                      |
|                                                                                     |
| **end** ports                                                                       |
|                                                                                     |
| **end** op lookup                                                                   |
|                                                                                     |
| op insert                                                                           |
|                                                                                     |
| latency: 1;                                                                         |
|                                                                                     |
| **port** req_valid: **in** Bool;                                                    |
|                                                                                     |
| **port** req_ready: **out** Bool;                                                   |
|                                                                                     |
| **port** req_key: **in** UInt\<ARCH_W\>;                                            |
|                                                                                     |
| **port** req_value: **in** UInt\<PHYS_W\>;                                          |
|                                                                                     |
| **end** op insert                                                                   |
|                                                                                     |
| op delete_by_key                                                                    |
|                                                                                     |
| latency: 1;                                                                         |
|                                                                                     |
| **port** req_valid: **in** Bool;                                                    |
|                                                                                     |
| **port** req_key: **in** UInt\<ARCH_W\>;                                            |
|                                                                                     |
| **end** op delete_by_key                                                            |
|                                                                                     |
| op delete_by_index                                                                  |
|                                                                                     |
| latency: 1;                                                                         |
|                                                                                     |
| **port** req_valid: **in** Bool;                                                    |
|                                                                                     |
| **port** req_index: **in** UInt\<\$clog2(DEPTH)\>;                                  |
|                                                                                     |
| **end** op delete_by_index                                                          |
|                                                                                     |
| **end** cam RenameTable                                                             |
+-------------------------------------------------------------------------------------+

> ◈ Multi-port lookup (ports\[2\]) is a first-class feature of the cam op block --- the same ports\[\] syntax used in arbiter and regfile. The compiler replicates the comparator array once per lookup port. For a 2-port lookup with 128 entries and a 5-bit key, this is 2 × 128 comparators, all evaluated in parallel within one cycle.

**13.6 Multi-Table Shared Physical CAM**

Multiple logical CAM tables can share one physical CAM array --- the same multi-variable mapping pattern used in ram and linklist_pool. The compiler assigns non-overlapping index ranges to each logical table and generates per-table valid-bit arrays so lookups never cross table boundaries.

+--------------------------------------------------------------------+
| *cam_bank.arch*                                                    |
|                                                                    |
| // Shared TCAM for instruction TLB and data TLB.                   |
|                                                                    |
| // Physical CAM: 128 entries total.                                |
|                                                                    |
| // Compiler assigns:                                               |
|                                                                    |
| // itlb → indices 0 .. 63                                          |
|                                                                    |
| // dtlb → indices 64 .. 127                                        |
|                                                                    |
| cam_bank TlbBank                                                   |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| kind binary;                                                       |
|                                                                    |
| **match**: first_match;                                            |
|                                                                    |
| // Both tables share the same key and value types.                 |
|                                                                    |
| // The compiler generates a single comparator array of depth 128.  |
|                                                                    |
| key_type: UInt\<27\>; // virtual page number                       |
|                                                                    |
| value_type: TlbEntry;                                              |
|                                                                    |
| store                                                              |
|                                                                    |
| itlb: cam\<**depth** 64, replace lru\>;                            |
|                                                                    |
| dtlb: cam\<**depth** 64, replace lru\>;                            |
|                                                                    |
| **end** store                                                      |
|                                                                    |
| op itlb.lookup                                                     |
|                                                                    |
| latency: 1;                                                        |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **port** req_key: **in** UInt\<27\>;                               |
|                                                                    |
| **port** resp_valid: **out** Bool;                                 |
|                                                                    |
| **port** resp_hit: **out** Bool;                                   |
|                                                                    |
| **port** resp_value: **out** TlbEntry;                             |
|                                                                    |
| **end** op itlb.lookup                                             |
|                                                                    |
| op itlb.insert                                                     |
|                                                                    |
| latency: 2;                                                        |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **port** req_ready: **out** Bool;                                  |
|                                                                    |
| **port** req_key: **in** UInt\<27\>;                               |
|                                                                    |
| **port** req_value: **in** TlbEntry;                               |
|                                                                    |
| **port** resp_valid: **out** Bool;                                 |
|                                                                    |
| **end** op itlb.insert                                             |
|                                                                    |
| op dtlb.lookup                                                     |
|                                                                    |
| latency: 1;                                                        |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **port** req_key: **in** UInt\<27\>;                               |
|                                                                    |
| **port** resp_valid: **out** Bool;                                 |
|                                                                    |
| **port** resp_hit: **out** Bool;                                   |
|                                                                    |
| **port** resp_value: **out** TlbEntry;                             |
|                                                                    |
| **end** op dtlb.lookup                                             |
|                                                                    |
| op dtlb.insert                                                     |
|                                                                    |
| latency: 2;                                                        |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **port** req_ready: **out** Bool;                                  |
|                                                                    |
| **port** req_key: **in** UInt\<27\>;                               |
|                                                                    |
| **port** req_value: **in** TlbEntry;                               |
|                                                                    |
| **port** resp_valid: **out** Bool;                                 |
|                                                                    |
| **end** op dtlb.insert                                             |
|                                                                    |
| op itlb.invalidate_all                                             |
|                                                                    |
| latency: 1;                                                        |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **end** op itlb.invalidate_all                                     |
|                                                                    |
| op dtlb.invalidate_all                                             |
|                                                                    |
| latency: 1;                                                        |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **end** op dtlb.invalidate_all                                     |
|                                                                    |
| **end** cam_bank TlbBank                                           |
+--------------------------------------------------------------------+

> *⚑ A lookup on itlb only evaluates entries in the itlb index range (0--63). The compiler generates a range-masked hit-vector so dtlb entries never produce a false hit on an itlb lookup, and vice versa. This masking is zero-overhead --- it is absorbed into the valid-bit array of the comparator.*

**13.7 Match Policies**

  ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Policy**        **Returns**                                                              **Generated Hardware**                                           **Typical Use**
  ----------------- ------------------------------------------------------------------------ ---------------------------------------------------------------- ---------------------------------------------------
  **first_match**   Index and value of lowest-priority matching entry                        Priority encoder over hit vector                                 TLBs, routing (longest prefix = highest priority)

  **all_matches**   A hit_vec: Vec\<Bool, DEPTH\> --- one bit per entry                      Hit vector register; no priority encoder                         Firewall logging, multicast replication

  **priority**      Index and value of highest-priority matching entry (explicit ordering)   Priority encoder, compiler generates order from entry metadata   ACL rules with explicit priority levels
  ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------

**13.8 Replacement Policies**

  ---------------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Policy**   **Mechanism**                                         **Generated Hardware**                                   **Best For**
  ------------ ----------------------------------------------------- -------------------------------------------------------- -----------------------------------------
  **lru**      Evict least-recently-used entry on insert when full   LRU tracking list (uses linklist\<doubly\> internally)   TLBs, cache tag arrays

  **fifo**     Evict oldest-inserted entry                           Age counter per entry                                    Simple classifiers, approximate LRU

  **random**   Evict a pseudo-random entry                           LFSR                                                     Area-constrained designs, L1 caches

  **plru**     Pseudo-LRU tree approximation                         Binary tree of LRU bits                                  Large TLBs where true LRU is too costly

  **none**     No auto-eviction; insert fails when full              Valid-bit check only                                     Software-managed tables (routing, ACLs)
  ---------------------------------------------------------------------------------------------------------------------------------------------------------------------

> ◈ When replace: lru is selected, the compiler automatically instantiates a linklist\<doubly\> construct internally to manage the LRU ordering --- this is a clean example of first-class constructs composing with each other.

**13.9 Generated Hardware Summary**

For a cam of kind binary, depth D, key width K, value width V, and latency L, the compiler generates:

  -------------------------------------------------------------------------------------------------------------------------------
  **Generated Component**             **Size**                      **Notes**
  ----------------------------------- ----------------------------- -------------------------------------------------------------
  **Key storage RAM**                 D × K bits                    One key per entry; simple_dual for concurrent lookup+insert

  **Value storage RAM**               D × V bits                    Associated value; separate from key array for timing

  **Valid bit array**                 D × 1 bit                     Marks occupied entries; part of every comparator gate

  **Mask array (TCAM only)**          D × K bits                    Per-bit don\'t-care mask; absent for binary/associative

  **Comparator array**                D × K gates per lookup port   All entries compared in parallel within latency budget

  **Pipeline registers**              (L-1) stages                  Cut into comparator tree to meet latency; zero if L=1

  **Priority encoder**                \$clog2(D) bits               Reduces hit vector to index; one per match policy output

  **LRU linklist (if replace:lru)**   doubly-linked, depth D        Compiler-instantiated; tracks access order for eviction

  **Replacement controller FSM**      1 FSM                         Selects eviction candidate and writes new entry on insert
  -------------------------------------------------------------------------------------------------------------------------------

**13.10 cam vs ram vs linklist --- Choosing the Right Construct**

  ----------------------------------------------------------------------------------------------------------------------------------
                             **ram**                         **linklist**                       **cam**
  -------------------------- ------------------------------- ---------------------------------- ------------------------------------
  **Access model**           By address                      By handle (slot index)             By content (key match)

  **Search**                 O(N) --- must scan externally   O(N) --- traverse with predicate   O(1) --- parallel comparators

  **Key storage**            No --- caller manages           No                                 Yes --- stored alongside value

  **Dynamic alloc**          No                              Yes --- alloc/free                 Yes --- insert/evict

  **Don\'t-care matching**   No                              No                                 Yes --- TCAM only

  **Multi-port lookup**      Via multiple port decls         No                                 Yes --- ports\[N\] on op lookup

  **LRU tracking**           Manual                          Native --- kind doubly             Compiler-generated (replace: lru)

  **FPGA primitive**         BRAM / URAM                     BRAM + LUT logic                   LUT array (no dedicated primitive)

  **Area scaling**           O(depth)                        O(depth)                           O(depth × key_width) per port
  ----------------------------------------------------------------------------------------------------------------------------------

**14. First-Class Construct: crossbar**

A crossbar is a fully-connected N×M switch fabric. Any of the N input ports can be routed to any of the M output ports simultaneously, subject to the constraint that each output can accept at most one input per cycle. This is fundamentally different from an arbiter --- an arbiter selects among N requesters for one resource; a crossbar routes N streams to M destinations concurrently.

The compiler generates the per-output arbiters, the routing mux array, the input-side backpressure logic, and the optional virtual-channel buffers. The designer declares topology, data type, routing function, and arbitration policy.

**14.1 Declaration**

+------------------------------------------------------------------------------+
| *crossbar.arch*                                                              |
|                                                                              |
| // 4-input × 4-output crossbar for a 2D mesh NoC router                      |
|                                                                              |
| crossbar NoC4x4                                                              |
|                                                                              |
| **param** N: **const** = 4; // number of input ports                         |
|                                                                              |
| **param** M: **const** = 4; // number of output ports                        |
|                                                                              |
| **param** FLIT_W: **const** = 64; // data width per port                     |
|                                                                              |
| **port** clk: **in** Clock\<SysDomain\>;                                     |
|                                                                              |
| **port** rst: **in** Reset\<Sync\>;                                          |
|                                                                              |
| // Routing: input port declares destination as a tag in the data stream      |
|                                                                              |
| // The crossbar extracts the tag and steers the flit accordingly             |
|                                                                              |
| routing: by_tag;                                                             |
|                                                                              |
| tag_field: UInt\<\$clog2(M)\>; // high bits of each flit carry destination   |
|                                                                              |
| tag_offset: FLIT_W - \$clog2(M); // bit position of tag within flit          |
|                                                                              |
| // Per-output arbitration policy when multiple inputs target the same output |
|                                                                              |
| **policy**: round_robin;                                                     |
|                                                                              |
| // Optional: virtual channels per input port to avoid head-of-line blocking  |
|                                                                              |
| virtual_channels: 2;                                                         |
|                                                                              |
| ports\[N\] in_port                                                           |
|                                                                              |
| **valid**: **in** Bool;                                                      |
|                                                                              |
| **ready**: **out** Bool;                                                     |
|                                                                              |
| data: **in** UInt\<FLIT_W\>;                                                 |
|                                                                              |
| **end** ports                                                                |
|                                                                              |
| ports\[M\] out_port                                                          |
|                                                                              |
| **valid**: **out** Bool;                                                     |
|                                                                              |
| **ready**: **in** Bool;                                                      |
|                                                                              |
| data: **out** UInt\<FLIT_W\>;                                                |
|                                                                              |
| **end** ports                                                                |
|                                                                              |
| **end** crossbar NoC4x4                                                      |
+------------------------------------------------------------------------------+

**14.2 Routing Modes**

  -----------------------------------------------------------------------------------------------------------------------------
  **mode**        **How Destination is Determined**                            **Generated Hardware**
  --------------- ------------------------------------------------------------ ------------------------------------------------
  **by_tag**      Destination index encoded in a bit field of each flit        Tag extractor + mux per output port

  **by_table**    External routing table (cam) maps source+tag → output port   Tag extractor + cam lookup + mux

  **by_port**     Explicit per-input destination signal alongside the data     Dedicated dest port per input + mux

  **broadcast**   One input drives all outputs simultaneously                  Fanout + per-output backpressure AND reduction
  -----------------------------------------------------------------------------------------------------------------------------

**14.3 Structural Variants**

+-------------------------------------------------------------------------+
| *crossbar_variant.arch*                                                 |
|                                                                         |
| // Non-square: 8 inputs, 2 outputs --- concentrator topology            |
|                                                                         |
| crossbar MemConcentrator                                                |
|                                                                         |
| **param** N: **const** = 8;                                             |
|                                                                         |
| **param** M: **const** = 2;                                             |
|                                                                         |
| **param** W: **const** = 512;                                           |
|                                                                         |
| **port** clk: **in** Clock\<SysDomain\>;                                |
|                                                                         |
| **port** rst: **in** Reset\<Sync\>;                                     |
|                                                                         |
| routing: by_port;                                                       |
|                                                                         |
| **policy**: weighted\<8\'b11110000\>; // first 4 inputs weighted higher |
|                                                                         |
| ports\[N\] in_port                                                      |
|                                                                         |
| **valid**: **in** Bool;                                                 |
|                                                                         |
| **ready**: **out** Bool;                                                |
|                                                                         |
| data: **in** UInt\<W\>;                                                 |
|                                                                         |
| dest: **in** UInt\<\$clog2(M)\>; // explicit destination (by_port mode) |
|                                                                         |
| **end** ports                                                           |
|                                                                         |
| ports\[M\] out_port                                                     |
|                                                                         |
| **valid**: **out** Bool;                                                |
|                                                                         |
| **ready**: **in** Bool;                                                 |
|                                                                         |
| data: **out** UInt\<W\>;                                                |
|                                                                         |
| **end** ports                                                           |
|                                                                         |
| **end** crossbar MemConcentrator                                        |
+-------------------------------------------------------------------------+

> ◈ The compiler generates one arbiter instance (using the declared policy) per output port, plus an N-input mux per output. For N=8, M=2, this is 2 arbiters and 2 mux arrays --- all correctly wired and backpressure-connected.

**15. First-Class Construct: scoreboard**

A scoreboard tracks in-flight operations and their data dependencies. It decides whether a new operation can be issued (all source operands are ready) or must be stalled (a previous operation will write a needed operand). It is the central hazard-management unit of any pipelined or out-of-order design.

The designer declares the number of tracked entries, the number of simultaneous issue and writeback ports, and which hazard classes to detect. The compiler generates the dependency matrix, the ready-bit array, the issue gate logic, and the stall propagation signals.

**15.1 Hazard Classes**

  -------------------------------------------------------------------------------------------------------------------------
  **Hazard**       **Full Name**       **Condition**                                   **Default Action**
  ---------------- ------------------- ----------------------------------------------- ------------------------------------
  **RAW**          Read-After-Write    Consumer issued before producer writes back     Stall consumer until writeback

  **WAW**          Write-After-Write   Two writers to the same destination in flight   Stall second writer

  **WAR**          Write-After-Read    Writer issued before prior reader completes     Stall writer (only matters in OOO)

  **Structural**   Resource conflict   Two ops need the same functional unit           Stall later op
  -------------------------------------------------------------------------------------------------------------------------

**15.2 Declaration**

+---------------------------------------------------------------------------+
| *scoreboard.arch*                                                         |
|                                                                           |
| // Scoreboard for a 4-wide issue, 2-wide writeback in-order pipeline      |
|                                                                           |
| scoreboard IssueBoard                                                     |
|                                                                           |
| **param** ENTRIES: **const** = 32; // max in-flight operations            |
|                                                                           |
| **param** REG_W: **const** = 5; // register address width (32 arch regs)  |
|                                                                           |
| **param** ISSUE_W: **const** = 4; // simultaneous issue ports             |
|                                                                           |
| **param** WB_W: **const** = 2; // simultaneous writeback ports            |
|                                                                           |
| **port** clk: **in** Clock\<SysDomain\>;                                  |
|                                                                           |
| **port** rst: **in** Reset\<Sync\>;                                       |
|                                                                           |
| hazards: \[raw, waw\]; // detect RAW and WAW; WAR not needed for in-order |
|                                                                           |
| // Issue ports --- one per simultaneously-issued operation                |
|                                                                           |
| ports\[ISSUE_W\] issue                                                    |
|                                                                           |
| **valid**: **in** Bool;                                                   |
|                                                                           |
| **ready**: **out** Bool; // scoreboard grants or stalls                   |
|                                                                           |
| rs1_addr: **in** UInt\<REG_W\>;                                           |
|                                                                           |
| rs2_addr: **in** UInt\<REG_W\>;                                           |
|                                                                           |
| rd_addr: **in** UInt\<REG_W\>;                                            |
|                                                                           |
| rd_valid: **in** Bool; // does this op write a destination register?      |
|                                                                           |
| token: **out** UInt\<\$clog2(ENTRIES)\>; // scoreboard entry handle       |
|                                                                           |
| **end** ports                                                             |
|                                                                           |
| // Writeback ports --- mark an entry complete and release its destination |
|                                                                           |
| ports\[WB_W\] writeback                                                   |
|                                                                           |
| **valid**: **in** Bool;                                                   |
|                                                                           |
| token: **in** UInt\<\$clog2(ENTRIES)\>;                                   |
|                                                                           |
| **end** ports                                                             |
|                                                                           |
| // Flush: invalidate all entries (branch mispredict, exception)           |
|                                                                           |
| **port** flush_valid: **in** Bool;                                        |
|                                                                           |
| // Status                                                                 |
|                                                                           |
| **port** **full**: **out** Bool;                                          |
|                                                                           |
| **port** **empty**: **out** Bool;                                         |
|                                                                           |
| **end** scoreboard IssueBoard                                             |
+---------------------------------------------------------------------------+

**15.3 Scoreboard with Structural Hazards**

+-----------------------------------------------------------------------------+
| *scoreboard_ooo.arch*                                                       |
|                                                                             |
| // OOO scoreboard detecting all hazard types plus functional unit conflicts |
|                                                                             |
| scoreboard OooBoard                                                         |
|                                                                             |
| **param** ENTRIES: **const** = 64;                                          |
|                                                                             |
| **param** REG_W: **const** = 7; // 128 physical registers (post-rename)     |
|                                                                             |
| **param** ISSUE_W: **const** = 4;                                           |
|                                                                             |
| **param** WB_W: **const** = 4;                                              |
|                                                                             |
| **port** clk: **in** Clock\<SysDomain\>;                                    |
|                                                                             |
| **port** rst: **in** Reset\<Sync\>;                                         |
|                                                                             |
| hazards: \[raw, waw, war, structural\];                                     |
|                                                                             |
| // Functional unit availability --- structural hazard inputs                |
|                                                                             |
| **port** alu_free: **in** Bool;                                             |
|                                                                             |
| **port** mul_free: **in** Bool;                                             |
|                                                                             |
| **port** lsu_free: **in** Bool;                                             |
|                                                                             |
| **port** fpu_free: **in** Bool;                                             |
|                                                                             |
| ports\[ISSUE_W\] issue                                                      |
|                                                                             |
| **valid**: **in** Bool;                                                     |
|                                                                             |
| **ready**: **out** Bool;                                                    |
|                                                                             |
| rs1_addr: **in** UInt\<REG_W\>;                                             |
|                                                                             |
| rs2_addr: **in** UInt\<REG_W\>;                                             |
|                                                                             |
| rs3_addr: **in** UInt\<REG_W\>; // FMA third source                         |
|                                                                             |
| rd_addr: **in** UInt\<REG_W\>;                                              |
|                                                                             |
| rd_valid: **in** Bool;                                                      |
|                                                                             |
| fu_type: **in** FuType; // which functional unit needed                     |
|                                                                             |
| latency: **in** UInt\<4\>; // declared execution latency                    |
|                                                                             |
| token: **out** UInt\<\$clog2(ENTRIES)\>;                                    |
|                                                                             |
| **end** ports                                                               |
|                                                                             |
| ports\[WB_W\] writeback                                                     |
|                                                                             |
| **valid**: **in** Bool;                                                     |
|                                                                             |
| token: **in** UInt\<\$clog2(ENTRIES)\>;                                     |
|                                                                             |
| **end** ports                                                               |
|                                                                             |
| **port** flush_valid: **in** Bool;                                          |
|                                                                             |
| **port** **full**: **out** Bool;                                            |
|                                                                             |
| **end** scoreboard OooBoard                                                 |
+-----------------------------------------------------------------------------+

> *⚑ When latency: is provided per issue, the scoreboard automatically generates a countdown timer per entry and self-completes the entry when the timer expires --- eliminating the need for explicit writeback on fixed-latency operations.*

**16. First-Class Construct: reorder_buf**

A reorder buffer (ROB) is a circular buffer that allows operations to complete out-of-order while retiring their results strictly in-order. Entries are allocated at the tail in program order on issue, can be marked complete in any order as operations finish, and are committed from the head in order. The ROB is the commit stage of every out-of-order processor.

The Arch reorder_buf construct captures this circular, decoupled head/tail structure which cannot be expressed as a plain fifo. The designer declares the number of entries, the result payload type, the number of allocate and complete ports, and the commit policy. The compiler generates the circular index logic, the status array, the head/tail advancement logic, and the in-order commit gating.

**16.1 Declaration**

+------------------------------------------------------------------------------------+
| *rob.arch*                                                                         |
|                                                                                    |
| // ROB for a 4-wide issue, 2-wide commit OOO processor                             |
|                                                                                    |
| reorder_buf Rob                                                                    |
|                                                                                    |
| **param** DEPTH: **const** = 128; // max in-flight instructions                    |
|                                                                                    |
| **param** ALLOC_W: **const** = 4; // simultaneous allocation ports (= issue width) |
|                                                                                    |
| **param** COMMIT_W: **const** = 2; // simultaneous commit ports                    |
|                                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                                           |
|                                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                                |
|                                                                                    |
| // Payload stored per ROB entry --- whatever the commit stage needs                |
|                                                                                    |
| entry_type: RobEntry;                                                              |
|                                                                                    |
| // Allocation: reserve ROB slots for newly-issued instructions                     |
|                                                                                    |
| ports\[ALLOC_W\] alloc                                                             |
|                                                                                    |
| **valid**: **in** Bool;                                                            |
|                                                                                    |
| **ready**: **out** Bool;                                                           |
|                                                                                    |
| data: **in** RobEntry;                                                             |
|                                                                                    |
| token: **out** UInt\<\$clog2(DEPTH)\>; // ROB index --- carried through pipeline   |
|                                                                                    |
| **end** ports                                                                      |
|                                                                                    |
| // Complete: mark a slot done and write back its result                            |
|                                                                                    |
| // May arrive in any order                                                         |
|                                                                                    |
| ports\[ALLOC_W\] complete                                                          |
|                                                                                    |
| **valid**: **in** Bool;                                                            |
|                                                                                    |
| token: **in** UInt\<\$clog2(DEPTH)\>;                                              |
|                                                                                    |
| result: **in** RobEntry; // updated entry (result, exception flags, etc.)          |
|                                                                                    |
| **end** ports                                                                      |
|                                                                                    |
| // Commit: head entries that are complete retire in-order                          |
|                                                                                    |
| ports\[COMMIT_W\] commit                                                           |
|                                                                                    |
| **valid**: **out** Bool;                                                           |
|                                                                                    |
| data: **out** RobEntry;                                                            |
|                                                                                    |
| token: **out** UInt\<\$clog2(DEPTH)\>;                                             |
|                                                                                    |
| ack: **in** Bool; // downstream (regfile, store buffer) accepts commit             |
|                                                                                    |
| **end** ports                                                                      |
|                                                                                    |
| // Flush: squash all entries from a given token to the tail                        |
|                                                                                    |
| // Used on branch mispredict or exception                                          |
|                                                                                    |
| **port** flush_valid: **in** Bool;                                                 |
|                                                                                    |
| **port** flush_token: **in** UInt\<\$clog2(DEPTH)\>;                               |
|                                                                                    |
| // Status                                                                          |
|                                                                                    |
| **port** **full**: **out** Bool;                                                   |
|                                                                                    |
| **port** **empty**: **out** Bool;                                                  |
|                                                                                    |
| **port** occupancy: **out** UInt\<\$clog2(DEPTH+1)\>;                              |
|                                                                                    |
| **end** reorder_buf Rob                                                            |
+------------------------------------------------------------------------------------+

**16.2 Commit Policies**

  ----------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Policy**           **Behaviour**                                                                    **Use When**
  -------------------- -------------------------------------------------------------------------------- ----------------------------------------------------------
  **in_order**         Commit head entry only when it is marked complete; stall if head not done        Most OOO processors --- precise exception model required

  **speculative**      Commit head even if not complete; mark as speculative; confirm or squash later   Hardware transactional memory, speculative stores

  **exception_stop**   Stop committing at first entry with exception flag set; flush tail               Precise exception delivery --- default for RISC-V, x86
  ----------------------------------------------------------------------------------------------------------------------------------------------------------------

**16.3 ROB Entry Type**

+-----------------------------------------------------------------------+
| *rob_entry.arch*                                                      |
|                                                                       |
| // Typical ROB entry for an integer OOO pipeline                      |
|                                                                       |
| **struct** RobEntry                                                   |
|                                                                       |
| pc: UInt\<64\>, // program counter of the instruction                 |
|                                                                       |
| rd_addr: UInt\<7\>, // physical destination register                  |
|                                                                       |
| rd_valid: Bool, // does this inst write a register?                   |
|                                                                       |
| result: UInt\<64\>, // computed result value                          |
|                                                                       |
| complete: Bool, // has execution finished?                            |
|                                                                       |
| exception: Bool, // did this inst raise an exception?                 |
|                                                                       |
| exc_cause: UInt\<6\>, // exception code                               |
|                                                                       |
| store_ptr: UInt\<5\>, // index into store buffer, if applicable       |
|                                                                       |
| is_store: Bool,                                                       |
|                                                                       |
| is_branch: Bool,                                                      |
|                                                                       |
| mispredict: Bool, // branch was mispredicted                          |
|                                                                       |
| target_pc: UInt\<64\>, // correct PC after branch resolution          |
|                                                                       |
| **end** **struct** RobEntry                                           |
|                                                                       |
| // The reorder_buf compiler only stores and retrieves this struct.    |
|                                                                       |
| // It never inspects individual fields --- complete and exception are |
|                                                                       |
| // the only fields the ROB controller itself reads.                   |
+-----------------------------------------------------------------------+

> ◈ The ROB controller reads only the complete and exception fields internally. All other fields are stored opaquely and returned verbatim at commit time. This keeps the reorder_buf construct general --- it works for any pipeline by changing the entry_type.

**16.4 Connecting scoreboard and reorder_buf Together**

+---------------------------------------------------------------------+
| *ooo_frontend.arch*                                                 |
|                                                                     |
| // Typical OOO front-end: scoreboard gates issue; ROB orders commit |
|                                                                     |
| **module** OooFrontEnd                                              |
|                                                                     |
| **port** clk: **in** Clock\<SysDomain\>;                            |
|                                                                     |
| **port** rst: **in** Reset\<Sync\>;                                 |
|                                                                     |
| // \... other ports \...                                            |
|                                                                     |
| **inst** sb: OooBoard // scoreboard from §15                        |
|                                                                     |
| **clk \<- clk;                                            |
|                                                                     |
| **rst \<- rst;                                            |
|                                                                     |
| // issue port 0 connected to decode stage output                    |
|                                                                     |
| **issue\[0\].**valid** \<- dec_valid;                     |
|                                                                     |
| **issue\[0\].rs1_addr \<- dec_rs1;                        |
|                                                                     |
| **issue\[0\].rs2_addr \<- dec_rs2;                        |
|                                                                     |
| **issue\[0\].rd_addr \<- dec_rd;                          |
|                                                                     |
| **issue\[0\].rd_valid \<- dec_rd_en;                      |
|                                                                     |
| **issue\[0\].**ready** -\> can_issue;                     |
|                                                                     |
| **issue\[0\].token -\> sb_token;                          |
|                                                                     |
| // writeback from execution units                                   |
|                                                                     |
| **writeback\[0\].**valid** \<- ex0_done;                  |
|                                                                     |
| **writeback\[0\].token \<- ex0_token;                     |
|                                                                     |
| **flush_valid \<- **flush**;                              |
|                                                                     |
| **end** **inst** sb                                                 |
|                                                                     |
| **inst** rob: Rob                                                   |
|                                                                     |
| **clk \<- clk;                                            |
|                                                                     |
| **rst \<- rst;                                            |
|                                                                     |
| // allocate one ROB entry per issued instruction                    |
|                                                                     |
| **alloc\[0\].**valid** \<- can_issue;                     |
|                                                                     |
| **alloc\[0\].data \<- dec_rob_entry;                      |
|                                                                     |
| **alloc\[0\].token -\> rob_token;                         |
|                                                                     |
| // complete from execution units                                    |
|                                                                     |
| **complete\[0\].**valid** \<- ex0_done;                   |
|                                                                     |
| **complete\[0\].token \<- ex0_rob_token;                  |
|                                                                     |
| **complete\[0\].result \<- ex0_result;                    |
|                                                                     |
| // commit to architectural state                                    |
|                                                                     |
| **commit\[0\].**valid** -\> commit_valid;                 |
|                                                                     |
| **commit\[0\].data -\> commit_entry;                      |
|                                                                     |
| **commit\[0\].ack \<- retire_ack;                         |
|                                                                     |
| **flush_valid \<- **flush**;                              |
|                                                                     |
| **flush_token \<- flush_rob_token;                        |
|                                                                     |
| **end** **inst** rob                                                |
|                                                                     |
| **end** **module** OooFrontEnd                                      |
+---------------------------------------------------------------------+

**17. First-Class Construct: counter**

A counter is a first-class construct that captures the full variety of hardware counting patterns --- saturating, wrapping, up/down, gray-code, one-hot, and Johnson. Each mode has distinct synthesis implications that a raw reg block does not express. The compiler generates the correct arithmetic, encoding, and overflow/underflow detection for each mode, and catches impossible parameter combinations at compile time.

**17.1 Counter Modes**

  -----------------------------------------------------------------------------------------------------------------------------------------------
  **kind**       **Behaviour at Limit**                          **Encoding**   **Primary Use**
  -------------- ----------------------------------------------- -------------- -----------------------------------------------------------------
  **wrap**       Overflows back to 0 (or max)                    Binary         FIFOs, address generators, time slices

  **saturate**   Clamps at max (or 0) and holds                  Binary         Rate limiters, credit counters, performance monitors

  **gray**       Increments through Gray code sequence           Gray           CDC --- only one bit changes per increment; safe across domains

  **one_hot**    Single hot bit shifts through N positions       One-hot        State indicators, rotating selectors, low-power FSMs

  **johnson**    Shift-register ring --- 2N states from N bits   Johnson        Low-power clock dividers, phase generators
  -----------------------------------------------------------------------------------------------------------------------------------------------

**17.2 Declaration**

+--------------------------------------------------------------------------------------------+
| *counter.arch*                                                                             |
|                                                                                            |
| // Saturating credit counter --- clamps at 0 and MAX_CREDITS                               |
|                                                                                            |
| counter CreditCounter                                                                      |
|                                                                                            |
| **param** MAX: **const** = 64;                                                             |
|                                                                                            |
| **port** clk: **in** Clock\<SysDomain\>;                                                   |
|                                                                                            |
| **port** rst: **in** Reset\<Sync\>;                                                        |
|                                                                                            |
| **kind** saturate;                                                                         |
|                                                                                            |
| direction: up_down; // up \| down \| up_down                                               |
|                                                                                            |
| **init**: MAX; // reset value                                                              |
|                                                                                            |
| **port** inc: **in** Bool;                                                                 |
|                                                                                            |
| **port** dec: **in** Bool;                                                                 |
|                                                                                            |
| **port** value: **out** UInt\<\$clog2(MAX+1)\>;                                            |
|                                                                                            |
| **port** at_max: **out** Bool; // combinational: value == MAX                              |
|                                                                                            |
| **port** at_min: **out** Bool; // combinational: value == 0                                |
|                                                                                            |
| **end** counter CreditCounter                                                              |
|                                                                                            |
| // Gray-code counter for safe clock-domain crossing                                        |
|                                                                                            |
| counter GrayPtrCounter                                                                     |
|                                                                                            |
| **param** DEPTH: **const** = 256;                                                          |
|                                                                                            |
| **port** clk: **in** Clock\<WriteDomain\>;                                                 |
|                                                                                            |
| **port** rst: **in** Reset\<Async\>;                                                       |
|                                                                                            |
| **kind** gray;                                                                             |
|                                                                                            |
| direction: up;                                                                             |
|                                                                                            |
| **init**: 0;                                                                               |
|                                                                                            |
| **port** inc: **in** Bool;                                                                 |
|                                                                                            |
| **port** gray_value: **out** UInt\<\$clog2(DEPTH)\>; // safe to sample across domain       |
|                                                                                            |
| **port** bin_value: **out** UInt\<\$clog2(DEPTH)\>; // binary equivalent, same domain only |
|                                                                                            |
| **end** counter GrayPtrCounter                                                             |
+--------------------------------------------------------------------------------------------+

**17.3 One-Hot and Johnson Counters**

+--------------------------------------------------------------------------+
| *counter_onehot.arch*                                                    |
|                                                                          |
| // One-hot counter: exactly one bit active, shifts each cycle            |
|                                                                          |
| counter RoundRobinSel                                                    |
|                                                                          |
| **param** N: **const** = 8; // number of positions                       |
|                                                                          |
| **port** clk: **in** Clock\<SysDomain\>;                                 |
|                                                                          |
| **port** rst: **in** Reset\<Sync\>;                                      |
|                                                                          |
| **kind** one_hot;                                                        |
|                                                                          |
| direction: up;                                                           |
|                                                                          |
| **init**: 0; // start at position 0 (bit 0 hot)                          |
|                                                                          |
| **port** advance: **in** Bool;                                           |
|                                                                          |
| **port** sel: **out** Vec\<Bool, N\>; // one-hot selection vector        |
|                                                                          |
| **port** index: **out** UInt\<\$clog2(N)\>; // binary equivalent         |
|                                                                          |
| **end** counter RoundRobinSel                                            |
|                                                                          |
| // Johnson counter: 2N states from N flip-flops, glitch-free transitions |
|                                                                          |
| counter PhaseGen                                                         |
|                                                                          |
| **param** N: **const** = 4; // generates 8 phases                        |
|                                                                          |
| **port** clk: **in** Clock\<SysDomain\>;                                 |
|                                                                          |
| **port** rst: **in** Reset\<Sync\>;                                      |
|                                                                          |
| **kind** johnson;                                                        |
|                                                                          |
| direction: up;                                                           |
|                                                                          |
| **init**: 0;                                                             |
|                                                                          |
| **port** advance: **in** Bool;                                           |
|                                                                          |
| **port** phase: **out** UInt\<N\>; // Johnson-encoded phase              |
|                                                                          |
| **end** counter PhaseGen                                                 |
+--------------------------------------------------------------------------+

> *⚑ The compiler rejects impossible combinations at compile time --- for example, kind gray with direction: up_down is undefined (Gray codes only have a defined unidirectional sequence) and kind one_hot with saturate semantics is self-contradictory.*

**18. First-Class Construct: pqueue**

A hardware priority queue (pqueue) maintains a dynamic set of elements and provides O(log N) insert and O(1) extract of the minimum or maximum element. It is implemented as a pipelined binary heap in a RAM. The construct is fundamentally different from fifo (which has no ordering), linklist (which is sequentially ordered by insertion), and arbiter (which selects among fixed simultaneous requesters). Primary uses include hardware task schedulers, packet schedulers (WFQ, DRR, LSTF), and timer management units.

**18.1 Declaration**

+---------------------------------------------------------------------------+
| *pqueue.arch*                                                             |
|                                                                           |
| // Hardware min-heap task scheduler: 256 tasks, 32-bit priority key       |
|                                                                           |
| pqueue TaskScheduler                                                      |
|                                                                           |
| **param** DEPTH: **const** = 256;                                         |
|                                                                           |
| **param** KEY_W: **const** = 32; // priority key width                    |
|                                                                           |
| **param** DATA_W: **type** = TaskDescriptor;                              |
|                                                                           |
| **port** clk: **in** Clock\<SysDomain\>;                                  |
|                                                                           |
| **port** rst: **in** Reset\<Sync\>;                                       |
|                                                                           |
| order: min_first; // min_first \| max_first                               |
|                                                                           |
| // Insert: add an element with its priority key                           |
|                                                                           |
| // Latency: O(log2 DEPTH) cycles --- heap sift-up                         |
|                                                                           |
| op insert                                                                 |
|                                                                           |
| latency: \$clog2(DEPTH); // 8 cycles for depth 256                        |
|                                                                           |
| **port** req_valid: **in** Bool;                                          |
|                                                                           |
| **port** req_ready: **out** Bool;                                         |
|                                                                           |
| **port** req_key: **in** UInt\<KEY_W\>;                                   |
|                                                                           |
| **port** req_data: **in** DATA_W;                                         |
|                                                                           |
| **port** resp_valid: **out** Bool;                                        |
|                                                                           |
| **end** op insert                                                         |
|                                                                           |
| // Extract: remove and return the top element (min or max)                |
|                                                                           |
| // Latency: O(log2 DEPTH) cycles --- heap sift-down after removal         |
|                                                                           |
| op extract                                                                |
|                                                                           |
| latency: \$clog2(DEPTH);                                                  |
|                                                                           |
| **port** req_valid: **in** Bool;                                          |
|                                                                           |
| **port** req_ready: **out** Bool;                                         |
|                                                                           |
| **port** resp_valid: **out** Bool;                                        |
|                                                                           |
| **port** resp_key: **out** UInt\<KEY_W\>;                                 |
|                                                                           |
| **port** resp_data: **out** DATA_W;                                       |
|                                                                           |
| **end** op extract                                                        |
|                                                                           |
| // Peek: read the top element without removing it --- O(1), combinational |
|                                                                           |
| op **peek**                                                               |
|                                                                           |
| latency: 0;                                                               |
|                                                                           |
| **port** resp_key: **out** UInt\<KEY_W\>;                                 |
|                                                                           |
| **port** resp_data: **out** DATA_W;                                       |
|                                                                           |
| **end** op **peek**                                                       |
|                                                                           |
| // Update: change the priority key of an element already in the heap      |
|                                                                           |
| // Requires a handle returned at insert time                              |
|                                                                           |
| op update                                                                 |
|                                                                           |
| latency: \$clog2(DEPTH);                                                  |
|                                                                           |
| **port** req_valid: **in** Bool;                                          |
|                                                                           |
| **port** req_ready: **out** Bool;                                         |
|                                                                           |
| **port** req_handle: **in** UInt\<\$clog2(DEPTH)\>;                       |
|                                                                           |
| **port** req_new_key: **in** UInt\<KEY_W\>;                               |
|                                                                           |
| **port** resp_valid: **out** Bool;                                        |
|                                                                           |
| **end** op update                                                         |
|                                                                           |
| **port** **full**: **out** Bool;                                          |
|                                                                           |
| **port** **empty**: **out** Bool;                                         |
|                                                                           |
| **port** occupancy: **out** UInt\<\$clog2(DEPTH+1)\>;                     |
|                                                                           |
| **end** pqueue TaskScheduler                                              |
+---------------------------------------------------------------------------+

**18.2 Pipelining**

The latency of insert and extract is O(log₂ DEPTH) by the nature of heap sift operations. The compiler generates a pipelined sift controller that can accept a new request every cycle even while a sift is in progress, provided the new request does not conflict with an in-flight sift on the same heap path. The compiler generates the conflict detection logic automatically.

+--------------------------------------------------------------------------------------+
| *pqueue_pipelined.arch*                                                              |
|                                                                                      |
| // Pipelined insert: new insert accepted every cycle if no path conflict             |
|                                                                                      |
| op insert                                                                            |
|                                                                                      |
| latency: \$clog2(DEPTH);                                                             |
|                                                                                      |
| pipelined: true; // compiler generates sift-path conflict detection                  |
|                                                                                      |
| **port** req_valid: **in** Bool;                                                     |
|                                                                                      |
| **port** req_ready: **out** Bool;                                                    |
|                                                                                      |
| **port** req_key: **in** UInt\<KEY_W\>;                                              |
|                                                                                      |
| **port** req_data: **in** DATA_W;                                                    |
|                                                                                      |
| **port** resp_valid: **out** Bool;                                                   |
|                                                                                      |
| **port** resp_handle: **out** UInt\<\$clog2(DEPTH)\>; // heap slot for update/cancel |
|                                                                                      |
| **end** op insert                                                                    |
+--------------------------------------------------------------------------------------+

**18.3 Composite Priority Keys**

Real schedulers rarely use a single integer key. Arch allows struct types as priority keys with a declared comparison function.

+--------------------------------------------------------------------+
| *pqueue_composite.arch*                                            |
|                                                                    |
| // Packet scheduler key: deadline + flow_id for tie-breaking       |
|                                                                    |
| **struct** SchedKey                                                |
|                                                                    |
| deadline: UInt\<32\>,                                              |
|                                                                    |
| flow_id: UInt\<16\>,                                               |
|                                                                    |
| **end** **struct** SchedKey                                        |
|                                                                    |
| pqueue PacketSched                                                 |
|                                                                    |
| **param** DEPTH: **const** = 512;                                  |
|                                                                    |
| **param** KEY_W: **type** = SchedKey;                              |
|                                                                    |
| **param** DATA_W: **type** = PacketDescriptor;                     |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| order: min_first;                                                  |
|                                                                    |
| // Comparison function: primary key = deadline (ascending),        |
|                                                                    |
| // tie-break = flow_id (ascending)                                 |
|                                                                    |
| compare: **fn**(a: SchedKey, b: SchedKey) -\> Bool                 |
|                                                                    |
| a.deadline \< b.deadline **or**                                    |
|                                                                    |
| (a.deadline == b.deadline **and** a.flow_id \< b.flow_id)          |
|                                                                    |
| **end** **fn**;                                                    |
|                                                                    |
| op insert                                                          |
|                                                                    |
| latency: \$clog2(DEPTH);                                           |
|                                                                    |
| pipelined: true;                                                   |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **port** req_ready: **out** Bool;                                  |
|                                                                    |
| **port** req_key: **in** SchedKey;                                 |
|                                                                    |
| **port** req_data: **in** PacketDescriptor;                        |
|                                                                    |
| **port** resp_valid: **out** Bool;                                 |
|                                                                    |
| **port** resp_handle: **out** UInt\<\$clog2(DEPTH)\>;              |
|                                                                    |
| **end** op insert                                                  |
|                                                                    |
| op extract                                                         |
|                                                                    |
| latency: \$clog2(DEPTH);                                           |
|                                                                    |
| **port** req_valid: **in** Bool;                                   |
|                                                                    |
| **port** req_ready: **out** Bool;                                  |
|                                                                    |
| **port** resp_valid: **out** Bool;                                 |
|                                                                    |
| **port** resp_key: **out** SchedKey;                               |
|                                                                    |
| **port** resp_data: **out** PacketDescriptor;                      |
|                                                                    |
| **end** op extract                                                 |
|                                                                    |
| op **peek**                                                        |
|                                                                    |
| latency: 0;                                                        |
|                                                                    |
| **port** resp_key: **out** SchedKey;                               |
|                                                                    |
| **port** resp_data: **out** PacketDescriptor;                      |
|                                                                    |
| **end** op **peek**                                                |
|                                                                    |
| **port** **empty**: **out** Bool;                                  |
|                                                                    |
| **port** **full**: **out** Bool;                                   |
|                                                                    |
| **end** pqueue PacketSched                                         |
+--------------------------------------------------------------------+

> ◈ The compare function is a pure combinational expression over the key type. The compiler uses it as the comparison gate at every level of the heap, generating the correct comparator hardware throughout the sift controller. It may reference any field of the key struct and any arithmetic operator.

**18.4 Generated Hardware**

  ----------------------------------------------------------------------------------------------------------------------------------------
  **Component**              **Implementation**                         **Notes**
  -------------------------- ------------------------------------------ ------------------------------------------------------------------
  **Heap storage RAM**       simple_dual, DEPTH × (KEY_W + DATA_W)      Stores key+data per node; index 0 = root

  **Handle→index table**     cam\<associative\>                         Maps user handle to current heap position; updated on every sift

  **Sift-up controller**     Pipeline FSM, log₂(DEPTH) stages           Executes insert and bubble-up

  **Sift-down controller**   Pipeline FSM, log₂(DEPTH) stages           Executes extract and trickle-down

  **Comparator**             Combinational, generated from compare fn   One instance per heap level

  **Conflict detector**      Bitmask of active sift paths               Blocks pipelined requests that share a heap path

  **Occupancy counter**      counter\<wrap\>                            Tracks current size; drives full/empty
  ----------------------------------------------------------------------------------------------------------------------------------------

**18a. First-Class Sub-Construct: handshake_channel (inside bus)**

> **Keyword rename (v0.44.0):** the opening/closing keyword is `handshake_channel`. The legacy `handshake` keyword still parses and emits a deprecation warning (silence with `ARCH_NO_DEPRECATIONS=1`); it will be removed in v0.45.0. The rename aligns this sub-construct with its siblings `credit_channel` and `tlm_method` under the unified `bus` umbrella (see `doc/archive/plan_bus_unification.md`). Semantics are unchanged.

`handshake_channel` collapses the valid/ready/payload vocabulary that dominates every on-chip interface — AXI/APB/AHB/Avalon, streaming pipelines, async GALS bridges — into one declaration per channel. It is a **compile-time sum type**: a single keyword names the *payload role*, a variant name selects the flow-control shape, and the compiler synthesizes the flat individual-wire port declarations with their directions derived mechanically. The user never flips individual wires by hand, so the dominant "I flipped valid and ready" bug class is eliminated by construction.

`handshake` is only valid inside a `bus` body. To expose a single-channel handshake-shaped interface from a module, define a one-handshake bus and attach it as an ordinary bus port.

**18a.1 Syntax**

```
bus BusAxiLite
  param ADDR_W: const = 32;
  param DATA_W: const = 32;

  handshake_channel aw: send kind: valid_ready
    addr: UInt<ADDR_W>;
    prot: UInt<3>;
  end handshake_channel aw

  handshake_channel w: send kind: valid_ready
    data: UInt<DATA_W>;
    strb: UInt<DATA_W/8>;
  end handshake_channel w

  handshake_channel b: receive kind: valid_ready
    resp: UInt<2>;
  end handshake_channel b
end bus BusAxiLite
```

Grammar:
```
HandshakeBlock := 'handshake_channel' Ident ':' Role 'kind' ':' Variant NEWLINE
                    (Ident ':' TypeExpr ';')*
                  'end' 'handshake_channel' Ident
Role           := 'send' | 'receive'
Variant        := 'valid_ready' | 'valid_only' | 'ready_only'
                | 'valid_stall' | 'req_ack_4phase' | 'req_ack_2phase'
```

**Role keywords are `send` / `receive`, not `in` / `out`.** The keyword names the *payload role*; individual control signals flow in both directions regardless. `send` means "this side produces the payload (drives valid/req and payload, receives ready/ack)." Using wire-direction keywords here would force the reader to remember a disambiguation that doesn't exist for scalar port declarations.

When the containing bus is attached as `target` at a module port, every control and payload signal flips — a `send` channel on the initiator becomes a `receive` channel on the target. No extra machinery; this uses the existing bus perspective flip.

**18a.2 Variant Catalog**

Each variant produces a different set of flattened ports. Below, `X_` prefix is the channel name and payload direction follows the role:

  -----------------------------------------------------------------------------------------------
  **Variant**          **Control signals (send side)**                  **Used for**
  -------------------- ------------------------------------------------ -------------------------
  `valid_ready`        `X_valid: out`, `X_ready: in`                    AMBA AXI/ACE; general
                                                                        on-chip streaming with
                                                                        bidirectional backpressure

  `valid_only`         `X_valid: out`                                   Strobes, interrupts,
                                                                        FIFO-fronted datapaths

  `ready_only`         `X_ready: in`                                    Pull-model; combinational
                                                                        register file read port

  `valid_stall`        `X_valid: out`, `X_stall: in`                    Pipeline interlock where
                                                                        "stall" is the natural
                                                                        signal

  `req_ack_4phase`     `X_req: out`, `X_ack: in`                        Async / GALS bridge;
                                                                        return-to-zero handshake

  `req_ack_2phase`     `X_req: out`, `X_ack: in`                        Async / GALS; low-
                                                                        transition-count NRZ
  -----------------------------------------------------------------------------------------------

Payload fields emit as `X_<field>: <role-dir> <type>;` — same direction as the channel's payload flow.

**18a.3 Timing Semantics**

Per-variant cycle-grid reference (`H` = high, `.` = low, `^` = transfer on rising edge):

```
valid_ready — transfer when (valid && ready):
  cycle:    0 1 2 3 4 5
  valid:    . H H H H .
  ready:    . . H . H .
  payload:  X A A A A X
  fire:         ^   ^

valid_only — every cycle with valid=H is a transfer:
  cycle:    0 1 2 3 4
  valid:    . H . H .
  payload:  X A X B X
  fire:       ^   ^

req_ack_4phase — one transfer per req/ack rise-fall round trip:
  cycle:    0 1 2 3 4 5
  req:      . H H H . .
  ack:      . . H H . .
  payload:  X A A A X X
  fire:         ^
```

Canonical references: ARM IHI 0022 (AMBA AXI/ACE) for `valid_ready`; Sparsø & Furber, *Principles of Asynchronous Circuit Design* ch. 2 for the req/ack variants; Intel Avalon streaming simplified mode for `valid_only`.

**18a.4 Auto-Emitted Protocol Assertions (Tier 2)**

Every module that has a bus port whose bus contains one or more handshakes gets per-variant concurrent SVA assertions emitted at the bottom of the generated SV, wrapped in `synopsys translate_off/on`:

  --------------------------------------------------------------------------------------------------
  **Variant**          **Label**                                      **Property**
  -------------------- ---------------------------------------------- ------------------------------
  `valid_ready`        `_auto_hs_<port>_<ch>_valid_stable`            `(valid && !ready) \|=> valid`

  `valid_stall`        `_auto_hs_<port>_<ch>_valid_stable_while_stall` `(valid && stall) \|=> valid`

  `req_ack_4phase`     `_auto_hs_<port>_<ch>_req_holds_until_ack`     `(req && !ack) \|=> req`

  `req_ack_2phase`     `_auto_hs_<port>_<ch>_req_toggles_only_when_idle` `(req != $past(req)) \|-> ($past(req) == $past(ack))`

  `req_ack_2phase`     `_auto_hs_<port>_<ch>_ack_toggles_only_when_pending` `(ack != $past(ack)) \|-> ($past(req) != $past(ack))`
  --------------------------------------------------------------------------------------------------

`valid_only` and `ready_only` parse + expand ports correctly but emit no Tier-2 assertion because they lack a valid/backpressure signal pair to constrain. Modules without a Clock port skip assertion emission.

Verified end-to-end against Verilator 5.034 `--assert` (violating TB trips, clean TB silent) and EBMC 5.11 (unconstrained input → REFUTED; constrained wrapper → PROVED up to the chosen bound).

**18a.5 Payload Correctness (Tier 1.5)**

Two stages catch the two bug classes adjacent to protocol timing:

- **Producer bug — valid asserted, payload never driven.** At `arch sim` with `--inputs-start-uninit`, every flattened bus input has an uninit shadow bit (#23). For handshake payload signals, the shadow-bit warning is gated on the channel's valid/req, or on `req != ack` for `req_ack_2phase` — so the legitimate "TB hasn't driven valid yet, payload doesn't matter" case stays silent while the real bug ("valid high, payload never `set_`'d") fires.

- **Consumer bug — payload read without checking valid.** At `arch check`, a compile-time lint warns when any read of `<port>.<payload_field>` is not inside the variant guard (`if <port>.<valid>`, `if <port>.<req>`, or `if <port>.<req> != <port>.<ack>` for `req_ack_2phase`). The guard is recognized directly or as an AND-conjunct of the if-condition; let-binding indirection is not yet traced (known false-positive source). `ready_only` is exempt from the lint (no valid signal exists).

**18a.6 Conditional Payload Fields**

Inside a `handshake` payload block, `generate_if COND ... end generate_if` branches conditionally include payload fields based on the port-site param map. Same evaluator as bus-level `generate_if` (truthy-if-nonzero for bare idents / literals; comparison and `and`/`or` supported). This lets one bus definition parameterize optional signals:

```
bus BusAxiStream
  param DATA_W:   const = 32;
  param USE_LAST: const = 1;
  param ID_W:     const = 0;

  handshake t: send kind: valid_ready
    data: UInt<DATA_W>;
    generate_if USE_LAST
      last: Bool;
    end generate_if
    generate_if ID_W > 0
      id: UInt<ID_W>;
    end generate_if
  end handshake t
end bus BusAxiStream
```

Users pick toggles at the port site:
```
port m_axis: initiator BusAxiStream<DATA_W=32, USE_LAST=1, ID_W=4>;   // t_last + t_id present
port slim:   initiator BusAxiStream<DATA_W=8, USE_LAST=0>;            // t_last absent
```

v1 scope: nested `generate_if` inside a payload branch is a compile error. A handshake with payload `generate_if` also cannot itself live inside a bus-level `generate_if` (same error class).

**18a.7 Not Covered**

- **Stateful protocols** (credit-based flow control, PCIe credit accounting). These are not variants of `handshake_channel`; they belong in the sibling `credit_channel` sub-construct (see §18c) because they imply the compiler owns counter + credit-return logic, not just port shape.
- **Handshake at the module port level directly.** Valid only inside a `bus` body. A single-channel interface is expressed by a one-handshake bus declaration plus an ordinary bus port.

**18c. First-Class Sub-Construct: credit_channel (inside bus)**

`credit_channel` carries stateful credit-based flow control as a bus sub-construct, sibling to `handshake_channel`. The compiler owns three pieces of hardware per channel: the sender-side credit counter, the receiver-side FIFO, and the protocol wires between them — so users get a one-line declaration for what is otherwise 150+ lines of hand-rolled valid/data/credit plumbing and the attendant off-by-one bugs. Arch build emits the counter, the FIFO, and the Tier-2 protocol SVA automatically; there is no standalone form, credit channels always nest inside a `bus`.

**18c.1 Declaration**

```
bus DmaCh
  credit_channel data: send
    param T:                   type  = UInt<64>;
    param DEPTH:               const = 8;
    param CAN_SEND_REGISTERED: const = 0;   // optional timing-relief flop
  end credit_channel data
end bus DmaCh
```

Grammar:
```
CreditChannelBlock := 'credit_channel' Ident ':' Role NEWLINE
                        ParamDecl*
                      'end' 'credit_channel' Ident
Role               := 'send' | 'receive'
```

Knobs:
- `T` — payload type. Use a struct for multi-field payloads (same pattern as `fifo`).
- `DEPTH` — buffer depth and initial credit pool. Must be ≥ 1.
- `CAN_SEND_REGISTERED` — `0` (default) makes `can_send` combinational off the counter. `1` flops it off the *next-state* counter (option b — full throughput preserved; fan-out comes off a register so the combinational critical path of downstream logic ends at the flop input). Use when the can_send fan-out is timing-critical.

**18c.2 Wire protocol**

Each credit_channel flattens at the bus port into three signals. Directions below are from the initiator perspective; the `target` bus-port flip inverts them. **Source-level access uses dotted form only** — `port.<ch>.send_valid`, `port.<ch>.send_data`, `port.<ch>.credit_return`. The underscored form (`port.<ch>_send_valid`) is rejected with a suggestion to switch to dots; SV-level wire names retain underscores (`<port>_<ch>_send_valid`) since SV has no nested namespacing.

| Source access | SV wire | Direction | Driver |
|---|---|---|---|
| `port.<ch>.send_valid` | `<port>_<ch>_send_valid` | initiator → target | user's comb (sender) |
| `port.<ch>.send_data` | `<port>_<ch>_send_data` | initiator → target | user's comb (sender) |
| `port.<ch>.credit_return` | `<port>_<ch>_credit_return` | target → initiator | user's comb (receiver) |

The user-driven `credit_return` signal has a dual role: it tells the sender to increment its counter *and* tells the receiver's FIFO to dequeue. One signal, one decision point, no double-bookkeeping.

**18c.3 Method dispatch (read side)**

Inside a module that owns a credit_channel port, these expressions resolve to the compiler-synthesized state:

| Expression | Available on | Resolves to |
|---|---|---|
| `port.ch.can_send` | sender | `__<port>_<ch>_can_send` (combinational or flopped per `CAN_SEND_REGISTERED`) |
| `port.ch.valid` | receiver | FIFO occupancy ≠ 0 |
| `port.ch.data` | receiver | FIFO front |

Attempts to access the wrong side produce a normal unknown-field error at typecheck.

**18c.4 Statement sugar (write side)**

Inside a comb or seq block, four method-call statements desugar to wire drives. The first pair drives the channel; the second pair sets it idle (the typical "default to idle, override on action" pattern):

| Sugar | Desugars to |
|---|---|
| `port.ch.send(x);` | `port.ch.send_valid = 1; port.ch.send_data = x;` |
| `port.ch.pop();` | `port.ch.credit_return = 1;` |
| `port.ch.no_send();` | `port.ch.send_valid = 0; port.ch.send_data = 0;` |
| `port.ch.no_pop();` | `port.ch.credit_return = 0;` |

Pattern:
```
comb
  out.ch.no_send();          // default: nothing this cycle
  if out.ch.can_send and have_data
    out.ch.send(payload);    // override: drive a flit
  end if
end comb
```

Manual dotted writes (`port.ch.send_valid = ...;`) are also accepted for cases where the conditional is on the value rather than a clean default-vs-override (e.g. arbiter-style `send_valid = (winner != 0)`).

**18c.5 Canonical pattern**

```
bus NocChannel
  credit_channel flits: send
    param T:     type  = UInt<64>;
    param DEPTH: const = 8;
  end credit_channel flits
end bus NocChannel

module NocProducer
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port out: initiator NocChannel;
  reg seq_no: UInt<64> reset rst => 0;
  comb
    out.flits.no_send();
    if out.flits.can_send
      out.flits.send(seq_no);
    end if
  end comb
  seq on clk rising
    if out.flits.can_send
      seq_no <= (seq_no + 1).trunc<64>();
    end if
  end seq
end module NocProducer

module NocConsumer
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port incoming: target NocChannel;
  port last_seq: out pipe_reg<UInt<64>, 1> reset rst => 0;
  comb
    incoming.flits.no_pop();
    if incoming.flits.valid
      incoming.flits.pop();
    end if
  end comb
  seq on clk rising
    if incoming.flits.valid
      last_seq@1 <= incoming.flits.data;
    end if
  end seq
end module NocConsumer
```

**18c.6 Auto-emitted SVA (Tier 2)**

Labels follow `_auto_cc_<port>_<ch>_<rule>`, wrapped in `synopsys translate_off/on`. Consumed by Verilator `--assert`, EBMC, and SymbiYosys just like the existing handshake and bounds labels.

- Sender: `credit_bounds` — `__<port>_<ch>_credit <= DEPTH`.
- Sender: `send_requires_credit` — `send_valid |-> credit > 0`.
- Receiver: `credit_return_requires_buffered` — `credit_return |-> __<port>_<ch>_valid`.

The cross-module occupancy invariant (`occupancy == DEPTH - credit`) is deferred — it needs a hierarchical-formal harness. Available in the same validation path once that lands.

**18c.7 Not covered in v1**

- Cross-clock-domain credit channels (v2 — needs gray-coded counters).
- Credit-return batching (v1 is 1-pop = 1-return).
- Multi-initiator (point-to-point only; many-to-one composes via `arbiter`).
- Runtime-parameterizable depth (DEPTH is compile-time const).
- `arch sim --pybind --test` simulation on `pipeline` / `thread` / `arbiter` constructs carrying credit_channel ports — the C++ mirror currently lives in the `module` emitter path. `module`-based designs simulate correctly; the other construct emitters will inherit the same hook when a concrete need surfaces.

Full design history and the broader roadmap are in `doc/archive/plan_credit_channel.md` and `doc/archive/plan_bus_unification.md`.

**18d. First-Class Sub-Construct: tlm_method (inside bus)**

`tlm_method` nests inside a `bus` body and declares a transaction-level method that initiator modules *call* and target modules *implement*. The current compiler supports `blocking` and a tagged out-of-order subset (`out_of_order tags N`). Pipelined / burst / `Future<T>` APIs are not part of the current language surface.

TLM call sites are deliberately restricted to `thread` bodies. An initiator call is legal only as the direct RHS of a thread assignment (`dst <= port.method(args);`) or as a nonblocking RHS-fork issue (`dst <= fork port.method(args);`). TLM calls are not general expressions and are rejected in `comb`, `seq`, module-level `let`, module-local `function`, `pipeline`, and `fsm` contexts.

TLM calls are legal inside initiator `for` loops and `if`/`elsif`/`else` branches when the call is a serialized direct blocking assignment. Literal-bounded loops are unrolled before TLM lowering; non-literal/runtime loops lower to a generated loop counter plus request/response issue/wait states. Conditional branches lower to branch and join states, so only the selected branch issues its TLM calls before control rejoins. For independent compile-time worker replication or multiple outstanding requests, use `generate_for` worker threads or RHS-fork groups.

**18d.1 Declaration**

```
bus Mem
  tlm_method read(addr: UInt<32>) -> UInt<64>: blocking;
  tlm_method read_ooo(addr: UInt<32>) -> UInt<64>: out_of_order tags 2;
  tlm_method write(addr: UInt<32>, data: UInt<64>) -> Bool: blocking;
  tlm_method poke(addr: UInt<32>): blocking;     // void — no ret clause
end bus Mem
```

Grammar:
```
TlmMethod := 'tlm_method' Ident '(' ArgList ')' ('->' TypeExpr)? ':' Mode ';'
ArgList   := (Ident ':' TypeExpr (',' Ident ':' TypeExpr)*)?
Mode      := 'blocking'
           | 'out_of_order' 'tags' ConstExpr
```

Rules: args flow initiator → target only (no per-arg `out` keyword; multi-value returns pack into a struct as the ret type). Call sites and method bodies live inside a `thread` block.

**18d.2 Wire protocol**

Each method flattens to two handshake-shaped channels. Directions below are from the initiator perspective; the `target` bus-port flip inverts them uniformly.

| Signal | Direction | Driver |
|---|---|---|
| `<name>_req_valid` | initiator → target | initiator |
| `<name>_<arg>` (per arg) | initiator → target | initiator |
| `<name>_req_ready` | target → initiator | target |
| `<name>_rsp_valid` | target → initiator | target |
| `<name>_rsp_data` | target → initiator | target *(omitted for void)* |
| `<name>_rsp_ready` | initiator → target | initiator |

For `out_of_order tags N`, each method also flattens `<name>_req_tag` (initiator → target) and `<name>_rsp_tag` (target → initiator). The compiler assigns tags to workers and routes responses by `rsp_tag`.

Indexed target lanes arbitrate the shared response channel before driving
`<name>_rsp_valid`, `<name>_rsp_data`, and `<name>_rsp_tag`. By default the
response mux uses priority order. To choose the arbitration policy, declare a
module-scope resource and wrap the target lane's `return` in a matching
`lock` block:

```
resource read_rsp_ch: mutex<round_robin>;

generate_for t in 0..3
  thread s.read[t](addr) on clk rising, rst high
    lock read_rsp_ch
      return data_for_tag[t];
    end lock read_rsp_ch
  end thread s.read
end generate_for
```

The lock marks the response/data channel ownership point; the compiler strips
that lock from the per-lane body and uses the resource policy for the generated
response arbiter. All indexed target lanes for one method must use the same
response resource when any lane names one.

Struct return payloads are supported, including structs that contain fixed-size `Vec<T, N>` fields. This is the recommended v1 pattern for responses that need payload plus status metadata, for example `data`, returned `len`, and a response/error code. Fixed-size `Vec<T, N>` return payloads flatten as static hardware on `<name>_rsp_data`; for bounded burst-like transactions with variable runtime length, pass the requested length as an ordinary method arg and return either a maximum-size vector or a bounded response struct. `<name>_rsp_data` follows the same struct+Vec bit layout as any other struct-typed signal — see §3.1's `Vec<T,N>` / `struct S` rows — so a HARC-side driver decoding `<name>_rsp_data` bit-for-bit and an ARCH-side consumer reading the struct's named fields agree by construction.

```
struct BoundedVecResp32x4
  data: Vec<UInt<32>, 4>;
  len: UInt<3>;
  resp: UInt<2>;
end struct BoundedVecResp32x4

bus DmaMem
  tlm_method read_burst(addr: UInt<32>, len: UInt<3>) -> BoundedVecResp32x4: out_of_order tags 2;
end bus DmaMem
```

This is not the deferred first-class `burst` mode: the vector size is still compile-time static, and consumers must use the returned `len` / `resp` fields to handle short, long, or error responses. A one-initiator/four-target router with router-owned decode-error response is covered by `tests/axi_dma_tlm/TlmOneToManyResp.arch`.

**18d.3 Target-side implementation**

The target implements each method as a `thread` whose name is the dotted `port.method` path. The body runs once per received request; arg names are bound as thread-local references to the incoming request payload.

```
module MemTarget
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port s:   target Mem;
  port ready: in Bool;
  thread s.read(addr) on clk rising, rst high
    wait until ready;
    return (addr +% 64'h0).trunc<64>();   // example ret computation
  end thread s.read
end module MemTarget
```

Lowering: entry state waits for `req_valid` and latches args; each user `wait until` introduces a new state; a single terminal `return expr;` drives `rsp_valid + rsp_data` and waits for `rsp_ready` before looping back to entry.

**18d.4 Initiator-side call**

Call sites appear as the direct right-hand side of a non-blocking assign inside a thread body:

```
module Initiator
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port m:   initiator Mem;
  reg   d0: UInt<64> reset rst => 0;
  reg   d1: UInt<64> reset rst => 0;
  thread driver on clk rising, rst high
    d0 <= m.read(32'h1000);
    d1 <= m.read(32'h1004);
  end thread driver
end module Initiator
```

Each single-thread call lowers to a two-state issue + wait-response sequence. `d <= m.read(...) + 1;` (composed RHS) is rejected with a targeted error — the call must be the direct RHS.

Multiple direct workers may call the same method as a cohort. Supported shapes are:

- Multiple named worker threads, each with exactly one direct call assignment.
- `generate_for` worker threads.
- One `thread` whose body is direct-call `fork ... and ... join`.
- One linear thread group using RHS fork syntax:

```
thread driver on clk rising, rst high
  d0 <= fork m.read(32'h1000);
  wait 1 cycle;
  d1 <= fork m.read(32'h1004);
  join all;
  checksum <= d0 +% d1;
  done <= true;
end thread driver
```

`target <= fork port.method(args);` issues a nonblocking TLM request and lets the parent thread continue. `join all;` is an explicit barrier. Literal `wait N cycle;` statements between forked issues become issue offsets, so the example above can have both reads outstanding. After `join all;`, an RHS-fork group may run a compute-only tail made of sequential assignments and nested compute-only `if`/`elsif`/`else` branches; the tail executes once after every forked response has been captured.

Runtime `for` loops around serialized blocking TLM calls are supported:

```
thread driver on clk rising, rst high
  for i in 0..count_r
    data_r <= m.read(i.resize<32>());
    checksum <= checksum +% data_r;
  end for
end thread driver
```

Literal-bounded `for` loops are also supported and are unrolled by the TLM initiator lowering pass:

```
thread driver on clk rising, rst high
  for i in 0..3
    data[i] <= m.read(addr[i]);
  end for
end thread driver
```

Use `generate_for` to create independent static worker threads:

```
generate_for i in 0..3
  thread reader_i on clk rising, rst high
    data[i] <= m.read(addr[i]);
  end thread reader_i
end generate_for
```

Blocking cohorts use a request arbiter plus issue-order FIFO response router. `out_of_order tags N` cohorts use compiler-assigned worker tags and route by `rsp_tag`.

**18d.5 Lowering**

Both target and initiator passes emit ordinary `RegDecl` + `RegBlock` + `CombBlock` items into the parent module body (bypassing generic thread lowering). This means:

- Bus-port-member drives resolve naturally in the parent's scope.
- `arch sim`, `arch sim --pybind --test`, and `arch sim --thread-sim parallel` handle the state machines via generated C++ models. In parallel mode, TLM-lowered modules use the regular reg/seq/comb sim model while modules that still contain ordinary non-TLM threads use the coroutine thread emitter.
- The parent-module state reg is `_tlm_<port>_<method>_state` (target side) or `_tlm_init_<thread>_state` (initiator side).
- Comb drives are unconditional state-OR / state-mux forms to satisfy the no-latch check.
- `arch build` auto-emits TLM protocol assertions, wrapped in `synopsys translate_off/on`: `_auto_tlm_<port>_<method>_req_stable` requires `req_valid`, args, and OOO `req_tag` to hold after `req_valid && !req_ready`; `_auto_tlm_<port>_<method>_rsp_stable` requires `rsp_valid`, `rsp_data`, and OOO `rsp_tag` to hold after `rsp_valid && !rsp_ready`. These are intended for SVA-capable tools such as Verilator `--assert`.

**18d.6 Current restrictions**

- `pipelined` / `burst` modes and all `Future<T>` / `await` / user-visible `Token<T>` APIs.
- Dynamic-length TLM return types. Use a fixed-size `Vec<T, MAX>` return plus a runtime `len` arg for bounded burst-like payloads.
- TLM calls outside a thread body (`comb`, `seq`, module-level `let`, module-local `function`, `pipeline`, `fsm` — compile error).
- Runtime-loop TLM calls are serialized direct blocking assignments; use `generate_for` worker threads or RHS-fork groups for multiple outstanding requests.
- Nested TLM calls in expressions (compile error — must be direct RHS of `<=`).
- Rich control flow inside TLM initiator bodies. Cohort `fork/join` is supported only when each branch is exactly one direct call assignment. RHS-fork groups support only direct forked TLM assignments, literal `wait N cycle;` offsets, `join all;`, and an optional compute-only tail after the join.
- Non-literal `out_of_order tags` expressions.
- Statements after `return` in the same TLM target block. Branch-local target `return expr;` is supported, but it terminates that block.

Full design and evolution in `doc/archive/plan_tlm_method.md`.

**18e. Standard Bus Library**

The ARCH compiler ships with a standard library of curated `bus` definitions under `<install>/stdlib/`. These are ordinary `.arch` files built on `bus` + `handshake` + `generate_if` — no new compiler machinery — that users import with zero setup:

```
use BusAxiStream;
module Producer
  port m_axis: initiator BusAxiStream<DATA_W=32, USE_LAST=1, USE_KEEP=1>;
  ...
end module Producer
```

**v1 contents:**

  -------------------------------------------------------------------------------------------------------------------------
  **Bus**          **Protocol**                              **Key parameters**
  ---------------- ----------------------------------------- --------------------------------------------------------------
  `BusAxiStream`   AXI4-Stream (ARM IHI 0051)                `DATA_W`, `USE_LAST`, `USE_KEEP`, `USE_STRB`, `ID_W`, `DEST_W`, `USER_W`

  `BusAxiLite`     AXI4-Lite memory-mapped                   `ADDR_W`, `DATA_W`

  `BusApb`         APB3 / APB4 peripheral bus (ARM IHI 0024) `ADDR_W`, `DATA_W`, `USE_PPROT`, `USE_PSTRB`
  -------------------------------------------------------------------------------------------------------------------------

**Discovery**: `use BusX;` resolves in this order:
1. Same-directory relative path (`./BusX.arch`)
2. Colon-separated paths in `$ARCH_LIB_PATH` (if set)
3. `<install>/stdlib/` (unless `ARCH_NO_STDLIB=1` is set)

The `$ARCH_STDLIB_PATH` env var overrides the compiler's install-relative search, useful for point-testing modified stdlib files.

**Third-party packages**: any user or team can ship their own `BusMyCompanyProto.arch` package the same way, either bundled with their ARCH project or shipped via a separate repo on `$ARCH_LIB_PATH`. The compiler treats stdlib and user buses identically — no privileged path, no special syntax.

**Not covered in v1**: `BusAxi4` full memory-mapped (ID/burst/cache/prot/qos/region/lock/resp), `BusAvalonSt`, `BusAvalonMM`, `BusWishbone`. Each is one additional `.arch` file in `stdlib/` when demand materializes.

- **Stateful protocols** (credit-based flow control, PCIe credit accounting). These are not variants of `handshake`; they belong in a future `credit_channel` construct (not yet designed) because they imply the compiler owns counter + credit-return logic, not just port shape.
- **Handshake at the module port level directly.** Valid only inside a `bus` body. A single-channel interface is expressed by a one-handshake bus declaration plus an ordinary bus port.

**19. Compile-Time Generation: generate**

The generate system allows any structural element of an Arch construct --- ports, instances, connections, registers, and assertions --- to be created by compile-time iteration or conditional evaluation. This is a fundamental capability that SystemVerilog generate lacks: in SystemVerilog, the port list of a module is always a fixed declaration; generate can add internal logic but cannot add or remove ports. In Arch, generate operates before elaboration, so generated ports are indistinguishable from hand-written ports from the perspective of the type system, safety checks, and callers.

**19.1 generate for --- Iteration**

A generate for loop iterates a compile-time constant range and emits one copy of its body per iteration. The loop variable is a compile-time integer constant within the body. It may appear at the top level of any construct body to generate ports, instances, registers, connections, or assertions.

+--------------------------------------------------------------------+
| *gen_for.arch*                                                     |
|                                                                    |
| // Syntax                                                          |
|                                                                    |
| generate **for** VARNAME **in** START..END // inclusive range      |
|                                                                    |
| // body --- VARNAME is a compile-time const within here            |
|                                                                    |
| **end** generate **for** VARNAME                                   |
|                                                                    |
| generate **for** VARNAME **in** START..END step STEP               |
|                                                                    |
| // body                                                            |
|                                                                    |
| **end** generate **for** VARNAME                                   |
|                                                                    |
| // Example: generate 8 input ports of varying width                |
|                                                                    |
| **module** FanIn                                                   |
|                                                                    |
| **param** N: **const** = 8;                                        |
|                                                                    |
| **param** BASE: **const** = 4; // port\[i\] has width BASE\*(i+1)  |
|                                                                    |
| generate **for** i **in** 0..N-1                                   |
|                                                                    |
| **port** **in**\[i\]: **in** UInt\<BASE \* (i + 1)\>;              |
|                                                                    |
| **port** vld\[i\]: **in** Bool;                                    |
|                                                                    |
| **end** generate **for** i                                         |
|                                                                    |
| **port** **out**: **out** UInt\<BASE \* N\>;                       |
|                                                                    |
| **port** out_vld: **out** Bool;                                    |
|                                                                    |
| **end** **module** FanIn                                           |
+--------------------------------------------------------------------+

> ◈ The range START..END is inclusive on both ends. START..END step STEP increments by STEP each iteration. All three expressions must be compile-time constants derivable from param declarations.

**19.2 generate if --- Conditional Ports and Logic**

A generate if block is evaluated entirely at compile time. If the condition is true, the body is emitted; if false, it is as if the block was never written. This enables optional ports --- a capability that does not exist in SystemVerilog.

+-----------------------------------------------------------------------------+
| *gen_if.arch*                                                               |
|                                                                             |
| // Syntax                                                                   |
|                                                                             |
| generate **if** CONDITION                                                   |
|                                                                             |
| // emitted only when CONDITION is true at compile time                      |
|                                                                             |
| **end** generate **if**                                                     |
|                                                                             |
| generate **if** CONDITION                                                   |
|                                                                             |
| // true branch                                                              |
|                                                                             |
| **end** generate **if**                                                     |
|                                                                             |
| generate **else**                                                           |
|                                                                             |
| // false branch                                                             |
|                                                                             |
| **end** generate **else**                                                   |
|                                                                             |
| // Example: optional debug port --- only exists when DEBUG_EN param is true |
|                                                                             |
| **module** Accelerator                                                      |
|                                                                             |
| **param** DEBUG_EN: **const** = false;                                      |
|                                                                             |
| **param** DATA_W: **const** = 32;                                           |
|                                                                             |
| **param** DEPTH: **const** = 256;                                           |
|                                                                             |
| **port** clk: **in** Clock\<SysDomain\>;                                    |
|                                                                             |
| **port** rst: **in** Reset\<Sync\>;                                         |
|                                                                             |
| **port** data_in: **in** UInt\<DATA_W\>;                                    |
|                                                                             |
| **port** data_out: **out** UInt\<DATA_W\>;                                  |
|                                                                             |
| // These ports only exist when DEBUG_EN is true.                            |
|                                                                             |
| // When DEBUG_EN is false, connecting to them is a compile error.           |
|                                                                             |
| generate **if** DEBUG_EN                                                    |
|                                                                             |
| **port** dbg_pc: **out** UInt\<32\>;                                        |
|                                                                             |
| **port** dbg_state: **out** UInt\<8\>;                                      |
|                                                                             |
| **port** dbg_valid: **out** Bool;                                           |
|                                                                             |
| **end** generate **if**                                                     |
|                                                                             |
| // Optional second memory port for DEPTH \> 512 --- bandwidth required      |
|                                                                             |
| generate **if** DEPTH \> 512                                                |
|                                                                             |
| **port** mem_port_b                                                         |
|                                                                             |
| en: **in** Bool;                                                            |
|                                                                             |
| addr: **in** UInt\<\$clog2(DEPTH)\>;                                        |
|                                                                             |
| data: **out** UInt\<DATA_W\>;                                               |
|                                                                             |
| **end** **port** mem_port_b                                                 |
|                                                                             |
| **end** generate **if**                                                     |
|                                                                             |
| **end** **module** Accelerator                                              |
+-----------------------------------------------------------------------------+

> *⚑ A caller that instantiates Accelerator with DEBUG_EN = false and attempts to dbg_pc receives a compile-time error: port dbg_pc does not exist when DEBUG_EN = false. The type system is fully aware of which ports exist for each parameter combination.*

**19.3 generate match --- Structural Variant Selection**

A generate match selects one of several structural bodies based on the value of a compile-time expression. It is the generate-level equivalent of a type-level switch. It is commonly used to select between different internal implementations based on a mode parameter.

+----------------------------------------------------------------------------------------------+
| *gen_match.arch*                                                                             |
|                                                                                              |
| // Syntax                                                                                    |
|                                                                                              |
| generate **match** EXPRESSION                                                                |
|                                                                                              |
| case VALUE_A:                                                                                |
|                                                                                              |
| // body for VALUE_A                                                                          |
|                                                                                              |
| **end** case                                                                                 |
|                                                                                              |
| case VALUE_B:                                                                                |
|                                                                                              |
| // body for VALUE_B                                                                          |
|                                                                                              |
| **end** case                                                                                 |
|                                                                                              |
| **default**:                                                                                 |
|                                                                                              |
| // fallback body                                                                             |
|                                                                                              |
| **end** **default**                                                                          |
|                                                                                              |
| **end** generate **match**                                                                   |
|                                                                                              |
| // Example: select internal FIFO implementation based on a mode parameter                    |
|                                                                                              |
| **module** DataPath                                                                          |
|                                                                                              |
| **param** FIFO_MODE: **const** = \'standard\'; // \'standard\' \| \'async\' \| \'showahead\' |
|                                                                                              |
| **param** DEPTH: **const** = 64;                                                             |
|                                                                                              |
| **param** T: **type** = UInt\<32\>;                                                      |
|                                                                                              |
| **port** clk_wr: **in** Clock\<WriteDomain\>;                                                |
|                                                                                              |
| **port** clk_rd: **in** Clock\<ReadDomain\>;                                                 |
|                                                                                              |
| **port** rst: **in** Reset\<Async\>;                                                         |
|                                                                                              |
| generate **match** FIFO_MODE                                                                 |
|                                                                                              |
| case \'standard\':                                                                           |
|                                                                                              |
| // Single-clock FIFO --- both clocks must be same domain                                     |
|                                                                                              |
| **fifo** DataFifo                                                                            |
|                                                                                              |
| **param** DEPTH = DEPTH; **param** T = T;                                            |
|                                                                                              |
| **port** clk \<- clk_wr;                                                                     |
|                                                                                              |
| **port** push_valid \<- push_vld;                                                            |
|                                                                                              |
| **end** **fifo** DataFifo                                                                    |
|                                                                                              |
| **end** case                                                                                 |
|                                                                                              |
| case \'**async**\':                                                                          |
|                                                                                              |
| // Dual-clock FIFO --- compiler generates gray-code CDC                                      |
|                                                                                              |
| **fifo** DataFifo                                                                            |
|                                                                                              |
| **param** DEPTH = DEPTH; **param** T = T;                                            |
|                                                                                              |
| **port** wr_clk \<- clk_wr; **port** rd_clk \<- clk_rd;                                      |
|                                                                                              |
| **port** push_valid \<- push_vld;                                                            |
|                                                                                              |
| **end** **fifo** DataFifo                                                                    |
|                                                                                              |
| **end** case                                                                                 |
|                                                                                              |
| case \'showahead\':                                                                          |
|                                                                                              |
| // FIFO with combinational pop --- registered internally, async output                       |
|                                                                                              |
| **fifo** DataFifo                                                                            |
|                                                                                              |
| **param** DEPTH = DEPTH; **param** T = T;                                            |
|                                                                                              |
| **port** clk \<- clk_wr;                                                                     |
|                                                                                              |
| **read**: **async**;                                                                         |
|                                                                                              |
| **port** push_valid \<- push_vld;                                                            |
|                                                                                              |
| **end** **fifo** DataFifo                                                                    |
|                                                                                              |
| **end** case                                                                                 |
|                                                                                              |
| **end** generate **match**                                                                   |
|                                                                                              |
| **end** **module** DataPath                                                                  |
+----------------------------------------------------------------------------------------------+

**19.4 Generated Instance Arrays --- With Inter-Instance Wiring**

The primary structural use of generate for is instantiating N copies of a submodule and wiring them together. Arch handles the common case of chain wiring --- where instance i receives output from instance i-1 --- with a boundary expression using the ?: operator. The boundary condition is evaluated at compile time for i=0.

+-----------------------------------------------------------------------------------+
| *systolic_generate.arch*                                                          |
|                                                                                   |
| // Systolic array: N processing elements wired in a chain                         |
|                                                                                   |
| // The sum_in of PE\[0\] is 0; for PE\[i\>0\] it is PE\[i-1\].sum_out             |
|                                                                                   |
| **pipeline** SystolicArray                                                        |
|                                                                                   |
| **param** SIZE: **const** = 4; // change to 8, 16, 32 --- no other changes needed |
|                                                                                   |
| **param** ACC_W: **const** = 32;                                                  |
|                                                                                   |
| **port** clk: **in** Clock\<SysDomain\>;                                          |
|                                                                                   |
| **port** rst: **in** Reset\<Sync\>;                                               |
|                                                                                   |
| **port** en: **in** Bool;                                                         |
|                                                                                   |
| // Generated ports --- SIZE input activations, SIZE weight inputs, SIZE results   |
|                                                                                   |
| // This is impossible in SystemVerilog --- ports cannot be generated.             |
|                                                                                   |
| generate **for** i **in** 0..SIZE-1                                               |
|                                                                                   |
| **port** a_in\[i\]: **in** SInt\<8\>;                                             |
|                                                                                   |
| **port** b_in\[i\]: **in** SInt\<8\>;                                             |
|                                                                                   |
| **port** result\[i\]: **out** SInt\<ACC_W\>;                                      |
|                                                                                   |
| **end** generate **for** i                                                        |
|                                                                                   |
| **stage** Compute                                                                 |
|                                                                                   |
| generate **for** i **in** 0..SIZE-1                                               |
|                                                                                   |
| **inst** pe\[i\]: SystolicPE                                                      |
|                                                                                   |
| **param** ACC_W = ACC_W;                                                          |
|                                                                                   |
| **clk \<- clk;                                                          |
|                                                                                   |
| **rst \<- rst;                                                          |
|                                                                                   |
| **en \<- en;                                                            |
|                                                                                   |
| **a_in \<- a_in\[i\];                                                   |
|                                                                                   |
| **b_in \<- b_in\[i\];                                                   |
|                                                                                   |
| // Boundary expression: PE\[0\] gets 0; PE\[i\] gets PE\[i-1\].sum_out            |
|                                                                                   |
| **sum_in \<- i == 0 ? 0.sext\<ACC_W\>() : pe\[i-1\].sum_out;            |
|                                                                                   |
| **sum_out -\> result\[i\];                                              |
|                                                                                   |
| **end** **inst** pe\[i\]                                                          |
|                                                                                   |
| **end** generate **for** i                                                        |
|                                                                                   |
| **end** **stage** Compute                                                         |
|                                                                                   |
| **stall** **when** en == false;                                                   |
|                                                                                   |
| // Generated assertions --- one overflow check per PE                             |
|                                                                                   |
| generate **for** i **in** 0..SIZE-1                                               |
|                                                                                   |
| **assert** pe_valid\[i\]: pe\[i\].acc_reg \>= -SInt\<ACC_W\>().min() **and**      |
|                                                                                   |
| pe\[i\].acc_reg \<= SInt\<ACC_W\>().max();                                        |
|                                                                                   |
| **end** generate **for** i                                                        |
|                                                                                   |
| **end** **pipeline** SystolicArray                                                |
|                                                                                   |
| // Instantiation --- the caller sees SIZE ports by name                           |
|                                                                                   |
| **inst** array: SystolicArray                                                     |
|                                                                                   |
| **param** SIZE = 8; // scale from 4×4 to 8×8 by changing one param                |
|                                                                                   |
| **param** ACC_W = 32;                                                             |
|                                                                                   |
| **clk \<- clk;                                                          |
|                                                                                   |
| **en \<- compute_en;                                                    |
|                                                                                   |
| // Generated ports accessed by index                                              |
|                                                                                   |
| generate **for** i **in** 0..7                                                    |
|                                                                                   |
| **a_in\[i\] \<- act_row\[i\];                                           |
|                                                                                   |
| **b_in\[i\] \<- wgt_col\[i\];                                           |
|                                                                                   |
| **result\[i\] -\> output_row\[i\];                                      |
|                                                                                   |
| **end** generate **for** i                                                        |
|                                                                                   |
| **end** **inst** array                                                            |
+-----------------------------------------------------------------------------------+

> ◈ The SIZE parameter change from 4 to 8 requires one edit. The compiler regenerates all 8 port declarations, 8 PE instances with correct chain wiring, and 8 overflow assertions. In SystemVerilog, the equivalent change requires rewriting 64 PE instantiations, 8 port declarations, and every inter-instance wire.

**19.5 Generated Signals in Buses**

Generated signals are fully supported inside bus declarations. This allows a parameterized bus whose signal bundle varies with configuration --- a common need in bus protocols and configurable datapaths.

+-------------------------------------------------------------------------+
| *gen_bus.arch*                                                          |
|                                                                         |
| // AXI-lite bus with a configurable number of ID bits                   |
|                                                                         |
| **bus** AxiLite                                                         |
|   **param** ADDR_W: **const** = 32;                                     |
|   **param** DATA_W: **const** = 32;                                     |
|   **param** ID_W: **const** = 0; // 0 = no ID field (standard AXI-lite) |
|                                                                         |
|   awvalid: **out** Bool;  awready: **in** Bool;                         |
|   awaddr:  **out** UInt\<ADDR_W\>;                                      |
|                                                                         |
|   // ID field is optional --- only present when ID_W \> 0               |
|   generate **if** ID_W \> 0                                             |
|     awid: **out** UInt\<ID_W\>;                                         |
|   **end** generate **if**                                               |
|                                                                         |
|   wvalid: **out** Bool;  wready: **in** Bool;                           |
|   wdata:  **out** UInt\<DATA_W\>;                                       |
|   wstrb:  **out** UInt\<DATA_W / 8\>;                                   |
|   bvalid: **in** Bool;   bready: **out** Bool;                          |
|   bresp:  **in** UInt\<2\>;                                             |
|   arvalid: **out** Bool; arready: **in** Bool;                          |
|   araddr:  **out** UInt\<ADDR_W\>;                                      |
|                                                                         |
|   generate **if** ID_W \> 0                                             |
|     arid: **out** UInt\<ID_W\>;                                         |
|     rid:  **in** UInt\<ID_W\>;                                          |
|   **end** generate **if**                                               |
|                                                                         |
|   rvalid: **in** Bool;   rready: **out** Bool;                          |
|   rdata:  **in** UInt\<DATA_W\>;                                        |
|   rresp:  **in** UInt\<2\>;                                             |
| **end** **bus** AxiLite                                                 |
|                                                                         |
| // A module using this bus with ID_W=4 (initiator side)                 |
|                                                                         |
| **module** DmaEngine                                                    |
|   **port** clk: **in** Clock\<SysDomain\>;                              |
|   **port** rst: **in** Reset\<Sync\>;                                   |
|   **port** axi: **initiator** AxiLite\<ADDR_W=32, DATA_W=32, ID_W=4\>; |
|   // Compiler knows axi.awid and axi.arid exist --- ID_W=4 \> 0        |
| **end** **module** DmaEngine                                            |
|                                                                         |
| // A module using standard AXI-lite, no ID (target side)                |
|                                                                         |
| **module** SimplePeripheral                                             |
|   **port** clk: **in** Clock\<SysDomain\>;                              |
|   **port** rst: **in** Reset\<Sync\>;                                   |
|   **port** axi: **target** AxiLite\<ADDR_W=32, DATA_W=32, ID_W=0\>;    |
|   // Compiler knows axi.awid does NOT exist --- compile error if used   |
| **end** **module** SimplePeripheral                                     |
+-------------------------------------------------------------------------+

> *⚑ When ID_W = 0, any attempt to access axi.awid is a compile-time error. This is structurally impossible in SystemVerilog --- optional fields in a bus must be worked around with unused signals or conditional compilation macros.*

**19.6 generate for over Type Lists**

A generate for loop may iterate over a list of types in addition to integer ranges. This allows generating ports or instances of different types within one loop --- useful for heterogeneous datapaths.

+--------------------------------------------------------------------+
| *gen_typelist.arch*                                                |
|                                                                    |
| // Generate three accumulator banks of different widths            |
|                                                                    |
| **module** MultiPrecisionAcc                                       |
|                                                                    |
| **param** N: **const** = 4; // accumulators per precision          |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| // Type list --- three precisions                                  |
|                                                                    |
| generate **for** T **in** \[UInt\<8\>, UInt\<16\>, UInt\<32\>\]    |
|                                                                    |
| generate **for** i **in** 0..N-1                                   |
|                                                                    |
| **port** in_T\_\[i\]: **in** T;                                    |
|                                                                    |
| **port** acc_T\_\[i\]: **out** T;                                  |
|                                                                    |
| **reg** r_T\_\[i\]: T **init** 0;                                  |
|                                                                    |
| **reg** r_T\_\[i\] **on** clk rising, rst high                     |
|                                                                    |
| **if** rst r_T\_\[i\] \<= 0;                                       |
|                                                                    |
| **end** **if**                                                     |
|                                                                    |
| **else** r_T\_\[i\] \<= r_T\_\[i\] + in_T\_\[i\];                  |
|                                                                    |
| **end** **else**                                                   |
|                                                                    |
| **end** **reg**                                                    |
|                                                                    |
| **comb** acc_T\_\[i\] = r_T\_\[i\]; **end** **comb**               |
|                                                                    |
| **end** generate **for** i                                         |
|                                                                    |
| **end** generate **for** T                                         |
|                                                                    |
| **end** **module** MultiPrecisionAcc                               |
|                                                                    |
| // Generates: in_UInt8_0..3, acc_UInt8_0..3,                       |
|                                                                    |
| // in_UInt16_0..3, acc_UInt16_0..3,                                |
|                                                                    |
| // in_UInt32_0..3, acc_UInt32_0..3                                 |
+--------------------------------------------------------------------+

> ◈ The type name is mangled into the port name using underscore concatenation. Generated port names are always deterministic and derivable from the parameter values --- the compiler documents the name mapping in the output port list for callers.

**19.7 Constraints and Compile-Time Errors**

  --------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Rule**                                                **Error Raised When**
  ------------------------------------------------------- ------------------------------------------------------------------------------------------------------
  **Range must be const**                                 Loop bound contains a runtime expression --- e.g., depends on a port value

  **No overlap between generated and manual ports**       A hand-written port name matches a generated port name

  **Boundary expression must be type-safe**               i-1 boundary in sum_in \<- i==0 ? 0 : pe\[i-1\].sum_out has mismatched types

  **generate if condition must be const**                 Condition references a port signal rather than a param

  **Caller must satisfy all generated ports**             Instantiating a module with generate for ports without connecting all generated ports is an error

  **Type list generate must produce uniform structure**   Each type in the list must produce the same structural shape so the compiler can verify completeness
  --------------------------------------------------------------------------------------------------------------------------------------------------------------

**19.8 generate vs ports\[\] --- When to Use Which**

  --------------------------------------------------------------------------------------------------------------------------------------
                              **ports\[N\]**                           **generate for ports**
  --------------------------- ---------------------------------------- -----------------------------------------------------------------
  **Port types**              All ports in the bundle are identical    Ports may differ by index --- different types, widths, or names

  **Count source**            Must be a single const param             Any compile-time expression, including inequalities

  **Conditional existence**   No --- all N ports always exist          Yes --- generate if wraps the entire group

  **Inter-port arithmetic**   Not applicable                           Yes --- port\[i\] can reference port\[i-1\]

  **Bus reuse**               Works with ports\[\] bundles             Works with bus declarations

  **Best for**                Uniform bus: N identical data channels   Heterogeneous: chain wiring, precision banks, optional ports
  --------------------------------------------------------------------------------------------------------------------------------------

**19.9 SystemVerilog Comparison**

  -------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Feature**                        **Arch generate**                                     **SystemVerilog generate**
  ---------------------------------- ----------------------------------------------------- --------------------------------------------------------------------
  **Generate ports**                 Yes --- generate for and generate if can add ports    No --- port list is fixed at module declaration

  **Optional ports**                 Yes --- generate if PARAM \> 0 wrapping port decl     No --- all ports always exist; unused signals are left unconnected

  **Conditional bus fields**         Yes --- inside bus declarations                       No --- bus signal list is fixed

  **Named loop variable in body**    Yes --- i is a named const throughout the body        Yes --- genvar i

  **Named block endings**            end generate for i --- unambiguous                    end --- no name; nesting requires counting ends

  **Inter-instance wiring**          pe\[i-1\].sum_out with boundary expression            Separate genvar + generate if for boundary case

  **Type list iteration**            Yes --- generate for T in \[UInt\<8\>, UInt\<16\>\]   No --- must use parameters and conditional casts

  **Assertion generation**           Yes --- assert inside generate for body               Yes --- property/assert inside generate

  **Compile-time error quality**     Error names the parameter and generated construct     Generic elaboration error with line number only
  -------------------------------------------------------------------------------------------------------------------------------------------------------------

**20. Native Execution and Compiled Simulation**

Arch compiles directly to a native binary for simulation. No external simulator --- no VCS, ModelSim, Questa, or Icarus --- is required. The arch sim command produces a self-contained executable that models the design cycle-accurately, evaluates all assertions, accumulates coverage, and optionally writes waveform files. This is possible because Arch\'s type system and structural rules eliminate the sources of complexity that make traditional HDL simulation hard to compile efficiently.

**20.1 Why Arch Can Be Natively Compiled**

Traditional Verilog simulators carry a heavyweight runtime because the language permits constructs that require dynamic resolution at simulation time. Arch eliminates every one of them at the language level:

  --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Verilog/SV Runtime Complexity**                                                    **Arch Equivalent**                                                                         **Enables**
  ------------------------------------------------------------------------------------ ------------------------------------------------------------------------------------------- -----------------------------------------------------------------------------
  **Delta cycles --- multiple zero-time evaluation passes until stability**            No combinational loops (compile error) --- evaluation order is a static DAG computed once   Bounded settle (1--2 passes, statically determined); no unbounded convergence loop

  **X/Z propagation --- unknown and high-impedance states require 4-valued logic**     No undriven signals (single-driver rule) --- all signals have defined values at all times   2-valued logic + runtime undefined-behavior detection (`--check-uninit`); see §20.1a for residual X sources

  **Multiple drivers --- wired-OR/AND resolution requires dynamic arbitration**        Single-driver rule enforced at compile time --- no multi-driver resolution at runtime       Every signal has exactly one update site; no resolution function needed

  **Non-deterministic always block ordering --- simulator-defined evaluation order**   Topological evaluation order computed at compile time from the dataflow DAG                 Deterministic simulation; identical results on every run and every platform

  **Implicit latches --- partial assignments create state-holding elements**           No implicit latches (compile error) --- every register is explicitly declared               Register set is fully enumerated; allocation is static

  **Dynamic clock generation --- clocks can be any signal**                            All clocks are Clock\<D\> typed --- domain membership verified at compile time              Clock schedule is fully static; multi-clock interleaving is pre-computed
  --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------

> ◈ These are not runtime workarounds --- they are language-level invariants. The compiler proves them once during type-checking. The simulation binary never needs to check them again. This is what makes the simulation kernel fast: it is executing a pre-verified, topologically ordered dataflow graph, not interpreting an arbitrary event-driven program.

**20.1a Limitations of 2-State Simulation**

Arch's 2-state simulation eliminates X/Z propagation by construction, but several categories of undefined behavior remain that would manifest as X in a 4-state simulator. The `--check-uninit` flag detects some but not all of these at runtime:

| **Undefined Behavior Source** | **Detection** | **Status** |
|-------------------------------|---------------|------------|
| Read of `reset none` register before first write | `--check-uninit` runtime warning | ✅ Implemented |
| Read of `pipe_reg` before pipeline fills | `--check-uninit` runtime warning (propagates through chain) | ✅ Implemented |
| Read of primary input that TB never drove | `--inputs-start-uninit` runtime warning (per-port setter `dut.set_<port>()` marks init) | ✅ Implemented |
| Read of RAM cell before first write | `--check-uninit-ram` runtime warning (per-cell valid bitmap; `init:` cells marked valid at construction; ROMs exempt because they require `init:`) | ✅ Implemented |
| Out-of-bounds `Vec<T,N>` index at runtime | `arch sim`: hard abort (`_ARCH_BCHK`). Generated SV: auto-emitted `assert property (@(posedge clk) disable iff (rst) idx < N)` inside `translate_off/on`. Seq/latch contexts only (comb is deferred). Always on, no flag; constant indices verified statically. Verified with Verilator 5.034 (`--assert` trips `$fatal` on OOB) and EBMC 5.11 (PROVED when the index type structurally fits; REFUTED on unconstrained wider inputs — caller must constrain). | ✅ Implemented |
| Out-of-range bit-select `val[i]` on `UInt<W>`/`SInt<W>` at runtime | `arch sim`: hard abort. Generated SV: auto-emitted `assert property (idx < W)`. Same scope/flag story as Vec. EBMC-verified. | ✅ Implemented |
| Out-of-range variable part-select `val[start +:W]` / `val[start -:W]` | `arch sim`: hard abort on over/underflow. Generated SV: `assert property (start + W <= W_base)` for `+:`, and `start < W_base && start >= W - 1` for `-:`. | ✅ Implemented |
| Division by zero in a `const` expression (param default, const let initializer) | `arch check`: compile-time error `divide by zero in constant expression: divisor evaluates to 0` — catches `param X: const = A / 0;` and transitive cases where a param folds to zero. | ✅ Implemented |
| `assert` / `assume` rule false at a clock edge | `arch sim`: hard abort, `ARCH-ERROR: ASSERTION FAILED: Module.rule` (`ASSUMPTION FAILED` for `assume`). On by default; `--no-asserts` turns it off. Same-cycle rules in a `module` only — see *Rule checking in `arch sim`* below. Generated SV: the rule's `assert property` / `assume property`. | ✅ Implemented |
| Division by zero at runtime (`/` or `%` with a non-const divisor) | `arch sim`: hard abort via `_ARCH_DCHK` (always on). Generated SV: auto-emitted `_auto_div0_div0_<n>: assert property ((divisor) != 0)` in `translate_off/on`. Seq/latch contexts only. Const divisors (literals, const-param refs, folded arithmetic) are exempt from both runtime check and SVA. Verified with EBMC 5.11: PROVED when the divisor is structurally non-zero (e.g., `den \| 1`); REFUTED for unconstrained inputs. | ✅ Implemented |
| Undriven output port | Compile-time error (single-driver rule) | ✅ Static |
| Implicit latch (incomplete `comb`) | Compile-time error | ✅ Static |
| Multiple drivers | Compile-time error | ✅ Static |
| Clock-domain crossing without synchronizer | Compile-time error | ✅ Static |

The first column lists sources of undefined values. The second column indicates how each is detected. The third column shows implementation status.

**Planned extensions to `--check-uninit`:**

(All items from earlier plans have been implemented. This list is retained for historical reference; see the table above for current coverage.)

> ◈ These runtime checks are simulation-only; they have no effect on generated SystemVerilog. The goal is to detect, at simulation time, the undefined behaviors that a 4-state simulator would expose via X propagation, without the overhead of a full 4-state simulation kernel.

**Rule checking in `arch sim`.** `arch sim` checks the `assert` and `assume` rules of every `module` and counts its `cover` hits, with no flag. The check uses the clock, reset and sampling point of the `assert property` that `arch build` emits for the same rule, so the two agree on which clock edge a rule fails at:

- A rule is evaluated at each rising edge of the module's first `Clock` port, on the settled values from just before the edge — before any register updates. An input the testbench changes in the same `eval()` as the clock rise is the value the rule reads.
- Nothing is evaluated while the module's reset is active. A module with no `Reset` port is checked at every edge; a module with no `Clock` port is not checked.
- A false `assert` prints `ARCH-ERROR: ASSERTION FAILED: Module.rule` to stderr and aborts; a false `assume` prints `ARCH-ERROR: ASSUMPTION FAILED: Module.rule` and aborts. Under simulation an `assume` is a check on the testbench.
- Each `cover` is counted. When the run ends normally, one line per cover goes to stderr: `ARCH-COVER: Module.rule: hit N times` or `ARCH-COVER: Module.rule: never hit`. Counts are summed over the instances of a module; nothing is printed after an abort.
- Rules declared in a `bus` are checked as the port's own copy (`Module.<port>_<rule>`), and `ghost` code runs in simulation so rules can read it.
- `past(expr, N)`, `rose(a)` and `fell(a)` read a history that takes one sample of the pre-edge value at every rising clock edge, in reset or not, as `$past` does. A history starts at zero, and a rule is checked from the first edge with reset inactive, so before `N` edges have passed `past(expr, N)` reads 0. This is what Verilator does on the emitted SV; `arch formal` instead skips the cycles that have no history. (Narrow signed values compare as unsigned in `arch sim` in rules as elsewhere, arch#952.)
- `a |=> b` at the top of a rule: when `a` holds at one edge with reset inactive, `b` must hold at the next edge. An edge with reset active drops the pending check, as `disable iff` does; reset is looked at on clock edges only. `cover x: a |=> b` counts the edges where `b` follows `a` (ARCH's own definition; it was not compared with a SystemVerilog simulator's count).
- `--no-asserts` turns all of this off.

Not checked, with a note naming the rule when the model is built: a rule that looks ahead (`##N`, or a `|=>` that is not the top of the rule), a rule that takes `past` of a value wider than 64 bits or one whose width the simulator cannot tell (a Vec, struct, enum, float, or the result of a call), and a rule that names a signal the simulation model does not hold (a credit channel's `__chwire_*` counters). Not checked, silently: `assert<bound_err>` (specification-only), rules declared in `fsm`, `pipeline` and the other non-`module` constructs, the compiler's own auto-emitted assertions (`_auto_*`, `--auto-thread-asserts`), and rules in a thread-bearing module under `--thread-sim parallel` (`--thread-sim both` checks none). Those remain checked by Verilator `--assert` on the emitted SV and by `arch formal`.

**20.2 Arch Intermediate Representation (FIR)**

Arch's primary executable/RTL/formal output targets --- native simulation binary, SystemVerilog for synthesis, and SMT-LIB for bounded property checking --- are lowered from a common intermediate representation called FIR (Arch Intermediate Representation). FIR is a typed, clock-domain-aware dataflow graph. Compiler-lowering proof artifacts, such as the Lean thread-lowering certificate, are emitted from compiler metadata captured during lowering rather than from FIR.

+--------------------------------------------------------------------------------------+
| *fir_conceptual.fir*                                                                 |
|                                                                                      |
| // FIR is an internal compiler format --- shown here for conceptual clarity          |
|                                                                                      |
| // It is not written by designers; it is generated by the compiler from Arch source. |
|                                                                                      |
| // FIR nodes: signals, registers, combinational expressions, clock edges             |
|                                                                                      |
| fir_module SystolicPE                                                                |
|                                                                                      |
| // Signals --- typed, domain-tagged                                                  |
|                                                                                      |
| sig a_in: SInt\<8\> **domain** SysDomain;                                            |
|                                                                                      |
| sig b_in: SInt\<8\> **domain** SysDomain;                                            |
|                                                                                      |
| sig sum_in: SInt\<32\> **domain** SysDomain;                                         |
|                                                                                      |
| sig sum_out: SInt\<32\> **domain** SysDomain;                                        |
|                                                                                      |
| // Register state --- initial value + update expression + trigger                    |
|                                                                                      |
| **reg** acc_reg: SInt\<32\>                                                          |
|                                                                                      |
| **init** = 0;                                                                        |
|                                                                                      |
| **clock** = SysDomain.clk rising;                                                    |
|                                                                                      |
| **reset** = SysDomain.rst high → 0;                                                  |
|                                                                                      |
| update = sum_in + sext\<32\>(a_in) \* sext\<32\>(b_in);                              |
|                                                                                      |
| **end** **reg**                                                                      |
|                                                                                      |
| // Combinational graph --- topological evaluation order pre-assigned                 |
|                                                                                      |
| // Order 0: inputs (no dependencies)                                                 |
|                                                                                      |
| // Order 1: depends only on inputs                                                   |
|                                                                                      |
| // Order 2: depends on order-1 nodes                                                 |
|                                                                                      |
| // \...                                                                              |
|                                                                                      |
| **comb** sum_out = acc_reg; // order 0 --- from register                             |
|                                                                                      |
| // Assertions --- evaluated after comb settle                                        |
|                                                                                      |
| **assert** no_overflow                                                               |
|                                                                                      |
| expr = acc_reg \>= SInt\<32\>.min **and** acc_reg \<= SInt\<32\>.max;                |
|                                                                                      |
| **end** **assert**                                                                   |
|                                                                                      |
| **end** fir_module SystolicPE                                                        |
+--------------------------------------------------------------------------------------+

From FIR, the three backends diverge:

  ------------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Backend**             **arch Command**   **AIR Lowering Strategy**                                             **Output**
  ----------------------- ------------------ --------------------------------------------------------------------- -------------------------------------------------
  **Native simulation**   arch sim           FIR nodes → LLVM IR → native machine code (x86-64 / ARM64 / RISC-V)   Self-contained simulation binary

  **Synthesis**           arch build         FIR nodes → SystemVerilog always_ff / always_comb / assign            Synthesisable SV for FPGA/ASIC tools

  **Formal**              arch formal        FIR nodes → SMT-LIB2 bit-vector transition relation                  Self-contained SMT-LIB2 + invocation of Z3 / Boolector / Bitwuzla

  **Thread proof**        arch build/formal  Thread-lowering map → JSON or Lean proof certificate                 Per-design thread-to-FSM lowering replay artifact

  **Construct proof**     arch build         FIFO/arbiter declarations → Lean or SMT-LIB2 proof certificate        Per-instance first-class construct semantic replay / solver artifact
  ------------------------------------------------------------------------------------------------------------------------------------------------------------------

The Lean thread proof target is a compiler-lowering proof path, not a bounded design-property proof. `arch build --emit-thread-proof` writes a JSON certificate for the recorded thread-to-FSM lowering map. `arch build --emit-thread-proof-lean` and `arch formal --emit-thread-proof-lean` write a Lean replay file; `--check-thread-proof-lean` immediately runs `lake env lean` against that file. The compiler resolves `lake` from `PATH`, `ELAN_HOME/bin/lake`, or `~/.elan/bin/lake`. `arch formal --thread-proof-only` may be used with Lean proof emission/checking to skip the SMT-LIB2 backend when the desired result is only certificate replay. The Lean project defaults to `proofs/lean_thread_lowering`, or can be supplied with `--thread-proof-lean-project=DIR` / `ARCH_THREAD_PROOF_LEAN_PROJECT`.

The construct proof target is a per-instance first-class construct proof path. `arch build --emit-construct-proof-lean` writes a Lean replay file for supported FIFO/LIFO, arbiter, and bus `credit_channel` declarations; `--check-construct-proof-lean` immediately runs `lake env lean` against that file using the same `lake` resolver. `arch build --emit-construct-proof-smt` writes SMT-LIB2 sanity queries for the same construct models; `--check-construct-proof-smt` runs the selected solver and requires every query to return `unsat`. FIFO certificates instantiate a parametric Lean proof over arbitrary `DEPTH` and data width: generated full/empty, ready/valid, pointer/index, next-pointer, and memory-update equations replay; pointer indexes stay below `DEPTH`; modulo pointers stay below `2 * DEPTH`; next-pointer equations preserve that bound; and the FIFO transition refines an abstract queue step. LIFO certificates cover stack full/empty, ready/valid, pointer, and memory-update equations. FIFO and LIFO SMT queries exercise those same IR-level control and pointer equations rather than a separate abstract counter model. Arbiter certificates cover grant-selection, round-robin next-pointer behavior, and a bounded round-robin scan witness for asserted requesters. Credit-channel certificates cover sender-credit/receiver-occupancy accounting, `can_send`, receiver `valid`, and legal send/credit-return steps preserving `credit + occupancy = DEPTH`. These equations are emitted from the compiler's shared construct formal IR, which also feeds the `credit_channel` BMC state equations used by `arch formal`. Current construct-proof scope is synchronous FIFO/LIFO with no enabled overflow mode, built-in `priority` / `round_robin` arbiters with `latency >= 1`, and bus `credit_channel` declarations with concrete `DEPTH` and scalar payload type `T`. Async FIFO Gray-code and abstract pipeline valid/stall/flush theorems exist in the Lean proof library, but their generated equations are not yet emitted as per-instance construct certificates. Custom/weighted/LRU arbiters are rejected until their semantics have dedicated formal models. The Lean project defaults to `proofs/lean_thread_lowering`, or can be supplied with `--construct-proof-lean-project=DIR` / `ARCH_CONSTRUCT_PROOF_LEAN_PROJECT`; the SMT solver defaults to `z3`, or can be supplied with `--construct-proof-smt-solver=SOLVER`.

**20.3 The Simulation Execution Model**

The native simulation binary implements a cycle-accurate, statically ordered execution loop. For a clocked design, the public `eval()` entrypoint is:

```
eval_comb();      // settle combinational logic from current ports/registers
eval_posedge();   // detect rising edges and commit sequential state
eval_comb();      // re-settle outputs from the post-edge state
```

Pure-combinational designs run `eval_comb()` without a sequential commit. Designs with sub-instances use the same semantic ordering but expand the first settle into a topologically ordered instance-input/comb/output propagation pass, then commit parent and child sequential state at the same logical edge, then re-settle the hierarchy. Edge detection happens after the pre-edge settle so derived clocks from clock gates/dividers are observed in their settled value.

Thread/coroutine simulation uses the same boundary: the per-clock `ThreadScheduler::tick()` is called from the generated posedge handler after the pre-edge combinational settle and after the edge state transition point. Statements between `wait` points therefore observe a settled post-edge design state and run atomically for that edge. Any writes they make are ordinary simulation writes that become visible to the next combinational settle/evaluation step; there is no dynamic event queue, delta-cycle region, or NBA scheduler in the native ARCH runtime.

This ordering is statically determined from FIR at compile time --- the binary contains no dynamic scheduling logic.

+----------------------------------------------------------------------------------------+
| *sim_kernel_pseudocode*                                                                |
|                                                                                        |
| // Pseudocode of the generated simulation kernel --- illustrative only                 |
|                                                                                        |
| // Phase 1: evaluate all combinational nodes in pre-computed topological order         |
|                                                                                        |
| // The order is a compile-time constant array --- no dynamic scheduling.               |
|                                                                                        |
| **fn** eval_comb(**state**: &mut SimState) {                                           |
|                                                                                        |
| // Each line is generated from one Arch comb expression.                               |
|                                                                                        |
| // The compiler unrolls the topological order into straight-line code.                 |
|                                                                                        |
| **state**.dot_product = vec_dot(**state**.q, **state**.k); // order 0                  |
|                                                                                        |
| **state**.scaled = (**state**.dot_product \* RECIP_SQRT) \>\> 8; // order 1            |
|                                                                                        |
| **state**.softmax_out = piecewise_exp(**state**.scaled); // order 2                    |
|                                                                                        |
| // \...                                                                                |
|                                                                                        |
| }                                                                                      |
|                                                                                        |
| // Phase 2: commit all register updates (non-blocking semantics)                       |
|                                                                                        |
| // All reg blocks evaluated against pre-phase-1 state, committed simultaneously.       |
|                                                                                        |
| **fn** commit_regs(**state**: &mut SimState, next: &SimState) {                        |
|                                                                                        |
| **state**.acc_reg = next.acc_reg;                                                      |
|                                                                                        |
| **state**.pc = next.pc;                                                                |
|                                                                                        |
| // \...                                                                                |
|                                                                                        |
| }                                                                                      |
|                                                                                        |
| // Main simulation loop                                                                |
|                                                                                        |
| **fn** simulate(cycles: u64) {                                                         |
|                                                                                        |
| **let** mut **state** = SimState::**init**(); // all registers at declared init values |
|                                                                                        |
| **for** cycle **in** 0..cycles {                                                       |
|                                                                                        |
| **let** next = compute_next_state(&**state**); // all reg update expressions           |
|                                                                                        |
| eval_comb(&mut **state**); // combinational settle                                     |
|                                                                                        |
| commit_regs(&mut **state**, &next); // register commit                                 |
|                                                                                        |
| eval_assertions(&**state**, cycle); // assert/cover evaluation                         |
|                                                                                        |
| **if** waveform_enabled { record_wave(&**state**, cycle); }                            |
|                                                                                        |
| }                                                                                      |
|                                                                                        |
| }                                                                                      |
+----------------------------------------------------------------------------------------+

> *⚑ The two-phase model is identical to how FPGA place-and-route tools model setup/hold timing. Phase 1 (combinational settle) determines the data that arrives at register inputs. Phase 2 (commit) captures that data on the clock edge. This is not an approximation --- it is the exact semantics of synchronous digital hardware.*

**20.4 Multi-Clock Scheduling**

Designs with multiple clock domains are handled by a compile-time-generated multi-clock scheduler. The scheduler interleaves clock edges from different domains at their declared frequencies and ensures crossing signals are sampled at the correct relative timing.

+------------------------------------------------------------------------------------+
| *multiclock_schedule.arch*                                                         |
|                                                                                    |
| // Domain declarations drive the simulation scheduler                              |
|                                                                                    |
| **domain** FastDomain { freq_mhz: 500 **end** **domain** FastDomain // period: 2ns |
|                                                                                    |
| **domain** SlowDomain { freq_mhz: 125 **end** **domain** SlowDomain // period: 8ns |
|                                                                                    |
| // The compiler generates a static event table:                                    |
|                                                                                    |
| // t=0ns: FastDomain rising, SlowDomain rising                                     |
|                                                                                    |
| // t=2ns: FastDomain rising                                                        |
|                                                                                    |
| // t=4ns: FastDomain rising                                                        |
|                                                                                    |
| // t=6ns: FastDomain rising                                                        |
|                                                                                    |
| // t=8ns: FastDomain rising, SlowDomain rising                                     |
|                                                                                    |
| // t=10ns: FastDomain rising                                                       |
|                                                                                    |
| // \... (LCM = 8ns → 4 Fast edges per 1 Slow edge)                                 |
|                                                                                    |
| // CDC signals crossed through a synchronizer are sampled                          |
|                                                                                    |
| // at the correct phase --- the compiler inserts the two-flop                      |
|                                                                                    |
| // synchroniser model into the event table automatically.                          |
|                                                                                    |
| // Runtime: the scheduler is a pre-sorted static array of (time, domain) pairs.    |
|                                                                                    |
| // No dynamic priority queue --- O(1) per step.                                    |
+------------------------------------------------------------------------------------+

**20.5 The testbench Construct**

A testbench is a first-class Arch construct that describes simulation stimulus, checking, and control. It is not synthesisable --- the compiler rejects arch build on a design containing a testbench. It compiles only for arch sim and arch formal targets.

+-----------------------------------------------------------------------------------------+
| *testbench.arch*                                                                        |
|                                                                                         |
| testbench AttnUnitTb                                                                    |
|                                                                                         |
| // Declare the design under test                                                        |
|                                                                                         |
| dut: AttentionUnit                                                                      |
|                                                                                         |
| **param** D_K = 64;                                                                     |
|                                                                                         |
| **param** SEQ_LEN = 2048;                                                               |
|                                                                                         |
| **end** dut                                                                             |
|                                                                                         |
| // Simulation parameters                                                                |
|                                                                                         |
| run_for: 10000 cycles;                                                                  |
|                                                                                         |
| timeout: 50000 cycles; // fail if simulation does not finish                            |
|                                                                                         |
| // Declare testbench signals                                                            |
|                                                                                         |
| sig clk: Clock\<SysDomain\>;                                                            |
|                                                                                         |
| sig rst: Reset\<Sync\>;                                                                 |
|                                                                                         |
| sig in_valid: Bool;                                                                     |
|                                                                                         |
| sig in_token: QKVToken;                                                                 |
|                                                                                         |
| sig out_ready: Bool;                                                                    |
|                                                                                         |
| // Clock generation --- the testbench drives clocks                                     |
|                                                                                         |
| **clock** clk period 2ns;                                                               |
|                                                                                         |
| // Reset sequence --- runs at simulation start                                          |
|                                                                                         |
| **init**                                                                                |
|                                                                                         |
| rst = high;                                                                             |
|                                                                                         |
| wait 10 cycles;                                                                         |
|                                                                                         |
| rst = low;                                                                              |
|                                                                                         |
| wait 2 cycles;                                                                          |
|                                                                                         |
| **end** **init**                                                                        |
|                                                                                         |
| // Stimulus task --- a reusable named sequence                                          |
|                                                                                         |
| task send_token(q: Vec\<SInt\<8\>,64\>, k: Vec\<SInt\<8\>,64\>, v: Vec\<SInt\<8\>,64\>) |
|                                                                                         |
| in_valid = true;                                                                        |
|                                                                                         |
| in_token.q = q;                                                                         |
|                                                                                         |
| in_token.k = k;                                                                         |
|                                                                                         |
| in_token.v = v;                                                                         |
|                                                                                         |
| wait until dut.in_ready == true;                                                        |
|                                                                                         |
| wait 1 cycle;                                                                           |
|                                                                                         |
| in_valid = false;                                                                       |
|                                                                                         |
| **end** task send_token                                                                 |
|                                                                                         |
| // Check task --- verify output                                                         |
|                                                                                         |
| task expect_score(expected: SInt\<16\>, tolerance: UInt\<4\>)                           |
|                                                                                         |
| wait until dut.out_valid == true;                                                       |
|                                                                                         |
| check dut.out_score within expected ± tolerance                                         |
|                                                                                         |
| message \"Score mismatch: got {dut.out_score}, expected {expected}±{tolerance}\";       |
|                                                                                         |
| out_ready = true;                                                                       |
|                                                                                         |
| wait 1 cycle;                                                                           |
|                                                                                         |
| out_ready = false;                                                                      |
|                                                                                         |
| **end** task expect_score                                                               |
|                                                                                         |
| // Test body --- the main stimulus sequence                                             |
|                                                                                         |
| sequence main                                                                           |
|                                                                                         |
| // Test 1: zero input --- score should be 0                                             |
|                                                                                         |
| send_token(zeros(), zeros(), zeros());                                                  |
|                                                                                         |
| expect_score(expected: 0, tolerance: 1);                                                |
|                                                                                         |
| // Test 2: identity input --- score equals d_k                                          |
|                                                                                         |
| send_token(identity_vec(), identity_vec(), ones());                                     |
|                                                                                         |
| expect_score(expected: 64, tolerance: 2);                                               |
|                                                                                         |
| // Test 3: stress --- random inputs for 1000 cycles                                     |
|                                                                                         |
| repeat 1000                                                                             |
|                                                                                         |
| send_token(rand_vec(), rand_vec(), rand_vec());                                         |
|                                                                                         |
| wait until dut.out_valid == true;                                                       |
|                                                                                         |
| out_ready = true; wait 1 cycle; out_ready = false;                                      |
|                                                                                         |
| **end** repeat                                                                          |
|                                                                                         |
| // Test 4: backpressure --- hold out_ready low for 5 cycles                             |
|                                                                                         |
| send_token(rand_vec(), rand_vec(), rand_vec());                                         |
|                                                                                         |
| out_ready = false;                                                                      |
|                                                                                         |
| wait 5 cycles;                                                                          |
|                                                                                         |
| out_ready = true;                                                                       |
|                                                                                         |
| wait until dut.out_valid == true;                                                       |
|                                                                                         |
| wait 1 cycle; out_ready = false;                                                        |
|                                                                                         |
| report \"All tests passed.\";                                                           |
|                                                                                         |
| **end** sequence main                                                                   |
|                                                                                         |
| // Waveform output --- optional; adds \~20% simulation overhead                         |
|                                                                                         |
| waveform: \"attn_tb.fst\"; // FST format for GTKWave / Surfer                           |
|                                                                                         |
| waveform_depth: 2; // record signals 2 levels deep into dut                             |
|                                                                                         |
| **end** testbench AttnUnitTb                                                            |
+-----------------------------------------------------------------------------------------+

**20.6 Native FFI --- Linking with C, Rust, and Python**

The simulation binary exposes a C-compatible ABI so testbenches written in any language can drive the simulation directly. This enables hardware-software co-simulation without an external simulator bridge like DPI or VPI.

+------------------------------------------------------------------------------------+
| *ffi.arch*                                                                         |
|                                                                                    |
| // The Arch compiler generates a C header for every module marked with export_sim: |
|                                                                                    |
| **module** AttentionUnit                                                           |
|                                                                                    |
| export_sim: true; // generate C ABI wrapper                                        |
|                                                                                    |
| **param** D_K: **const** = 64;                                                     |
|                                                                                    |
| // \... rest of module \...                                                        |
|                                                                                    |
| **end** **module** AttentionUnit                                                   |
|                                                                                    |
| // Generated C header: attention_unit_sim.h                                        |
|                                                                                    |
| //                                                                                 |
|                                                                                    |
| // typedef struct AttentionUnit_State AttentionUnit_State;                         |
|                                                                                    |
| // AttentionUnit_State\* attention_unit_new();                                     |
|                                                                                    |
| // void attention_unit_free(AttentionUnit_State\*);                                |
|                                                                                    |
| // void attention_unit_reset(AttentionUnit_State\*);                               |
|                                                                                    |
| // void attention_unit_step(AttentionUnit_State\*); // advance one cycle           |
|                                                                                    |
| // void attention_unit_set_in_valid(AttentionUnit_State\*, bool);                  |
|                                                                                    |
| // void attention_unit_set_in_token(AttentionUnit_State\*, const int8_t\* q,       |
|                                                                                    |
| // const int8_t\* k, const int8_t\* v);                                            |
|                                                                                    |
| // bool attention_unit_get_out_valid(const AttentionUnit_State\*);                 |
|                                                                                    |
| // int16_t attention_unit_get_out_score(const AttentionUnit_State\*);              |
|                                                                                    |
| // Python binding (auto-generated via ctypes wrapper):                             |
|                                                                                    |
| // import arch_sim                                                                 |
|                                                                                    |
| // dut = arch_sim.AttentionUnit(D_K=64)                                            |
|                                                                                    |
| // dut.reset()                                                                     |
|                                                                                    |
| // dut.in_valid = True                                                             |
|                                                                                    |
| // dut.in_token_q = \[1\]\*64                                                      |
|                                                                                    |
| // dut.step()                                                                      |
|                                                                                    |
| // print(dut.out_score)                                                            |
|                                                                                    |
| // Rust binding (auto-generated via arch-rs crate):                                |
|                                                                                    |
| // let mut dut = AttentionUnit::new(D_K: 64);                                      |
|                                                                                    |
| // dut.reset();                                                                    |
|                                                                                    |
| // dut.in_valid.set(true);                                                         |
|                                                                                    |
| // dut.step();                                                                     |
|                                                                                    |
| // println!(\"{}\", dut.out_score.get());                                          |
+------------------------------------------------------------------------------------+

> ◈ The Python binding enables direct integration with ML training frameworks. A PyTorch or JAX training loop can call the Arch hardware simulation on every forward pass to verify numerical equivalence between software and hardware implementations --- without leaving the Python environment.

**20.7 Assertion and Coverage Runtime**

All assert and cover properties declared in Arch source are active in the simulation binary with no additional instrumentation step. Failed assertions terminate the simulation with a precise error report including the cycle number, signal values, and the source location of the failing assertion.

+---------------------------------------------------------------------------------+
| *assert_coverage_output*                                                        |
|                                                                                 |
| // At simulation runtime, each assert becomes a native conditional halt:        |
|                                                                                 |
| //                                                                              |
|                                                                                 |
| // cycle 4721:                                                                  |
|                                                                                 |
| // ASSERTION FAILED: AttentionUnit.assert score_in_range                        |
|                                                                                 |
| // Location: attention_unit.arch:81                                             |
|                                                                                 |
| // Condition: Scale.scaled \>= -32767 and Scale.scaled \<= 32767                |
|                                                                                 |
| // Actual: Scale.scaled = -34201                                                |
|                                                                                 |
| // Signal dump:                                                                 |
|                                                                                 |
| // DotProduct.acc = -274008                                                     |
|                                                                                 |
| // Scale.RECIP_SQRT = 32                                                        |
|                                                                                 |
| // Scale.scaled = -34201 ← FAIL                                                 |
|                                                                                 |
| //                                                                              |
|                                                                                 |
| // arch sim outputs a waveform snapshot of the 100 cycles preceding the failure |
|                                                                                 |
| // automatically when an assertion fires --- no manual waveform setup needed.   |
|                                                                                 |
| // Coverage report --- generated at end of simulation run:                      |
|                                                                                 |
| //                                                                              |
|                                                                                 |
| // COVERAGE SUMMARY: AttentionUnit                                              |
|                                                                                 |
| // ┌─────────────────────────┬────────┬────────┬───────────┐                    |
|                                                                                 |
| // │ Property │ Kind │ Count │ Status │                                         |
|                                                                                 |
| // ├─────────────────────────┼────────┼────────┼───────────┤                    |
|                                                                                 |
| // │ score_in_range │ assert │ 10000 │ PASS │                                   |
|                                                                                 |
| // │ softmax_nonzero │ assert │ 10000 │ PASS │                                  |
|                                                                                 |
| // │ pipeline_full │ cover │ 147 │ HIT ✓ │                                      |
|                                                                                 |
| // │ push_when_full │ cover │ 0 │ MISS ✗ │ ← not exercised                      |
|                                                                                 |
| // └─────────────────────────┴────────┴────────┴───────────┘                    |
|                                                                                 |
| // Coverage: 75.0% (3/4 properties hit)                                         |
+---------------------------------------------------------------------------------+

> ◈ ✓ A missed cover property is a warning, not an error. It tells the designer their test suite does not exercise a declared important scenario --- exactly the information needed to improve test quality.

**20.8 Simulation Performance Model**

Because Arch\'s execution model compiles to a straight-line native loop with no dynamic dispatch, its simulation throughput is competitive with Verilator --- currently the fastest open-source HDL simulator. The performance advantage over event-driven simulators grows with design size.

  ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Simulator**                    **Execution Model**                                     **Relative Speed**   **Overhead Source**
  -------------------------------- ------------------------------------------------------- -------------------- -------------------------------------------------------------------
  **VCS / Questa (interpreted)**   Event-driven, 4-state logic, dynamic scheduling         1× (baseline)        Event queue, X/Z resolution, always-block scheduler

  **VCS / Questa (compiled)**      Compiled C, but still 4-state and event-driven          3--8×                4-state kernel, residual event overhead

  **Verilator**                    Cycle-accurate compiled C++, 2-state                    10--50×              C++ ABI overhead, conservative eval ordering

  **Arch native sim**              Cycle-accurate compiled LLVM IR, 2-state, pre-ordered   15--60×              Near-zero: straight-line loop, static order, no GC

  **Arch native sim (SIMD)**       Vectorised LLVM IR using AVX-512 / NEON                 50--200×             Only for designs with wide Vec\<\> operations --- AI accelerators
  ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------

> *⚑ SIMD vectorisation is automatic for designs that operate on Vec\<SInt\<8\>,N\> or Vec\<UInt\<N\>,M\> types --- exactly the types used in systolic arrays and attention units. The compiler maps these to native SIMD intrinsics when targeting x86-64 with AVX-512 or ARM with NEON.*

**20.9 arch sim Command**

+-----------------------------------------------------------------------+
| *arch_sim_commands*                                                   |
|                                                                       |
| \# Compile **and** run a testbench                                    |
|                                                                       |
| arch sim AttnUnitTb.arch                                              |
|                                                                       |
| \# Compile only (produce binary, do **not** run)                      |
|                                                                       |
| arch sim \--compile-only \--output attn_tb.bin AttnUnitTb.arch        |
|                                                                       |
| \# Run **with** waveform output                                       |
|                                                                       |
| arch sim \--wave attn_tb.fst AttnUnitTb.arch                          |
|                                                                       |
| \# Run **for** a fixed number **of** cycles                           |
|                                                                       |
| arch sim \--cycles 100000 AttnUnitTb.arch                             |
|                                                                       |
| \# Run **with** code coverage **of** Arch source                      |
|                                                                       |
| arch sim \--coverage AttnUnitTb.arch                                  |
|                                                                       |
| arch coverage report \--format html                                   |
|                                                                       |
| \# Enable SIMD vectorisation (auto-detected; explicit flag forces it) |
|                                                                       |
| arch sim \--simd avx512 AttnUnitTb.arch                               |
|                                                                       |
| \# Produce a C header **for** FFI integration                         |
|                                                                       |
| arch sim \--export-c \--output attn_unit_sim.h AttentionUnit.arch     |
|                                                                       |
| \# Produce a Python binding                                           |
|                                                                       |
| arch sim \--export-python \--output arch_sim.py AttentionUnit.arch    |
|                                                                       |
| \# Produce a Rust crate                                               |
|                                                                       |
| arch sim \--export-rust \--crate-name arch-attn AttentionUnit.arch    |
|                                                                       |
| \# Interactive step-by-step simulation (REPL)                         |
|                                                                       |
| arch sim \--interactive AttnUnitTb.arch                               |
|                                                                       |
| arch\> step 10 \# advance 10 cycles                                   |
|                                                                       |
| arch\> print dut.Scale.scaled                                         |
|                                                                       |
| arch\> break **when** dut.out_valid == true                           |
|                                                                       |
| arch\> continue                                                       |
|                                                                       |
| arch\> wave dump last 50 \# dump 50-cycle waveform snapshot           |
+-----------------------------------------------------------------------+

**20.10 Comparison with Existing Simulation Flows**

  ----------------------------------------------------------------------------------------------------------------------------------------------
  **Capability**                       **Arch Native Sim**             **Verilator**           **VCS / Questa**             **Icarus Verilog**
  ------------------------------------ ------------------------------- ----------------------- ---------------------------- --------------------
  **Requires external tool install**   No --- self-contained binary    Yes --- Verilator       Yes --- commercial licence   Yes --- Icarus

  **Simulation language**              Arch testbench (first-class)    C++ testbench wrapper   SystemVerilog/SV-UVM         Verilog/SV

  **Python integration**               Native auto-generated binding   Via verilator-python    Via VPI (slow)               Via vpipy (slow)

  **Assertion evaluation**             Native --- no overhead          Native                  Native                       Interpreted

  **Waveform output**                  FST (optional, default off)     VCD/FST                 VCD/FSDB                     VCD

  **SIMD vectorisation**               Automatic for Vec\<\> types     Manual with DPI         No                           No

  **Interactive debugger**             Built-in REPL                   GDB on C++              Simulator GUI                No

  **Formal verification target**       Same source → arch formal       Separate sby flow       Jasper/VC Formal             No

  **Licence cost**                     Free (open compiler)            Free                    \$10k--\$500k/year           Free
  ----------------------------------------------------------------------------------------------------------------------------------------------

**21. Parallel Simulation --- Multi-Core Native Execution**

Arch supports parallel cycle-accurate simulation across all available CPU cores. Three levels of parallelism are exploited simultaneously, each enabled by structural invariants that Arch enforces at compile time:

- **DAG-level parallelism:** independent nodes in the same topological level execute concurrently within a single clock cycle.

- **Module-level parallelism:** independent module instances with no intra-cycle data dependency execute on separate threads.

- **Domain-level parallelism:** separate clock domains run on dedicated threads, synchronising only at CDC crossing points and at common clock edges.

These three levels are not in conflict --- the compiler stacks them. A design with 4 clock domains and 16 modules per domain can potentially exploit all three levels simultaneously, distributing work across dozens of cores.

**21.1 Why Parallel Simulation is Hard for SystemVerilog --- and Easy for Arch**

  -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Problem**                      **SystemVerilog**                                                               **Arch**
  -------------------------------- ------------------------------------------------------------------------------- --------------------------------------------------------------------------------
  **Dependency graph**             Dynamic --- known only at runtime; any always block can read/write any signal   Static --- full DAG pre-computed at compile time from single-driver rule

  **Write conflicts**              Any signal can have multiple always block writers --- requires locking          Single-driver rule: exactly one writer per signal --- zero locking needed

  **Evaluation ordering**          Non-deterministic across always blocks --- simulator-defined                    Topological order fixed at compile time --- deterministic on all thread counts

  **Delta cycles**                 Each delta may create new events --- feedback requires convergence detection    No combinational loops --- DAG is acyclic --- single pass per level

  **Clock domain boundaries**      Implicit --- clocks are just signals; no declared partition points              Explicit --- every Clock\<D\> declaration is a partition candidate

  **CDC synchronisation points**   Unknown until runtime --- requires event queue                                  Statically known from domain freq_mhz and synchronizer declarations  

  **Determinism guarantee**        Only with +define+SIM_DETERMINISTIC and restricted coding style                 Structural guarantee --- identical results regardless of thread count
  -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------

**21.2 Level 1 --- DAG-Level (Intra-Cycle) Parallelism**

Within a single clock cycle, the combinational evaluation DAG is partitioned into levels. All nodes at the same level have no dependencies on each other --- they read only from nodes at lower levels or from register state. Nodes at the same level can execute in parallel on separate cores with no synchronisation.

+------------------------------------------------------------------------------------------+
| *dag_levels_comment*                                                                     |
|                                                                                          |
| // Example: attention unit combinational cone                                            |
|                                                                                          |
| // The compiler assigns each node a DAG level at compile time.                           |
|                                                                                          |
| // Nodes at the same level are fully independent.                                        |
|                                                                                          |
| // Level 0 --- reads only from registers or ports (no comb dependency)                   |
|                                                                                          |
| // pe\[0\].a_in, pe\[1\].a_in, pe\[2\].a_in, pe\[3\].a_in                                |
|                                                                                          |
| // pe\[0\].b_in, pe\[1\].b_in, pe\[2\].b_in, pe\[3\].b_in                                |
|                                                                                          |
| // q\[0..63\], k\[0..63\] (from RAM read, registered)                                    |
|                                                                                          |
| // Level 1 --- depends only on level-0 nodes                                             |
|                                                                                          |
| // pe\[0\].product = pe\[0\].a_in \* pe\[0\].b_in ← parallel with pe\[1..3\]             |
|                                                                                          |
| // pe\[1\].product = pe\[1\].a_in \* pe\[1\].b_in                                        |
|                                                                                          |
| // pe\[2\].product = pe\[2\].a_in \* pe\[2\].b_in                                        |
|                                                                                          |
| // pe\[3\].product = pe\[3\].a_in \* pe\[3\].b_in                                        |
|                                                                                          |
| // dot_partial\[0\] = q\[0\] \* k\[0\] ← parallel with above                             |
|                                                                                          |
| // dot_partial\[1\] = q\[1\] \* k\[1\]                                                   |
|                                                                                          |
| // \... (64 independent multiplies at level 1)                                           |
|                                                                                          |
| // Level 2 --- depends on level-1 nodes                                                  |
|                                                                                          |
| // pe\[0\].sum_out = pe\[0\].sum_in + pe\[0\].product ← chain dependency                 |
|                                                                                          |
| // dot_acc = reduce_add(dot_partial\[0..63\]) ← tree reduction                           |
|                                                                                          |
| // Level 3                                                                               |
|                                                                                          |
| // pe\[1\].sum_out = pe\[1\].sum_in + pe\[1\].product (pe\[1\].sum_in = pe\[0\].sum_out) |
|                                                                                          |
| // scaled = dot_acc \* RECIP_SQRT \>\> 8                                                 |
|                                                                                          |
| // The generated parallel kernel dispatches each level to a thread pool.                 |
|                                                                                          |
| // Threads at level N+1 start only after all level-N threads complete.                   |
|                                                                                          |
| // This is a barrier per DAG level --- typically 3--8 barriers per cycle.                |
+------------------------------------------------------------------------------------------+

> ◈ The number of DAG levels (and therefore the number of barriers per cycle) is printed by arch sim \--stats. Flat designs with wide parallel datapaths (like systolic arrays) typically have 4--6 levels. Deeply chained designs may have more but each level has fewer nodes.

**21.3 Level 2 --- Module-Level Parallelism**

Module instances that are independent within a cycle --- no signal flows from one to the other within that cycle --- are assigned to separate worker threads. The compiler computes the inter-module dependency graph at elaboration time and partitions modules into independent groups.

+-------------------------------------------------------------------------------+
| *module_parallel.arch*                                                        |
|                                                                               |
| // A top-level AI accelerator with independent processing lanes               |
|                                                                               |
| **module** AcceleratorTop                                                     |
|                                                                               |
| **param** NUM_LANES: **const** = 8;                                           |
|                                                                               |
| **port** clk: **in** Clock\<SysDomain\>;                                      |
|                                                                               |
| **port** rst: **in** Reset\<Sync\>;                                           |
|                                                                               |
| // 8 independent attention heads --- no intra-cycle data flow between them    |
|                                                                               |
| // The compiler identifies these as independent and assigns each to a thread. |
|                                                                               |
| generate **for** i **in** 0..NUM_LANES-1                                      |
|                                                                               |
| **inst** head\[i\]: AttentionUnit                                             |
|                                                                               |
| **param** D_K = 64;                                                           |
|                                                                               |
| **param** SEQ_LEN = 2048;                                                     |
|                                                                               |
| **clk \<- clk;                                                      |
|                                                                               |
| **rst \<- rst;                                                      |
|                                                                               |
| **in_valid \<- head_in_valid\[i\];                                  |
|                                                                               |
| **in_token \<- head_in_token\[i\];                                  |
|                                                                               |
| **out_ready \<- head_out_ready\[i\];                                |
|                                                                               |
| **out_score -\> head_out_score\[i\];                                |
|                                                                               |
| **end** **inst** head\[i\]                                                    |
|                                                                               |
| **end** generate **for** i                                                    |
|                                                                               |
| // Aggregator --- depends on all head outputs                                 |
|                                                                               |
| // Assigned to its own thread; starts after all head\[i\] threads complete    |
|                                                                               |
| **inst** agg: ScoreAggregator                                                 |
|                                                                               |
| **param** N = NUM_LANES;                                                      |
|                                                                               |
| generate **for** i **in** 0..NUM_LANES-1                                      |
|                                                                               |
| **score_in\[i\] \<- head_out_score\[i\];                            |
|                                                                               |
| **end** generate **for** i                                                    |
|                                                                               |
| **end** **inst** agg                                                          |
|                                                                               |
| **end** **module** AcceleratorTop                                             |
|                                                                               |
| // Compiler partitions the module graph:                                      |
|                                                                               |
| //                                                                            |
|                                                                               |
| // Thread 0: head\[0\] ─┐                                                     |
|                                                                               |
| // Thread 1: head\[1\] ─┤                                                     |
|                                                                               |
| // Thread 2: head\[2\] ─┤ barrier → Thread 0: agg                             |
|                                                                               |
| // Thread 3: head\[3\] ─┤                                                     |
|                                                                               |
| // \... ─┤                                                                    |
|                                                                               |
| // Thread 7: head\[7\] ─┘                                                     |
|                                                                               |
| //                                                                            |
|                                                                               |
| // All 8 head instances run in parallel.                                      |
|                                                                               |
| // agg runs after all heads complete --- data dependency enforced by barrier. |
+-------------------------------------------------------------------------------+

**21.4 Level 3 --- Domain-Level Parallelism**

Different clock domains run on dedicated threads. Each domain thread advances through time at its own pace. Threads synchronise only when they reach a common time point (e.g. both have a rising edge at t=8ns) or when a CDC crossing is about to transfer data. This is the coarsest and most efficient form of parallelism --- domain threads may run thousands of cycles before needing to synchronise.

+-----------------------------------------------------------------------------------------+
| *domain_parallel.arch*                                                                  |
|                                                                                         |
| // Multi-domain AI system: compute core + memory interface + PCIe link                  |
|                                                                                         |
| **domain** ComputeDomain { freq_mhz: 500 **end** **domain** ComputeDomain // 2ns period |
|                                                                                         |
| **domain** HbmDomain { freq_mhz: 300 **end** **domain** HbmDomain // 3.33ns period      |
|                                                                                         |
| **domain** PcieDomain { freq_mhz: 250 **end** **domain** PcieDomain // 4ns period       |
|                                                                                         |
| // LCM(2, 3.33, 4) ≈ 20ns --- threads synchronise every 20ns of sim time.               |
|                                                                                         |
| // ComputeDomain runs 10 cycles, HbmDomain runs 6 cycles, PcieDomain runs 5 cycles      |
|                                                                                         |
| // before the next common synchronisation point.                                        |
|                                                                                         |
| // Between synchronisation points, each domain thread runs independently:               |
|                                                                                         |
| //                                                                                      |
|                                                                                         |
| // Core 0: ComputeDomain thread                                                         |
|                                                                                         |
| // t=0: cycle 1                                                                         |
|                                                                                         |
| // t=2: cycle 2                                                                         |
|                                                                                         |
| // t=4: cycle 3 ← CDC transfer to HbmDomain scheduled at t=4                            |
|                                                                                         |
| // t=4: \[post CDC data to shared buffer; HbmDomain thread reads it at t=6.67\]         |
|                                                                                         |
| // t=6: cycle 4                                                                         |
|                                                                                         |
| // \...                                                                                 |
|                                                                                         |
| //                                                                                      |
|                                                                                         |
| // Core 1: HbmDomain thread                                                             |
|                                                                                         |
| // t=0: cycle 1                                                                         |
|                                                                                         |
| // t=3.33: cycle 2                                                                      |
|                                                                                         |
| // t=6.67: cycle 3 ← reads CDC data posted by ComputeDomain at t=4                      |
|                                                                                         |
| // \...                                                                                 |
|                                                                                         |
| //                                                                                      |
|                                                                                         |
| // Core 2: PcieDomain thread                                                            |
|                                                                                         |
| // t=0: cycle 1                                                                         |
|                                                                                         |
| // t=4: cycle 2                                                                         |
|                                                                                         |
| // t=8: cycle 3                                                                         |
|                                                                                         |
| // \...                                                                                 |
|                                                                                         |
| // CDC crossing --- DESIGN NOTE: the `crossing` block below is not implemented (§5.2);  |
| // the shipped mechanism is a `synchronizer` or dual-clock `fifo` instance.             |
|                                                                                         |
| **crossing** compute_to_hbm                                                             |
|                                                                                         |
| **from**: ComputeDomain,                                                                |
|                                                                                         |
| **to**: HbmDomain,                                                                      |
|                                                                                         |
| **sync**: two_flop,                                                                     |
|                                                                                         |
| data: compute_req -\> hbm_req,                                                          |
|                                                                                         |
| **end** **crossing** compute_to_hbm                                                     |
|                                                                                         |
| // The compiler generates a lock-free SPSC queue between the two domain threads.        |
|                                                                                         |
| // ComputeDomain pushes; HbmDomain polls at its own clock rate.                         |
|                                                                                         |
| // No global lock needed --- producer and consumer are on separate cores.               |
+-----------------------------------------------------------------------------------------+

> *⚑ The synchronisation point schedule --- when domain threads must rendezvous --- is pre-computed from the domain frequency declarations at compile time. It is a static sorted array, not a dynamic event queue. No global simulation clock exists at runtime; each thread maintains its own local time and advances until the next rendezvous.*

**21.5 The Parallel Simulation Scheduler**

The runtime parallel scheduler has three components, all generated at compile time with no dynamic allocation:

  ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Component**           **Implementation**                                                       **Role**
  ----------------------- ------------------------------------------------------------------------ ---------------------------------------------------------------------------------
  **Thread pool**         Fixed-size OS thread pool, one thread per physical core (configurable)   Executes DAG-level and module-level work items

  **DAG barrier**         Cache-line-padded atomic counter per DAG level                           Enforces level ordering within a cycle; threads decrement on completion

  **Domain rendezvous**   Static rendezvous table: (sim_time, domain_set) pairs                    Defines when domain threads must synchronise; computed from LCM of all freq_mhz

  **CDC channel**         Lock-free single-producer single-consumer ring buffer per crossing       Transfers data between domain threads without a global lock

  **Work queue**          Per-thread work-stealing deque                                           Balances load across cores when module partitions are uneven
  ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------

**21.6 Enabling Parallel Simulation**

+-----------------------------------------------------------------------------------------+
| *parallel_commands*                                                                     |
|                                                                                         |
| \# Auto-detect core count **and** use all available cores                               |
|                                                                                         |
| arch sim \--parallel AttnUnitTb.arch                                                    |
|                                                                                         |
| \# Explicit core count                                                                  |
|                                                                                         |
| arch sim \--parallel \--cores 16 AttnUnitTb.arch                                        |
|                                                                                         |
| \# Domain-level parallelism only (safest; recommended **for** first run)                |
|                                                                                         |
| arch sim \--parallel \--strategy **domain** AttnUnitTb.arch                             |
|                                                                                         |
| \# All three levels (maximum throughput)                                                |
|                                                                                         |
| arch sim \--parallel \--strategy all AttnUnitTb.arch                                    |
|                                                                                         |
| \# Show parallelism analysis --- partition report before running                        |
|                                                                                         |
| arch sim \--parallel \--report-partition AttnUnitTb.arch                                |
|                                                                                         |
| \# Pin **domain** threads **to** specific cores (NUMA-aware)                            |
|                                                                                         |
| arch sim \--parallel \--pin ComputeDomain:0,HbmDomain:1,PcieDomain:2 AttnUnitTb.arch    |
|                                                                                         |
| \# Profile parallel efficiency (prints per-core utilisation **and** barrier wait times) |
|                                                                                         |
| arch sim \--parallel \--profile AttnUnitTb.arch                                         |
|                                                                                         |
| \# Output example:                                                                      |
|                                                                                         |
| \# Core 0 (ComputeDomain): 94.2% active, 5.8% waiting at barriers                       |
|                                                                                         |
| \# Core 1 (HbmDomain): 87.1% active, 12.9% waiting at barriers                          |
|                                                                                         |
| \# Core 2 (PcieDomain): 61.4% active, 38.6% waiting at barriers                         |
|                                                                                         |
| \# Core 3--7 (**module** pool): 91.3% active avg                                        |
|                                                                                         |
| \# Parallel efficiency: 88.6% (ideal: 100%)                                             |
|                                                                                         |
| \# Bottleneck: PcieDomain --- consider splitting into 2 subdomains                      |
+-----------------------------------------------------------------------------------------+

**21.7 Partition Report**

The \--report-partition flag prints the full parallel decomposition before running, so the designer can understand and tune the partition before committing to a long simulation run.

+--------------------------------------------------------------------------+
| *partition_report*                                                       |
|                                                                          |
| \$ arch sim \--parallel \--report-partition AcceleratorTop.arch          |
|                                                                          |
| PARALLEL SIMULATION PARTITION REPORT                                     |
|                                                                          |
| ======================================                                   |
|                                                                          |
| Clock Domains (**domain**-level threads):                                |
|                                                                          |
| ComputeDomain 500 MHz Core 0                                             |
|                                                                          |
| HbmDomain 300 MHz Core 1                                                 |
|                                                                          |
| PcieDomain 250 MHz Core 2                                                |
|                                                                          |
| Rendezvous period: 20 ns (10/6/5 cycles respectively)                    |
|                                                                          |
| Module Partitions (**module**-level threads within ComputeDomain):       |
|                                                                          |
| Group A (parallel): head\[0\], head\[1\], head\[2\], head\[3\]           |
|                                                                          |
| head\[4\], head\[5\], head\[6\], head\[7\]                               |
|                                                                          |
| → Assigned **to** Core 0 thread pool (8 workers)                         |
|                                                                          |
| Group B (sequential after A): agg                                        |
|                                                                          |
| → Assigned **to** Core 0 after barrier                                   |
|                                                                          |
| DAG Levels (intra-cycle, within each **module**):                        |
|                                                                          |
| AttentionUnit: 6 levels                                                  |
|                                                                          |
| Level 0: 32 nodes (register reads, **port** inputs)                      |
|                                                                          |
| Level 1: 64 nodes (element-wise multiply) ← SIMD-vectorised              |
|                                                                          |
| Level 2: 8 nodes (partial reduce)                                        |
|                                                                          |
| Level 3: 4 nodes (**full** reduce, scale)                                |
|                                                                          |
| Level 4: 2 nodes (softmax, value-weight)                                 |
|                                                                          |
| Level 5: 1 node (output mux)                                             |
|                                                                          |
| CDC Channels:                                                            |
|                                                                          |
| compute_to_hbm: SPSC ring, **depth** 4 Core 0 → Core 1                   |
|                                                                          |
| hbm_to_pcie: SPSC ring, **depth** 2 Core 1 → Core 2                      |
|                                                                          |
| Estimated Parallel Efficiency:                                           |
|                                                                          |
| Domain-level: \~88% (PcieDomain underloaded)                             |
|                                                                          |
| Module-level: \~95% (8 balanced head instances)                          |
|                                                                          |
| DAG-level: \~82% (6 levels → 5 barriers per cycle)                       |
|                                                                          |
| Combined: \~70% **on** 11 cores (ideal speedup: 7.7×)                    |
|                                                                          |
| Recommendation:                                                          |
|                                                                          |
| PcieDomain has low utilisation. If PCIe logic can be partitioned,        |
|                                                                          |
| consider splitting into PcieRxDomain **and** PcieTxDomain **to** improve |
|                                                                          |
| **domain**-level balance.                                                |
+--------------------------------------------------------------------------+

**21.8 Determinism Guarantee**

Parallel Arch simulation is guaranteed to produce bit-identical results to sequential simulation, regardless of the number of cores, OS thread scheduling, or hardware memory ordering. This guarantee rests on three structural properties:

  ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Property**                 **Guarantee**                                                                                                             **Mechanism**
  ---------------------------- ------------------------------------------------------------------------------------------------------------------------- --------------------------------------------------------------------------------------------------------------------------------------------------------
  **No write conflicts**       Two threads never write the same signal in the same cycle                                                                 Single-driver rule enforced at compile time --- provably no shared write sites

  **Read-after-write order**   A thread reading a signal always reads the value from the previous cycle, not from a concurrent write in the same cycle   Register commit barrier: all next-state values computed before any state update; committed atomically after all threads complete their comb evaluation

  **Evaluation order**         The result of every combinational expression is identical regardless of which core evaluates it                           DAG level barriers ensure level N+1 never starts before level N completes on all threads; no speculative reads across levels

  **CDC channel ordering**     Data crosses domain boundaries in the correct cycle-relative order                                                        SPSC ring buffers are sequentially consistent by construction; no reordering possible
  ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------

> ◈ ✓ Determinism is a theorem, not a best-effort property. A simulation that passes on 1 core will produce the same assertion results on 64 cores. This is not true of Verilog parallel simulation, where some tools require +define+NONDETERMINISM_WARNINGS to catch ordering bugs.

**21.9 Performance Scaling**

Achievable speedup depends on the design\'s inherent parallelism --- the ratio of independent work to synchronisation overhead. Designs well-suited to Arch parallel simulation share a common structure: multiple independent processing lanes (attention heads, systolic PE rows, network ports) within each clock domain.

  ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Design Type**                                          **Parallelism Profile**                                      **Expected Speedup (8 cores)**   **Expected Speedup (32 cores)**
  -------------------------------------------------------- ------------------------------------------------------------ -------------------------------- ---------------------------------
  **Single-domain, deeply chained pipeline**               Low --- chain creates DAG depth with few wide levels         1.5--2×                          2--3×

  **Single-domain, wide parallel array (e.g. systolic)**   Medium --- many independent PEs at same DAG level            3--5×                            5--8×

  **Multi-domain with balanced loads**                     High --- domain threads run independently most of the time   5--7×                            10--18×

  **Multi-domain + wide arrays per domain**                Very high --- all three parallelism levels active            6--8×                            15--25×

  **AI accelerator (attention + systolic + HBM)**          Very high --- matches Arch\'s design target                  7--9×                            18--30×
  ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------

> *⚑ Speedup beyond the number of clock domains is achieved by module-level and DAG-level parallelism within each domain thread. A 4-domain design on 32 cores can still achieve 20× speedup if each domain has sufficient internal parallelism.*

**21.10 Parallel Simulation vs External Tools**

  -------------------------------------------------------------------------------------------------------------------------------------------------------------------------
                                  **Arch parallel sim**             **Verilator \--threads**                 **VCS \--parallel**            **Cadence Incisive parallel**
  ------------------------------- --------------------------------- ---------------------------------------- ------------------------------ -------------------------------
  **Determinism guarantee**       Structural --- always identical   Best-effort --- non-det warnings exist   Tool-specific flags required   Tool-specific flags required

  **Domain-aware partitioning**   Automatic from Clock\<D\> decls   Manual pragma annotations                Manual partition file          Manual partition file

  **Lock-free CDC channels**      Yes --- SPSC ring per crossing    No --- shared memory with locks          No                             No

  **Partition report**            arch sim \--report-partition      No built-in report                       Separate analysis step         Separate analysis step

  **Work stealing**               Yes --- per-thread deque          Yes                                      Yes                            Yes

  **SIMD + parallel combined**    Yes --- stacked automatically     Manual --- separate \--simd flags        No                             No

  **Speedup on AI designs**       18--30× (32 cores)                5--12× (32 cores)                        8--15× (32 cores)              8--15× (32 cores)
  -------------------------------------------------------------------------------------------------------------------------------------------------------------------------

**22. Transaction Level Modeling (TLM)**

> **Compiler-supported subset (2026-05-13).** Current ARCH TLM is **synthesizable TLM**: a cycle-accurate RTL-lowered method interface, not a separate LT/AT simulation API. The implemented syntax is `tlm_method name(args) -> Ret: blocking;` and `tlm_method name(args) -> Ret: out_of_order tags N;` inside `bus`. Initiator calls appear only inside `thread` bodies as direct RHS assignments (`dst <= port.method(args);`) or RHS-fork issues (`dst <= fork port.method(args); ... join all;`). Counted `for` loops inside initiator threads may contain serialized direct blocking TLM assignments: literal loops are unrolled and runtime loops lower to a loop counter plus issue/wait states. Target method bodies reuse ordinary thread lowering before generated response states, so assignments, waits, `if`, counted `for`, `fork`/`join`, `lock`, and branch-local `return expr;` are supported on the target side. Multiple direct worker threads, `generate_for` workers, direct-call `fork ... and ... join` cohorts, RHS-fork groups, and `lock`-protected TLM calls lower to one generated method driver with request arbitration and response routing. There is no supported `Future<T>`, `await`, user-visible `Token<T>`, `pipelined`, or `burst` API today.

Arch supports Transaction Level Modeling (TLM) as a first-class abstraction layer above handwritten RTL signal plumbing. At the TLM level, modules communicate by calling methods on typed interfaces rather than by manually declaring every request/response wire. A memory read is `membus.read(addr) -> data` in source, and the compiler lowers that call to synthesizable valid/ready request/response wires, tags when requested, and state machines.

**22.1 Synthesizable TLM Semantics**

The current compiler implements synthesizable, RTL-backed, cycle-accurate TLM lowering only. A method call is source-level sugar over generated request/response wires and generated state machines. `arch sim` is the executable semantics for the lowered design and runs the generated C++ mirror of that RTL-lowered structure. `arch sim --thread-sim both` and Verilator simulation are the equivalence/codegen checks. Separate LT/AT timing modes, timing annotations, and selective refinement flags are not part of the implemented compiler surface.

**22.2 Transaction Concurrency --- Current Compiler Model**

The current compiler keeps each returned value direct (`T`, not `Future<T>`) and gets concurrency from ordinary hardware structure: multiple worker threads, `generate_for` worker arrays, direct-call `fork/join` branches, or RHS-fork issue groups. This keeps the source close to the generated RTL and avoids a separate lifetime model.

**22.2.1 blocking --- Serial, Caller Suspends**

+---------------------------------------------------------------------------+
| *blocking_method.arch*                                                    |
|                                                                           |
| // The caller suspends until the response is received.                    |
|                                                                           |
| // Next call cannot issue until this one completes.                       |
|                                                                           |
| // Correct for: APB, AHB single-transfer, simple memory-mapped registers. |
|                                                                           |
| bus Mem                                                                   |
|                                                                           |
| tlm_method **read**(addr: UInt\<32\>) -\> UInt\<64\>: blocking;           |
|                                                                           |
| end bus Mem                                                               |
|                                                                           |
| // In a sequence body --- call 2 cannot start until call 1 returns.       |
|                                                                           |
| // Total time: 4 + 4 = 8 cycles. Serial.                                  |
|                                                                           |
| thread driver on clk rising, rst high                                     |
|                                                                           |
| d0 <= mem.**read**(32'h1000);                                             |
|                                                                           |
| d1 <= mem.**read**(32'h2000);                                             |
|                                                                           |
| end thread driver                                                         |
+---------------------------------------------------------------------------+

**22.2.2 Worker Cohorts --- Multiple Outstanding, In-Order Responses**

+-----------------------------------------------------------------------------------+
| *tlm_worker_cohort.arch*                                                          |
|                                                                                   |
| // Each worker is written as a direct blocking-style call.                         |
|                                                                                   |
| // The compiler arbitrates requests and routes responses by issue-order FIFO.      |
|                                                                                   |
| bus Mem                                                                           |
|                                                                                   |
| tlm_method read(addr: UInt\<32\>) -\> UInt\<64\>: blocking;                       |
|                                                                                   |
| end bus Mem                                                                       |
|                                                                                   |
| thread workers on clk rising, rst high                                            |
|                                                                                   |
| fork                                                                              |
|                                                                                   |
| d0 <= mem.read(32'h1000);                                                         |
|                                                                                   |
| and                                                                               |
|                                                                                   |
| d1 <= mem.read(32'h2000);                                                         |
|                                                                                   |
| join                                                                              |
|                                                                                   |
| end thread workers                                                                |
|                                                                                   |
+-----------------------------------------------------------------------------------+

The same cohort lowering is available for multiple direct named worker threads and for `generate_for` worker arrays. Current shape restriction: each worker/branch is exactly one assignment, `dst <= port.method(args);`, and all workers use the same clock/reset.

Literal counted loops inside one initiator thread are unrolled before TLM
state-machine lowering:

```
thread driver on clk rising, rst high
  for i in 0..7
    ack <= mem.read(i.zext<32>());
  end for
end thread driver
```

The unrolled call sites still drive one physical request/response interface for
`mem.read`. They do not create multiple SystemVerilog drivers. If the call
sites are in one sequential thread, they are normally mutually exclusive FSM
states and the compiler's default priority selection is only the generated mux
shape.

For independent workers sharing one method, a `lock` block plus a matching
`resource` declaration makes the request-side arbitration policy explicit:

```
resource mem_ch: mutex<round_robin>;

generate_for lane in 0..3
  thread Worker_lane on clk rising, rst high
    lock mem_ch
      ack[lane] <= mem.read(lane.zext<32>());
    end lock mem_ch
  end thread Worker_lane
end generate_for
```

`mutex<round_robin>` emits a rotating grant pointer. Other grouped direct
initiator call sites that do not name a resource are still electrically
single-driver, but use the compiler's default priority selection.

RHS-fork groups express timed issue inside one thread without introducing `Future<T>`:

```
thread driver on clk rising, rst high
  d0 <= fork mem.read(32'h1000);
  wait 1 cycle;
  d1 <= fork mem.read(32'h2000);
  join all;
  checksum <= d0 +% d1;
end thread driver
```

`dst <= fork port.method(args);` issues a nonblocking request and lets the thread continue. `join all;` waits for all forked issues in the group. RHS-fork groups contain direct forked TLM assignments plus literal `wait N cycle;` offsets before the join. After the join, they may contain a compute-only tail made of sequential assignments and nested compute-only `if`/`elsif`/`else` branches.

**22.2.3 out_of_order tags N --- Multiple Outstanding, Any-Order Responses**

+----------------------------------------------------------------------------------------+
| *ooo_method.arch*                                                                      |
|                                                                                        |
| // Tags are compiler-managed wires, not user-visible Token values.                     |
|                                                                                        |
| bus Mem                                                                                |
|                                                                                        |
| tlm_method read(addr: UInt\<32\>) -\> UInt\<64\>: out_of_order tags 2;                 |
|                                                                                        |
| end bus Mem                                                                            |
|                                                                                        |
| thread workers on clk rising, rst high                                                 |
|                                                                                        |
| fork                                                                                   |
|                                                                                        |
| d0 <= mem.read(32'h1000);                                                              |
|                                                                                        |
| and                                                                                    |
|                                                                                        |
| d1 <= mem.read(32'h2000);                                                              |
|                                                                                        |
| join                                                                                   |
|                                                                                        |
| end thread workers                                                                     |
|                                                                                        |
+----------------------------------------------------------------------------------------+

For `out_of_order tags N`, the bus flattens two extra wires per method: `<method>_req_tag` and `<method>_rsp_tag`. The initiator cohort assigns one tag per worker and routes response data by `rsp_tag`. A target TLM thread latches `req_tag` with the method arguments and echoes it on `rsp_tag`.

**22.2.3a Mixed-Class Fork Groups Are Rejected**

A direct-call `fork ... and ... join` issue group (§22.2.2) must use one concurrency class across every branch: all `blocking`, or all `out_of_order` on methods with the same `tags N`-bearing declaration shape. Placing one `blocking` call and one `out_of_order` call in the same fork group is a compile-time error:

```
fork issue group mixes blocking and out_of_order calls (`m.read` is blocking,
`m.read_ooo` is out_of_order tags 2); split into separate fork groups or make
the classes uniform
```

Split the branches into two separate `fork ... and ... join` threads instead — one per class — or change the method declarations so every branch in the group calls methods of the same class. RHS-fork groups (`dst <= fork port.method(args); ... join all;`, §22.2.2) already require every forked issue in the group to target one method, so they cannot mix classes either; that restriction predates this one and is unchanged.

This restriction exists because the generated-thread cohort lowering groups direct-call fork branches by `(port, method)` and only recognizes a cohort once two or more branches share one method. A fork group that mixes classes always calls two *different* methods (concurrency mode is fixed per `tlm_method` declaration), so each class's branch count is checked independently — an unbalanced mix (e.g. two `blocking` branches plus one `out_of_order` branch) could satisfy the cohort check for the repeated class while the compiler had no path left to lower the other branch at all. The check above runs before cohort grouping and rejects every mixed-class shape up front, regardless of how many branches each class has.

**22.2.3b `out_of_order tags N` --- Recommended Bound**

`N` in `tlm_method name(args) -> Ret: out_of_order tags N;` is the literal bit width of the two compiler-generated carrier wires, `<method>_req_tag` and `<method>_rsp_tag` --- it is not a count of tags that the compiler widens with `$clog2`. A cohort or fork group with `W` outstanding workers needs `N` such that `2^N >= W`; the compiler checks this at lowering time and rejects an undersized `N` with `` `{port}.{method}` has {W} workers but only {2^N} out-of-order tags; increase `tags` width ``. Because `N` sets the carrier width directly, it is also the width of every downstream tag-drive mux and per-response tag comparator the lowering generates.

**Recommended cap: `N <= 8`** (256 addressable tags). Every current worker cohort, `fork ... and ... join` group, and RHS-fork group in the test suite and examples uses a single-digit number of outstanding requests, so 8 bits of tag space is generous headroom for TLM's intended fast-prototyping role (see the positioning note in §22.1) without carrying unused carrier width through request/response plumbing.

The compiler does not enforce this cap today. `tags 64` and `tags 128` both compile cleanly, each producing an exactly `N`-bit-wide `req_tag`/`rsp_tag` carrier (`logic [63:0]` / `logic [127:0]`) with no truncation, silent promotion, or width mismatch; the internal tag-capacity check (`tag_slots = 2^N`) explicitly guards `N >= 64` against a wrapping left-shift, so there is no overflow defect at large `N` either. Treat `N <= 8` as design guidance to keep generated hardware lean, not as a compiler-checked limit.

**22.2.4 Generated Code Shape**

Grouped/looped initiator call sites are lowered to one generated driver per
TLM method signal. The compiler splits large request-valid reductions,
response-ready reductions, payload muxes, default-priority grants, and
round-robin grant terms into intermediate wires. This keeps generated
SystemVerilog line lengths bounded for large unrolled TLM traces and avoids
simulator/preprocessor limits such as Verilator's per-line token cap.

**22.2.5 Unsupported APIs**

`Future<T>`, `await`, user-visible `Token<T>`, `pipelined`, and `burst` are not part of the current language surface. Current RTL-backed TLM intentionally uses worker threads, RHS-fork groups, and hidden compiler-managed tags instead.

**22.2.6 Refining TLM into Explicit Threads**

Synthesizable TLM is intended to be a refinement bridge, not a separate
simulation world. A useful development flow is:

1. Write the early model as `tlm_method` calls to lock down the transaction
   contract: method name, argument types, return type, ordering, tag width,
   latency assumptions, and payload checksum behavior.
2. Validate that contract with `arch sim`, `arch sim --thread-sim both`, and
   Verilator simulation.
3. When a protocol needs channel-level optimization, rewrite the method boundary
   into an explicit `bus` signal bundle and ordinary `thread` bodies that drive
   those signals.
4. Keep the same C++/Python golden checks at the module boundary while replacing
   the internal TLM call with explicit handshake logic.

The explicit-thread version should preserve the observable method contract:

- Request payload fields become bus signals driven under `req_valid &&
  req_ready`.
- Return values become response payload signals sampled under `rsp_valid &&
  rsp_ready`.
- `out_of_order tags N` becomes an explicit request ID and response ID with the
  same width and routing rule.
- A blocking call becomes a caller thread that issues one request and waits for
  its matching response before continuing.
- An RHS-fork group or worker cohort becomes multiple explicit worker threads
  plus arbitration and response routing.
- A target method body becomes a target thread that latches request args,
  performs waits/compute, and later drives the response channel.

Abbreviated contract-mapping sketch:

```arch
bus MemReqRsp
  signal req_valid: out Bool;
  signal req_ready: in Bool;
  signal req_addr: out UInt<32>;
  signal rsp_valid: in Bool;
  signal rsp_ready: out Bool;
  signal rsp_data: in UInt<64>;
end bus MemReqRsp

module ExplicitLoad
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port mem: initiator MemReqRsp;
  reg data_r: UInt<64> reset rst => 0;

  thread load_once on clk rising, rst high
    wait until mem.req_ready;
    // In the real explicit implementation, separate comb/default-comb logic
    // drives req_valid and req_addr and keeps them stable until req_ready.
    wait until mem.rsp_valid;
    data_r <= mem.rsp_data;
  end thread load_once
end module ExplicitLoad
```

In real code, drive the request/response valid/ready defaults from `comb` or
default-comb logic and keep all payload stability rules explicit. The generated
TLM SVA (`_auto_tlm_*_stable`) is a useful reference for what the explicit
protocol should preserve.

Use explicit threads instead of `tlm_method` when any of these become central to
the design:

- Separate request/address/data/response channels with independent backpressure.
- Beat-by-beat burst interleaving or per-beat arbitration.
- Timing closure around registered ready/valid paths.
- Protocol-specific error, retry, cancellation, or ordering rules.
- Area/power work where the generated generic TLM driver is too conservative.

**22.3 Concurrency Mode Comparison**

  ----------------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Mode**                 **Return Type**       **Caller Blocks?**          **Multiple Outstanding?**       **Response Order**      **Models**
  ------------------------ --------------------- --------------------------- ------------------------------- ----------------------- ---------------------------------
  **blocking**             T directly            Yes per worker              Yes via worker cohorts          Issue order FIFO        MMIO, simple memory, in-order pools

  **out_of_order tags N**  T directly + tags     Yes per worker              Yes via worker cohorts          Any order by rsp_tag    Small tagged memories / responders

  ----------------------------------------------------------------------------------------------------------------------------------------------------------------------

**22.4 Current TLM Boundaries**

The implemented TLM surface ends here. Older sketches for `Future<T>`, `await`, `pipelined method`, `burst`, LT/AT simulation modes, selective refinement flags, user-visible token APIs, and the retired `implement` pool direction have been removed from the normative spec because they are not accepted by the current compiler. Current TLM status, remaining work, and historical pivots are tracked in `doc/archive/plan_tlm_method.md`.

Use the implemented forms above for all current RTL-backed TLM work:

- Declare `tlm_method ... : blocking;` or `tlm_method ... : out_of_order tags N;` inside a `bus`.
- Implement a target as `thread port.method(args) on clk rising, rst high ... return expr; end thread port.method`.
- Call from an initiator only inside a `thread`, as `dst <= port.method(args);` or `dst <= fork port.method(args); ... join all;`.
- Use counted `for` loops for repeated serialized direct blocking call sites inside one initiator thread; runtime bounds are supported for the serialized case.
- Use `lock RESOURCE ... end lock RESOURCE` plus `resource RESOURCE: mutex<round_robin>;` when independent workers share a TLM method and require round-robin request arbitration.
- Express multiple outstanding requests with worker threads, `generate_for` workers, direct-call `fork ... and ... join`, or RHS-fork groups.
- Keep every branch of one `fork ... and ... join` group the same concurrency class (§22.2.3a); keep `out_of_order tags N` at `N <= 8` (§22.2.3b).

**25. AI-Assisted Hardware Design Workflow**

Arch is designed for AI-assisted hardware generation. This section describes how the workflow operates in practice --- how a designer interacts with an AI assistant to produce correct Arch, why the full language specification does not need to be in the AI\'s context window, and what a minimal, effective AI context looks like.

**25.1 Why the Full Spec Does Not Need to Be in Context**

A large language model assisting with Arch hardware design does not need the complete specification in its context window. Three properties of the language make this possible:

- **Uniform construct schema:** every Arch construct --- fifo, pipeline, cam, crossbar, scoreboard --- has identical structure: param / port / body / verification / end keyword Name. An AI that knows the schema for one construct knows the shape for all of them. Novel constructs do not require novel syntax.

- **Compiler as verifier:** the Arch compiler produces precise, structured error messages that name the construct, the signal, the type mismatch, and the line. When generated code contains an error, the compiler output is sufficient context for the AI to self-correct --- without consulting the spec. The compiler replaces the spec in the feedback loop.

- **Intent-to-construct mapping:** hardware intent maps unambiguously to an Arch construct. A FIFO is always fifo. A state machine is always fsm. A pipelined datapath is always pipeline. The AI does not need to choose between implementation strategies --- it needs to identify the right construct and fill in the schema.

**25.2 The Core Workflow**

The practical AI-assisted Arch design loop has four steps, typically completing in two to four iterations:

+-----------------------------------------------------------------------------------------+
| *workflow_steps*                                                                        |
|                                                                                         |
| Step 1 --- Designer states intent **in** natural language                               |
|                                                                                         |
| \'I need a 4-**stage** AXI4 **read** **pipeline** **with** a 16-entry scoreboard        |
|                                                                                         |
| that handles **out**-**of**-order responses **and** stalls **on** structural hazards.\' |
|                                                                                         |
| Step 2 --- AI generates Arch                                                            |
|                                                                                         |
| The AI identifies the constructs (**pipeline**, scoreboard, **bus** Axi4),        |
|                                                                                         |
| applies the uniform schema **to** each, **and** emits Arch source.                      |
|                                                                                         |
| It uses **todo**! **for** any body it is uncertain about.                               |
|                                                                                         |
| Step 3 --- Designer runs the compiler                                                   |
|                                                                                         |
| arch check ReadPipeline.arch                                                            |
|                                                                                         |
| The compiler emits zero errors, **or** precise typed errors.                            |
|                                                                                         |
| Step 4 --- AI **self**-corrects **from** compiler output                                |
|                                                                                         |
| Compiler error: \'ReadPipeline: **port** rid has **type** UInt\<4\>                     |
|                                                                                         |
| but scoreboard token expects UInt\<ID_W\>;                                              |
|                                                                                         |
| declare **param** ID_W: **const** = 4 **or** widen token.\'                             |
|                                                                                         |
| AI fixes the **param** declaration. No spec lookup required.                            |
+-----------------------------------------------------------------------------------------+

**25.3 What Goes in the AI Context Window**

The effective AI context for Arch hardware design has three components, all compact:

  ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
  **Component**                          **Size**            **Content**                                                                  **Purpose**
  -------------------------------------- ------------------- ---------------------------------------------------------------------------- --------------------------------------------------------------
  **Arch AI Reference Card**             \~400 lines         Construct catalog, universal schema, type table, one example per construct   Activates construct knowledge --- fits in one context window

  **Design intent**                      5--20 lines         Natural language description of the block to build                           Specifies what to generate

  **Compiler output (when iterating)**   5--30 lines         arch check error messages from the previous iteration                        Replaces spec lookup for error correction
  ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------

> ◈ The full specification is a reference document for human designers learning the language. The AI Reference Card is what an AI assistant actually uses. It is structured differently --- optimised for construct lookup and schema recall, not for human reading.

**25.4 Effective Prompting Patterns**

Several prompting patterns consistently produce high-quality Arch output:

**Pattern 1 --- Construct-First**

+--------------------------------------------------------------------------+
| *construct_first_pattern*                                                |
|                                                                          |
| // Tell the AI which construct to use.                                   |
|                                                                          |
| // The schema fills itself in from the construct name.                   |
|                                                                          |
| // Instead of:                                                           |
|                                                                          |
| // \'Design a hardware component that stores data in a ring buffer\...\' |
|                                                                          |
| // Write:                                                                |
|                                                                          |
| // \'Generate an Arch fifo construct named InstrQueue with:              |
|                                                                          |
| // depth 64, element type struct InstrPacket, single clock SysDomain.    |
|                                                                          |
| // Expose push_valid/push_ready and pop_valid/pop_ready ports.           |
|                                                                          |
| // Add a cover property for push_when_full.\'                            |
|                                                                          |
| // The construct name resolves all structural ambiguity.                 |
|                                                                          |
| // The AI fills param / port / body / verification.                      |
+--------------------------------------------------------------------------+

**Pattern 2 --- Interface-First**

+--------------------------------------------------------------------------+
| *interface_first_pattern*                                                |
|                                                                          |
| // Describe the bus contract before the implementation.                  |
|                                                                          |
| // The AI generates the port bundle and TLM methods first,               |
|                                                                          |
| // then fills in the body to satisfy the contract.                       |
|                                                                          |
| // \'The AttentionUnit module has:                                       |
|                                                                          |
| // - an initiator bus port on MemBusTlm with blocking/OOO tlm_method reads |
|                                                                          |
| // - a target bus port on HostBus for register-mapped control            |
|                                                                          |
| // - ports in_valid/in_token (QKVToken)/out_valid/out_score (SInt\<16\>) |
|                                                                          |
| // - parameter D_K: const (key dimension)                                |
|                                                                          |
| // - parameter SEQ_LEN: const (max sequence length)\',                   |
|                                                                          |
| // The AI generates the full module skeleton with todo! bodies.          |
|                                                                          |
| // The designer fills in or iterates on the todo! blocks.                |
+--------------------------------------------------------------------------+

**Pattern 3 --- todo! Scaffolding**

+-------------------------------------------------------------------------+
| *todo_scaffold_pattern*                                                 |
|                                                                         |
| // Use todo! to get a compilable skeleton quickly.                      |
|                                                                         |
| // Ask the AI to generate the structure, not the full implementation.   |
|                                                                         |
| // \'Generate the Arch skeleton for a 5-stage RISC-V integer pipeline.  |
|                                                                         |
| // Use todo! for all stage bodies and hazard logic.                     |
|                                                                         |
| // I will fill in the stages myself.\'                                  |
|                                                                         |
| // The AI generates:                                                    |
|                                                                         |
| **pipeline** RiscVPipe                                                  |
|                                                                         |
| **param** XLEN: **const** = 32;                                         |
|                                                                         |
| **port** clk: **in** Clock\<SysDomain\>;                                |
|                                                                         |
| **port** rst: **in** Reset\<Sync\>;                                     |
|                                                                         |
| // \... ports \...                                                      |
|                                                                         |
| **stage** Fetch                                                         |
|                                                                         |
| **todo**!                                                               |
|                                                                         |
| **end** **stage** Fetch                                                 |
|                                                                         |
| **stage** Decode                                                        |
|                                                                         |
| **todo**!                                                               |
|                                                                         |
| **end** **stage** Decode                                                |
|                                                                         |
| // \... 3 more stages \...                                              |
|                                                                         |
| **stall** **when** **todo**!;                                           |
|                                                                         |
| **forward** **todo**! **from** **todo**! **when** **todo**!;            |
|                                                                         |
| **end** **pipeline** RiscVPipe                                          |
|                                                                         |
| // This compiles. The designer iterates on each todo! independently.    |
|                                                                         |
| // Each stage can be handed back to the AI with its own focused prompt. |
+-------------------------------------------------------------------------+

**Pattern 4 --- Compiler-Error-as-Prompt**

+------------------------------------------------------------------------------+
| *compiler_error_pattern*                                                     |
|                                                                              |
| // Paste the full compiler output as the next prompt.                        |
|                                                                              |
| // No spec lookup needed --- the error is self-contained.                    |
|                                                                              |
| // Designer prompt:                                                          |
|                                                                              |
| // \'Fix this Arch compiler error:                                           |
|                                                                              |
| //                                                                           |
|                                                                              |
| // ERROR AttentionUnit.arch:47                                               |
|                                                                              |
| // CDC violation: register score_raw is driven in domain                     |
|                                                                              |
| // ComputeDomain but read in domain OutputDomain (clock out_clk).            |
|                                                                              |
| // Use a synchronizer or async fifo to cross clock domains.\'                |
|                                                                              |
| // The AI reads the error, identifies the missing synchronizer,              |
|                                                                              |
| // and inserts it at the correct location.                                   |
|                                                                              |
| // It does not need to look up CDC rules --- the error contains them.        |
+------------------------------------------------------------------------------+

**25.5 The Self-Correction Loop**

When the AI generates Arch with errors, the compiler output is sufficient for self-correction in the majority of cases. Arch error messages are designed with AI consumers in mind --- they name the construct, the exact signal, the type mismatch, and suggest the fix.

+----------------------------------------------------------------------------------------------+
| *compiler_errors*                                                                            |
|                                                                                              |
| // Examples of Arch compiler errors that are self-sufficient for AI correction:              |
|                                                                                              |
| // Type width mismatch:                                                                      |
|                                                                                              |
| // ERROR SystolicPE.arch:23                                                                  |
|                                                                                              |
| // reg acc_reg: SInt\<32\> += SInt\<8\> \* SInt\<8\>                                         |
|                                                                                              |
| // Product SInt\<16\> cannot be assigned to SInt\<32\> without explicit extension.           |
|                                                                                              |
| // Use: (a.sext\<32\>() \* b.sext\<32\>()).trunc\<32\>() or sext both operands first.        |
|                                                                                              |
| // Missing port connection:                                                                  |
|                                                                                              |
| // ERROR SystolicArray.arch:41                                                               |
|                                                                                              |
| // inst pe\[3\]: SystolicPE --- port sum_in not connected.                                   |
|                                                                                              |
| // Expected: sum_in \<- pe\[2\].sum_out (or boundary value for i=0)                  |
|                                                                                              |
| // CDC violation:                                                                            |
|                                                                                              |
| // ERROR DmaEngine.arch:78                                                                   |
|                                                                                              |
| // Signal req_valid: domain WriteDomain drives register in ReadDomain.                       |
|                                                                                              |
| // Add a synchronizer or use a fifo with wr_clk / rd_clk ports.                              |
|                                                                                              |
| // Unreachable complete in rtl_accurate implement block:                                     |
|                                                                                              |
| // WARNING Axi4Transactor.arch:112                                                           |
|                                                                                              |
| // implement axi.read --- \'complete future\' not reachable when rvalid is never asserted.   |
|                                                                                              |
| // Ensure complete future with rdata appears on all non-reset paths.                         |
|                                                                                              |
| // Each error contains: location, construct, signal names, type information, fix suggestion. |
|                                                                                              |
| // The AI can apply the fix without accessing the specification.                             |
+----------------------------------------------------------------------------------------------+

**25.6 Scaling Complexity --- One Construct at a Time**

Large hardware systems in Arch are built by composing constructs. An AI assistant is most effective when each prompt targets one construct. This matches the language\'s structure and keeps each prompt focused and verifiable.

+----------------------------------------------------------------------------------+
| *incremental_prompts*                                                            |
|                                                                                  |
| // Building a full AI accelerator --- prompt sequence:                           |
|                                                                                  |
| // Prompt 1: \'Generate the QKVToken struct and ScoreResult struct\'             |
|                                                                                  |
| // Prompt 2: \'Generate the WeightCache ram construct, 256 entries, UInt\<8\>\'  |
|                                                                                  |
| // Prompt 3: \'Generate the SystolicPE module --- single MAC, SInt\<8\> inputs\' |
|                                                                                  |
| // Prompt 4: \'Generate the SystolicArray pipeline using SystolicPE with         |
|                                                                                  |
| // generate for SIZE PEs\'                                                       |
|                                                                                  |
| // Prompt 5: \'Generate the ScoreScaler pipeline --- dot product + RECIP_SQRT\'  |
|                                                                                  |
| // Prompt 6: \'Generate the AttentionUnit module connecting the above\'          |
|                                                                                  |
| // Prompt 7: \'Generate the testbench for AttentionUnit with 3 test sequences\'  |
|                                                                                  |
| // Each prompt generates one construct.                                          |
|                                                                                  |
| // Each construct is compiled independently before the next is started.          |
|                                                                                  |
| // Errors are caught and fixed at the smallest possible scope.                   |
|                                                                                  |
| // The AI reference card stays in context throughout.                            |
+----------------------------------------------------------------------------------+

> ◈ This one-construct-per-prompt discipline is not a limitation --- it is the correct way to design hardware. Each construct is a verified unit. Composing verified units produces a correct system faster than generating the entire system at once and debugging globally.

**25.7 Abstraction-Level Progression**

For complex blocks, the AI workflow proceeds through abstraction levels --- from TLM behavioral to cycle-accurate RTL --- using the same prompting discipline:

+-----------------------------------------------------------------------------------+
| *abstraction_progression*                                                         |
|                                                                                   |
| // Level 1 --- TLM skeleton (fastest to generate, fastest to simulate)            |
|                                                                                   |
| // Prompt: \'Generate the AttentionUnit module with bus TLM method ports.         |
|                                                                                   |
| // Use todo! for all internal logic.\'                                            |
|                                                                                   |
| // Purpose: verify the API contract and testbench before building internals.      |
|                                                                                   |
| // Level 2 --- Behavioral RTL (correct function, no timing)                       |
|                                                                                   |
| // Prompt: \'Replace the todo! in the Compute stage with a behavioral             |
|                                                                                   |
| // implementation of scaled dot-product. Timing does not matter yet.\'            |
|                                                                                   |
| // Purpose: verify functional correctness with fast simulation.                   |
|                                                                                   |
| // Level 3 --- Pipelined RTL (correct timing, pipeline structure)                 |
|                                                                                   |
| // Prompt: \'Rework the Compute stage as a 3-stage pipeline:                      |
|                                                                                   |
| // stage 1: dot product accumulate, stage 2: scale, stage 3: output.\'            |
|                                                                                   |
| // Purpose: verify cycle-level behaviour and latency.                             |
|                                                                                   |
| // Level 4 --- Resource-optimised (FPGA/ASIC target)                              |
|                                                                                   |
| // Prompt: \'Optimise the dot product stage for Xilinx UltraScale DSP48E2 blocks. |
|                                                                                   |
| // Map the SInt\<8\>\*SInt\<8\> multiplies to DSP cascade chains.\'               |
|                                                                                   |
| // Purpose: target-specific optimisation from verified baseline.                  |
|                                                                                   |
| // Each level uses arch sim to verify before proceeding.                          |
|                                                                                   |
| // The testbench is identical at all four levels.                                 |
+-----------------------------------------------------------------------------------+

**24. Bus --- Reusable Port Bundles**

A bus is a named, parameterized port bundle reusable across module, pipeline, fifo, and arbiter boundaries. Buses eliminate the repetitive port declarations that make large designs brittle. Signal directions are declared from the **initiator** perspective; the compiler automatically flips directions for the **target** side.

**24.1 Declaring and Using Buses**

+--------------------------------------------------------------------------------+
| *bus_axilite.arch*                                                             |
|                                                                                |
| /// AXI4-Lite bus bundle                                                       |
|                                                                                |
| **bus** AxiLite                                                                |
|   **param** ADDR_W: **const** = 32;                                            |
|   **param** DATA_W: **const** = 32;                                            |
|                                                                                |
|   aw_valid: **out** Bool;                                                      |
|   aw_ready: **in** Bool;                                                       |
|   aw_addr:  **out** UInt\<ADDR_W\>;                                            |
|   w_valid:  **out** Bool;                                                      |
|   w_ready:  **in** Bool;                                                       |
|   w_data:   **out** UInt\<DATA_W\>;                                            |
|   b_valid:  **in** Bool;                                                       |
|   b_ready:  **out** Bool;                                                      |
|   b_resp:   **in** UInt\<2\>;                                                  |
| **end** **bus** AxiLite                                                        |
+--------------------------------------------------------------------------------+

Bus signals are declared without the `port` keyword --- they are bundle members, not module ports.

**24.2 Using Buses in Modules**

+--------------------------------------------------------------------------------+
| *bus_usage.arch*                                                               |
|                                                                                |
| **module** Master                                                              |
|   **port** clk: **in** Clock\<SysDomain\>;                                     |
|   **port** rst: **in** Reset\<Sync\>;                                          |
|   **port** axi: **initiator** AxiLite\<ADDR_W=32, DATA_W=64\>;                |
|                                                                                |
|   **comb**                                                                     |
|     axi.aw_valid = 1;                                                          |
|     axi.aw_addr  = addr_r;                                                     |
|     axi.w_valid  = 1;                                                          |
|     axi.w_data   = data_r;                                                     |
|     axi.b_ready  = 1;                                                          |
|   **end** **comb**                                                             |
| **end** **module** Master                                                      |
|                                                                                |
| **module** Slave                                                               |
|   **port** clk: **in** Clock\<SysDomain\>;                                     |
|   **port** rst: **in** Reset\<Sync\>;                                          |
|   **port** axi: **target** AxiLite\<ADDR_W=32, DATA_W=64\>;                   |
|                                                                                |
|   **comb**                                                                     |
|     axi.aw_ready = 1;                                                          |
|     axi.w_ready  = 1;                                                          |
|     axi.b_valid  = 1;                                                          |
|     axi.b_resp   = 0;                                                          |
|   **end** **comb**                                                             |
| **end** **module** Slave                                                       |
+--------------------------------------------------------------------------------+

- **initiator** keeps signal directions as declared in the bus (out stays out, in stays in).
- **target** flips all directions (out becomes in, in becomes out).
- Bus signals are accessed with dot notation: `axi.aw_valid`, `axi.b_resp`.
- In SV codegen, bus ports are flattened to individual ports: `axi.aw_valid` → `axi_aw_valid`.
- Bus parameters are passed with angle-bracket syntax: `AxiLite<ADDR_W=32, DATA_W=64>`.

> *⚑ Declaring a port as **initiator** BusName keeps all bus outputs driving outward and all bus inputs expecting inward. Using **target** flips every direction automatically --- no manual rewiring needed for the subordinate side.*

**24A. Templates --- Interface Contracts**

A **template** is a compile-time-only construct that defines a contract: a set of required params, ports, and hooks that any implementing module must provide. Templates emit no SystemVerilog --- they exist purely to enforce structural conformance across modules.

**24A.1 Declaring a Template**

+--------------------------------------------------------------------------------+
| *arbiter_template.arch*                                                        |
|                                                                                |
| **template** Arbiter                                                           |
|   **param** NUM_REQ: **const**;                                                |
|   **port** clk:         **in** Clock\<SysDomain\>;                             |
|   **port** rst:         **in** Reset\<Sync\>;                                  |
|   **port** grant_valid: **out** Bool;                                          |
|   **hook** grant_select(req_mask: UInt\<4\>) -\> UInt\<4\>;                    |
| **end** **template** Arbiter                                                   |
+--------------------------------------------------------------------------------+

A template body contains only declarations --- params (without defaults), ports, and hook signatures. No logic, no registers, no `comb`/`seq` blocks.

**24A.2 Implementing a Template**

A module opts into a template contract with the **implements** keyword:

+--------------------------------------------------------------------------------+
| *my_arbiter.arch*                                                              |
|                                                                                |
| **function** FixedGrant(req_mask: UInt\<4\>) -\> UInt\<4\>                     |
|   **return** req_mask & (\~req_mask + 1).trunc\<4\>();                         |
| **end** **function** FixedGrant                                                |
|                                                                                |
| **module** MyArbiter **implements** Arbiter                                    |
|   **param** NUM_REQ: **const** = 4;                                            |
|   **port** clk:         **in** Clock\<SysDomain\>;                             |
|   **port** rst:         **in** Reset\<Sync\>;                                  |
|   **port** req_mask:    **in** UInt\<4\>;                                      |
|   **port** grant_valid: **out** Bool;                                          |
|   **port** grant_out:   **out** UInt\<4\>;                                     |
|                                                                                |
|   **hook** grant_select(req_mask: UInt\<4\>) -\> UInt\<4\>                     |
|     = FixedGrant(req_mask);                                                    |
|                                                                                |
|   **let** grant: UInt\<4\> = FixedGrant(req_mask);                             |
|                                                                                |
|   **comb**                                                                     |
|     grant_valid = grant != 0;                                                  |
|     grant_out = grant;                                                         |
|   **end** **comb**                                                             |
| **end** **module** MyArbiter                                                   |
+--------------------------------------------------------------------------------+

**24A.3 Compiler Checks**

The compiler validates that every implementing module satisfies the template contract:

  -------------------------------------------------------------------------------------------
  **Check**                         **Error if**
  --------------------------------- ---------------------------------------------------------
  **Param presence**                A template param is missing from the implementing module

  **Port presence and direction**   A template port is missing or has the wrong direction/type

  **Hook binding**                  A template hook is declared but no binding appears in the module
  -------------------------------------------------------------------------------------------

The implementing module may declare additional params, ports, and logic beyond what the template requires --- the template is a minimum contract, not an exhaustive specification.

> *⚑ Templates are the Arch equivalent of traits or interfaces in software languages. They let library authors define reusable contracts (e.g. "any arbiter must expose grant_valid and provide a grant_select hook") while leaving implementation freedom to the designer.*

**25. Lightweight Verification Built-ins**

Arch includes three verification constructs built directly into the language. They use the same types, signals, and naming as the design --- there is no separate verification sublanguage to learn.

**12.1 assert --- Invariant Checking**

+--------------------------------------------------------------------+
| *assert.arch*                                                      |
|                                                                    |
| **module** SafeAdder                                               |
|                                                                    |
| **port** a: **in** UInt\<8\>;                                      |
|                                                                    |
| **port** b: **in** UInt\<8\>;                                      |
|                                                                    |
| **port** sum: **out** UInt\<9\>;                                   |
|                                                                    |
| **comb**                                                           |
|                                                                    |
| sum = a.zext\<9\>() + b.zext\<9\>();                               |
|                                                                    |
| **end** **comb**                                                   |
|                                                                    |
| // Fires in simulation; formal tools prove it statically           |
|                                                                    |
| **assert** no_overflow: a.zext\<9\>() + b.zext\<9\>() \<= 9\'h0FF; |
|                                                                    |
| **end** **module** SafeAdder                                       |
+--------------------------------------------------------------------+

**12.2 cover --- Reachability**

+--------------------------------------------------------------------+
| *cover.arch*                                                       |
|                                                                    |
| **fifo** TxQueue                                                   |
|                                                                    |
| // \... ports as before \...                                       |
|                                                                    |
| **cover** full_seen: **full** == true;                             |
|                                                                    |
| **cover** empty_seen: **empty** == true;                           |
|                                                                    |
| **end** **fifo** TxQueue                                           |
+--------------------------------------------------------------------+

**12.3 assume --- Formal Constraints**

+--------------------------------------------------------------------+
| *assume.arch*                                                      |
|                                                                    |
| **module** FormalWrapper                                           |
|                                                                    |
| **port** req: **in** UInt\<4\>;                                    |
|                                                                    |
| // Constrain the formal tool: only consider one-hot inputs         |
|                                                                    |
| **assume** one_hot: req == 0 **or** (req & (req - 1)) == 0;        |
|                                                                    |
| **end** **module** FormalWrapper                                   |
+--------------------------------------------------------------------+

  -------------------------------------------------------------------------------------------------------------
  **Keyword**             **Simulation**   **Formal Tool**      **Meaning**
  ----------------------- ---------------- -------------------- -----------------------------------------------
  **assert name: expr**   Error if false   Property to prove    Invariant --- must always hold

  **cover name: expr**    Log when true    Reachability check   Confirms a scenario is reachable

  **assume name: expr**   Ignored          Input constraint     Restricts the input space for formal analysis
  -------------------------------------------------------------------------------------------------------------

**Modeling state for rules: `ghost`.** A rule sometimes needs history that the design does not keep, such as how many beats of a burst have passed. A `ghost Name ... end ghost Name` block inside a `module` holds modeling code for that. It may contain `reg`, `wire`, `let`, `comb` and `seq`, written as anywhere else in a module.

```
ghost Beats
  reg left: UInt<8> reset rst => 0;
  let final_beat: Bool = left == 0;
  seq on clk rising
    if ar_valid and (not active)
      left <= ar_len;
    elsif r_valid and (left != 0)
      left <= left -% 1;
    end if
  end seq
end ghost Beats

assert last_on_final_beat: (not (active and r_valid)) or (r_last == final_beat);
```

`arch build` emits ghost code inside `// synopsys translate_off` / `translate_on`, after the design's own logic and before the assertions that read it, so a synthesis tool reads exactly the design that has no ghost block. `arch sim` and `arch formal` compile it like any other module code, and `arch prove --power-up` keeps it so that an `assume` can read it. Four rules make skipping it sound, and each is a compile error:

1. **Only `assert`, `assume`, `cover` and ghost code may read or assign a ghost signal.** A design `let`, `comb`, `seq`, instance connection (input or output) or `guard` that names one is rejected.
2. **Ghost code may assign only ghost signals.** It reads design signals freely.
3. **Every ghost `reg` has a reset.** `reset none` is rejected, because a rule that reads the register would then depend on its power-up value.
4. **Ghost code stays in its region.** A ghost `reg` must be assigned in a ghost `seq` (a value that never changes is a `let`), ghost code may not hold a `log` statement, and a ghost signal may not have the name of a global declaration such as a function or a package constant.

Ghost signals share the module's namespace, so a ghost name may not repeat a design name. `ghost` is a contextual keyword: it opens a block only at the start of a module item and followed by a name, and stays a legal identifier everywhere else. A ghost block is accepted in a `module` and in a `bus`; `fsm` and the other constructs do not take one yet.

**Rules of a protocol: `assert`, `assume`, `cover` and `ghost` in a `bus`.** A bus may state the rules of its protocol once, next to its signals, with the state they need:

```
bus BurstRead
  param LEN_W: const = 4;
  ar_valid: out Bool;
  ar_ready: in Bool;
  ar_len: out UInt<LEN_W>;
  r_valid: in Bool;
  r_ready: out Bool;
  r_last: in Bool;

  ghost Beats
    reg open: Bool reset => false;
    reg left: UInt<LEN_W> reset => 0;
    seq
      if ar_valid and ar_ready
        open <= true;
        left <= ar_len;
      elsif r_valid and r_ready
        if left == 0
          open <= false;
        else
          left <= left -% 1;
        end if
      end if
    end seq
  end ghost Beats

  assert one_burst_at_a_time: (not ar_valid) or (not open);
  assume last_on_final_beat: (not r_valid) or (r_last == (left == 0));
end bus BurstRead
```

- **Role.** Rules are written from the initiator's side, like the signal directions: `assert` is a duty of the initiator, and `assume` is what the initiator may rely on, so a duty of the target. A module with an `initiator` port gets them as written; a module with a `target` port gets `assert` and `assume` swapped. `cover` is the same on both sides.
- **One copy per port.** Every module port of the bus gets its own copy of the rules and of the ghost code, as if the module had declared them. For `port rd: initiator BurstRead;` the rule is named `rd_last_on_final_beat`, the ghost register `rd_left`, a bus signal `x` stands for `rd.x`, and a bus `param` takes the port's value. Everything said above about module ghost blocks then applies: the ghost code is emitted inside `translate_off`, and the design may not read it.
- **Clock and reset.** A bus has neither, so ghost code in a bus names neither: write `seq ... end seq` with no `on` clause and `reset => VALUE` with no signal. The module that has the port supplies them and must have exactly one `Clock` port and exactly one `Reset` port; otherwise it is a compile error at the port.
- **What a rule may read.** Only the signals, params and ghost signals of its own bus. A name of the module that has the port is an error, so a rule means the same at every port. It may call a function declared at the top level or in a package, not one declared inside a module. A rule may also use the built-ins `past`, `rose` and `fell`, which read the port's own signals at earlier clock edges; ghost code in a bus may not, as in a module, and keeps an earlier value in a ghost register. The depth of `past` must be an integer literal at every port: a bus param works as the depth when its default and each port's override are literals. (`arch prove --power-up` takes same-cycle assumptions only, so it refuses a rule that uses them where the rule is an assumption.) Ghost code in a bus cannot use a type `param` of the bus yet, and a `match` in it takes literals and `Enum::Variant` patterns only. Every rule has a name.
- **Where the bus may come from.** The bus may be declared at the top level or in a `package`, and the port may name it through a `type` alias; the alias's params apply, and the port's own win.
- **Separate compilation.** The `.archi` file of a bus carries its rules and ghost blocks, so a module compiled against the stub owes the same rules.
- **Limits.** Only a `module` can have a port of a bus with rules; `fsm`, `pipeline` and the other constructs reject it. A `Vec` of bus ports (`initiator Vec<Bus, N>`) and a port declared inside `generate` reject it too. The protocol assertions that a `handshake_channel` adds automatically are separate and stay asserted on both sides.

**Vacuity guarding (soundness).** A "proof" that holds only because its premise is never exercised is a trap, not a pass, and `arch formal` detects both classes. (1) *Unsatisfiable assumptions*: if the `assume` clauses are jointly unsatisfiable the constrained state space is empty and every property would prove trivially — `arch formal` runs one satisfiability check on the constrained system and, if it is empty, reports every property as **VACUOUS** (a hard failure, exit 1) rather than PROVED. (2) *Unreachable antecedent*: an implication `a |-> b` / `a |=> b` proves vacuously whenever the antecedent `a` is unreachable (the consequent is never tested — even a false consequent "passes"). After such a property discharges, `arch formal` checks whether the antecedent is satisfiable at any cycle of the unroll; if it never fires, the result is **VACUOUS**, not PROVED. Both checks are conservative: an inconclusive (`unknown`/timeout) reachability result leaves the property PROVED rather than falsely flagging vacuity.

**Counterexample replay (soundness).** The refutation side carries the dual guard: whenever the solver claims a violation (REFUTED) or cover hit, `arch formal` independently re-evaluates the property on the solver's own model — concretely, width- and signedness-exact against the query's bit-vector semantics, with float operations interpreted over the *identical* proven operator definitions the query inlined. A confirmed violation is reported as usual (at the earliest independently-confirmed cycle); if replay cannot decide some cycle, the solver's verdict is retained with a note. Only a *confident contradiction* — every cycle decidable and none violating — escalates: the result is reported as **ENCODING UNSOUND** (exit 3, distinct from a design bug's exit 1), meaning the counterexample is an artifact of a compiler bug in the query generation, not a design error. The emergency kill-switch `ARCH_FORMAL_NO_REPLAY=1` disables the pass.

**12.4 Scope --- Same-Cycle Safety Today, Temporal Sugar on the Roadmap**

In the current compiler, `assert` and `cover` bodies are *combinational expressions* evaluated at every clock edge under the construct's `posedge clk` with `disable iff (rst)`. This covers all same-cycle safety properties, including implication via the symbolic `|->` operator (SVA overlap implication, emitted directly as SV `|->`). The legacy `implies` keyword is a deprecated alias for `|->` (v0.49.0+) — still accepted, but each use prints a stderr deprecation warning. Both forms are restricted to `assert`/`cover` bodies; for plain Boolean implication outside SVA contexts, use `(!a) || b`. For multi-cycle properties, users currently bind the temporal state into explicit shadow registers and assert on them:

+--------------------------------------------------------------------+
| *shadow_reg_idiom.arch*                                            |
|                                                                    |
| // SVA intent: req \|=\> ack (ack one cycle after req)             |
|                                                                    |
| **reg** req_d1: Bool **reset** rst =\> false;                      |
|                                                                    |
| **seq on** clk rising                                              |
|                                                                    |
| req_d1 \<= req;                                                    |
|                                                                    |
| **end seq**                                                        |
|                                                                    |
| **assert** next_cycle_ack: req_d1 \|-\> ack;                       |
+--------------------------------------------------------------------+

Planned (post-v0.41 roadmap) — lightweight temporal sugar that desugars to the same shadow-register idiom for `arch build` and to direct cycle-shifted term references for `arch formal`:

  -----------------------------------------------------------------------------------------------------------------
  **Sugar**                    **Desugar target**                                                  **Status**
  ---------------------------- ------------------------------------------------------------------- --------------------
  `a |=> b`                    SV `a |=> b` (Verilator + EBMC accept natively)                     Phase 1 — shipped

  `past(expr, N)`              SV `$past(expr, N)`                                                 Phase 1 — shipped

  `##N expr`                   SV `##N expr` — forward cycle-shift                                  Phase 2 — shipped

  `rose(a)` / `fell(a)`        SV `$rose(a)` / `$fell(a)`                                          Phase 2 — shipped
  -----------------------------------------------------------------------------------------------------------------

All forms (`past(expr, N)`, `a |=> b`, `rose(a)`, `fell(a)`, `##N expr`) are **only legal inside `assert` / `cover` bodies**. Use outside that scope is a compile error pointing back at the SVA-only restriction. `past`'s `N` must be a compile-time integer ≥ 1 (current cycle is just `expr`). `##N`'s `N` must be a positive integer literal (`##0` is just `expr`).

Backend behavior:

- **`arch build`** emits the SV equivalents directly (`$past`, `$rose`, `$fell`, `|=>`, `##N`). Verilator (`--assert`) accepts `$past`, `$rose`, `$fell`, and `|=>`; `##N` is full-SVA and goes to EBMC / commercial tools (Verilator 5.x rejects it as "unsupported sequence expression").
- **`arch formal`** BMC encoder supports all five via cycle-shifted term references: `past(expr, N)` at cycle `t` evaluates `expr` at `t - N`; `rose(a)` / `fell(a)` are depth-1 past edges; `##N expr` evaluates `expr` at `t + N`; top-level `a |=> b` checks `a@t → b@(t + 1 + future_depth(a))`. Cycles below `max_past_depth` and above `bound − max_future_depth − (1 if top-level |=> else 0)` are skipped under SVA's vacuous-true / vacuous-no-hit semantics.
- **`arch sim`** checks rules that use `past`, `rose`, `fell` and a top-level `a |=> b` (see *Rule checking in `arch sim`* in §Simulation). Histories start at zero and rules are checked from the first edge out of reset, where `arch formal` skips the cycles without history. A rule that uses `##N`, or `|=>` below the top of the rule, is not checked; `arch sim` prints a note naming each such rule when it builds the model.

Out of scope (intentionally): sequence composition (`##[a:b]`, `[*n]`, `throughout`, `within`, `first_match`) and unbounded-liveness (`s_eventually`, strong/weak property operators). Those are left to a dedicated SVA sidecar or model-checking tool — ARCH's philosophy keeps the verification surface small enough that an LLM can generate correct usage without prior training.

**26. AI-Generatability Design Rationale**

This section documents the explicit language decisions made so that any LLM --- without hardware-specific fine-tuning --- can produce correct Arch from a plain-English description.

**13.1 Uniform Declaration Schema**

Every first-class construct uses the same four-section layout. The AI applies one template universally:

+-----------------------------------------------------------------------------+
| *universal_template.arch*                                                   |
|                                                                             |
| // Valid for: module, pipeline, fsm, fifo, arbiter, regfile, bus            |
|                                                                             |
| keyword Name                                                                |
|                                                                             |
| **param** NAME: **const** = value; // section 1: compile-time parameters    |
|                                                                             |
| **param** NAME: **type** = SomeType;                                        |
|                                                                             |
| **port** name: **in** Type; // section 2: ports (direction always explicit) |
|                                                                             |
| **port** name: **out** Type;                                                |
|                                                                             |
| **port** name: **inout** Type;                                              |
|                                                                             |
| // section 3: construct-specific body                                       |
|                                                                             |
| **assert** name: expr; // section 4: verification (optional)                |
|                                                                             |
| **cover** name: expr;                                                       |
|                                                                             |
| **end** keyword Name                                                        |
+-----------------------------------------------------------------------------+

**13.2 Named Endings Prevent Structural Hallucination**

The most common failure mode in LLM-generated code is incorrect nesting --- closing the wrong block or leaving one open. Named endings make this a hard compiler error:

+------------------------------------------------------------------------+
| *named_endings.arch*                                                   |
|                                                                        |
| // The compiler matches each ending to its opener by keyword AND name. |
|                                                                        |
| // Mismatches are errors. The AI always knows exactly where it is.     |
|                                                                        |
| **end** **stage** Fetch                                                |
|                                                                        |
| **end** **pipeline** Decode                                            |
|                                                                        |
| **end** **module** Core                                                |
|                                                                        |
| // Compare with traditional HDLs where all closers look identical:     |
|                                                                        |
| // end end end endmodule ← which block does each close?                |
+------------------------------------------------------------------------+

**13.3 Directional Connect Arrows Encode Data Flow**

In Verilog, signal assignment direction is determined by context --- LLMs frequently confuse this. In Arch, every port connection encodes direction explicitly:

+-----------------------------------------------------------------------------------+
| *connect_arrows.arch*                                                             |
|                                                                                   |
| **data_in \<- local_signal; // \<- drives an input FROM a local signal  |
|                                                                                   |
| **data_out -\> local_signal; // -\> reads an output INTO a local signal |
|                                                                                   |
| // Direction is visible in the syntax itself.                                     |
|                                                                                   |
| // An AI cannot silently reverse data flow.                                       |
+-----------------------------------------------------------------------------------+

**13.4 todo! Enables Incremental AI-Assisted Design**

A practical AI workflow: generate a correct skeleton with todo! for all logic, then fill in logic section by section. Every intermediate state compiles and type-checks.

+--------------------------------------------------------------------+
| *todo_workflow.arch*                                               |
|                                                                    |
| // Step 1: AI generates skeleton --- compiles immediately          |
|                                                                    |
| **pipeline** RiscVCore                                             |
|                                                                    |
| **param** XLEN: **const** = 32;                                    |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| **port** imem_addr: **out** UInt\<XLEN\>;                          |
|                                                                    |
| **port** imem_data: **in** UInt\<32\>;                             |
|                                                                    |
| **stage** Fetch                                                    |
|                                                                    |
| **comb**                                                           |
|                                                                    |
| imem_addr = **todo**!;                                             |
|                                                                    |
| **end** **comb**                                                   |
|                                                                    |
| **end** **stage** Fetch                                            |
|                                                                    |
| **stage** Decode                                                   |
|                                                                    |
| **comb**                                                           |
|                                                                    |
| **todo**!;                                                         |
|                                                                    |
| **end** **comb**                                                   |
|                                                                    |
| **end** **stage** Decode                                           |
|                                                                    |
| **stage** Execute                                                  |
|                                                                    |
| **comb**                                                           |
|                                                                    |
| **todo**!;                                                         |
|                                                                    |
| **end** **comb**                                                   |
|                                                                    |
| **end** **stage** Execute                                          |
|                                                                    |
| **end** **pipeline** RiscVCore                                     |
|                                                                    |
| // Step 2: fill in Fetch --- recompile, types checked              |
|                                                                    |
| // Step 3: fill in Decode --- recompile, etc.                      |
+--------------------------------------------------------------------+

**13.5 No Implicit Behaviour --- Full Explicitness Table**

  --------------------------------------------------------------------------------------------------------------
  **Traditional HDL implicit**                     **Arch explicit equivalent**
  ------------------------------------------------ -------------------------------------------------------------
  **Undriven output defaults to high-Z**           Compile error --- every output must have exactly one driver

  **reg with no reset holds unknown state**        Reset value required: reg x: UInt\<8\> reset rst => 0;

  **Wire driven by last assignment wins**          Compile error --- single-driver rule enforced statically

  **Unsigned/signed determined by context**        Explicit: .zext\<N\>() .sext\<N\>() as SInt\<N\>

  **Clock inferred from sensitivity list**         Explicit: seq on clk rising; reset on reg decl: reset rst => 0 sync high

  **Module port width from implicit param math**   Explicit: port sum: out UInt\<T+1\>;

  **CDC implicitly allowed across assignments**    Compile error --- synchronizer or async fifo required
  --------------------------------------------------------------------------------------------------------------

**27. Compilation and Output**

**14.1 Compiler Pipeline**

  ---------------------------------------------------------------------------------------------------------
  **Phase**                 **Key Checks and Actions**
  ------------------------- -------------------------------------------------------------------------------
  **Parse**                 Syntax, named-block matching

  **Elaboration**           Parameter resolution, generic instantiation, type expansion

  **Type Check**            Bit-width safety, clock domain tracking, direction safety, single-driver rule

  **Micro-Arch Lowering**   Pipeline hazard generation, FIFO implementation, arbiter logic, FSM encoding

  **Verification Emit**     assert/cover/assume converted to SystemVerilog Assertions (SVA); optional thread-lowering certificates emitted as JSON/Lean replay files

  **SV Emit**               One deterministic, lint-clean SystemVerilog file per Arch top-level module
  ---------------------------------------------------------------------------------------------------------

**14.2 Output Guarantee**

The generated SystemVerilog is guaranteed to contain none of the following:

- Latches --- all state is explicit reg with reset value.

- Multiply-driven nets --- enforced by the single-driver rule.

- Unresolved high-Z outputs --- every output port has exactly one driver.

- X-propagation from uninitialised state --- all reg declarations require a reset value (via `reset SIGNAL=>VALUE`).

- Implicit clock-domain crossings --- all CDCs are declared and synchroniser-wrapped.

**14.2.1 Compiler Warnings**

The compiler emits warnings (non-fatal, printed before "OK: no errors") for the following:

- **`todo!` sites** --- every `todo!` expression or block body emits a warning. Simulation aborts if one is reached at runtime.

- **Redundant reset branch** --- a `seq` block whose top-level `if` tests a reset signal that also appears in a `reset signal=>value` declaration. The `if` branch is dead code because the declaration already generates an outer reset guard:

  ```
  reg q: UInt<8> reset rst => 0;
  seq on clk rising
    if rst          // WARNING: redundant — dead inside the outer reset guard
      q <= 0;
    else
      q <= d;
    end if
  end seq
  ```

  Correct form:

  ```
  seq on clk rising
    q <= d;         // reset guard is generated from the declaration
  end seq
  ```

> *⚑ The output guarantee means synthesis tools receive RTL that passes lint clean with no attributes, no translate_off pragmas, and no synthesis workarounds required.*

**14.3 Toolchain Targets**

  ------------------------------------------------------------------------------------------------------------------------------
  **Target**                        **Command**                                  **Notes**
  --------------------------------- -------------------------------------------- -----------------------------------------------
  **SystemVerilog (ASIC)**          arch build \--target asic                    IEEE 1800-2017 output, no vendor primitives

  **SystemVerilog (FPGA Xilinx)**   arch build \--target fpga \--vendor xilinx   Inserts BRAM/DSP primitives where appropriate

  **SystemVerilog (FPGA Intel)**    arch build \--target fpga \--vendor intel    Inserts Intel BRAM/DSP primitives

  **Formal verification**           arch formal \[\--bound N\] \[\--solver z3\|boolector\|bitwuzla\]   Direct SMT-LIB2 BMC; the SV-SVA path (arch build + EBMC/Verilator \--assert) still ships as an alternative

  **Thread-lowering proof**         arch build/formal \--emit-thread-proof-lean \[\--check-thread-proof-lean\]   Per-design Lean certificate replay for compiler thread-to-FSM lowering; use \--thread-proof-only on arch formal to skip SMT

  **Construct proof**               arch build \--emit-construct-proof-lean \[\--check-construct-proof-lean\]     Per-instance Lean certificate replay for supported FIFO/LIFO and priority/round-robin arbiter constructs

  **Simulation**                    arch sim \--tb MyTb                          Compiles with Verilator or ModelSim/Questa

  **Documentation**                 arch doc                                     HTML reference from /// doc comments

  **Code graph index**              arch graph index \<paths...\>                 Compiler-native JSONL graph for downstream tooling; query with arch graph query/callers/impact/context and render with arch graph html

  **Output naming**                 arch build \-o auto                          Derive each output .sv stem from its top-level construct's declared name (verbatim, no case conversion) instead of the source filename — one .sv per construct

  **Suppress generated SVA**        arch build \--no-auto-asserts                Omit compiler-generated assert/cover property (bounds, div-by-zero, FSM, FIFO, guard, handshake/credit\_channel/TLM, and \--auto-thread-asserts); user-written assert/cover is unaffected
  ------------------------------------------------------------------------------------------------------------------------------

**28. Complete Example: 3-Stage RISC-V Integer Pipeline**

The following example shows all major Arch constructs working together --- module, pipeline with stall and forward, ram with multi-variable mapping, fifo, arbiter, and verification. No braces appear anywhere. Every block is opened by its keyword and name, and closed by end keyword name.

Design: a 3-stage in-order RISC-V integer pipeline with a unified register + CSR RAM (multi-variable mapping), a shared memory bus arbitrated between instruction fetch and data memory, and a 4-entry instruction queue between fetch and decode.

**28.1 Shared Types and Domains**

+--------------------------------------------------------------------+
| *types.arch*                                                       |
|                                                                    |
| **domain** SysDomain                                               |
|                                                                    |
| freq_mhz: 100                                                     |
|                                                                    |
| **end** **domain** SysDomain                                       |
|                                                                    |
| **struct** DecodedInstr                                            |
|                                                                    |
| opcode: UInt\<7\>,                                                 |
|                                                                    |
| rd: UInt\<5\>,                                                     |
|                                                                    |
| rs1: UInt\<5\>,                                                    |
|                                                                    |
| rs2: UInt\<5\>,                                                    |
|                                                                    |
| funct3: UInt\<3\>,                                                 |
|                                                                    |
| imm: SInt\<32\>,                                                   |
|                                                                    |
| alu_op: AluOp,                                                     |
|                                                                    |
| **end** **struct** DecodedInstr                                    |
|                                                                    |
| **enum** AluOp                                                     |
|                                                                    |
| Add, Sub, And, Or, Xor, Sll, Srl, Sra, Slt, Sltu,                  |
|                                                                    |
| **end** **enum** AluOp                                             |
+--------------------------------------------------------------------+

**28.2 Unified Register and CSR RAM**

+-----------------------------------------------------------------------------+
| *unified_regs.arch*                                                         |
|                                                                             |
| // A single physical RAM holds integer registers and CSRs.                  |
|                                                                             |
| // The compiler assigns non-overlapping address ranges automatically:       |
|                                                                             |
| // int_regs → 0x000 .. 0x01F (32 entries × 32 bits)                         |
|                                                                             |
| // csr_regs → 0x020 .. 0x41F (1024 entries × 32 bits)                       |
|                                                                             |
| // Total: depth = 1056, word width = 32 bits                                |
|                                                                             |
| //                                                                          |
|                                                                             |
| // Designers access int_regs\[rs1\] and csr_regs\[addr\] by name.           |
|                                                                             |
| // The compiler emits physical_base + index in the generated SystemVerilog. |
|                                                                             |
| ram UnifiedRegs                                                             |
|                                                                             |
| **port** clk: **in** Clock\<SysDomain\>;                                    |
|                                                                             |
| **port** rst: **in** Reset\<Sync\>;                                         |
|                                                                             |
| kind simple_dual;                                                           |
|                                                                             |
| **read**: **async**; // combinational read --- register-file behaviour      |
|                                                                             |
| store                                                                       |
|                                                                             |
| int_regs: Vec\<UInt\<32\>, 32\>;                                            |
|                                                                             |
| csr_regs: Vec\<UInt\<32\>, 1024\>;                                          |
|                                                                             |
| **end** store                                                               |
|                                                                             |
| **port** read_port                                                          |
|                                                                             |
| en: **in** Bool;                                                            |
|                                                                             |
| addr: **in** UInt\<\$clog2(1056)\>;                                         |
|                                                                             |
| data: **out** UInt\<32\>;                                                   |
|                                                                             |
| **end** **port** read_port                                                  |
|                                                                             |
| **port** write_port                                                         |
|                                                                             |
| en: **in** Bool;                                                            |
|                                                                             |
| addr: **in** UInt\<\$clog2(1056)\>;                                         |
|                                                                             |
| data: **in** UInt\<32\>;                                                    |
|                                                                             |
| **end** **port** write_port                                                 |
|                                                                             |
| **init**: zero; // x0 and all CSRs initialise to zero on reset              |
|                                                                             |
| **end** ram UnifiedRegs                                                     |
+-----------------------------------------------------------------------------+

**28.3 Memory Bus and Supporting Constructs**

+--------------------------------------------------------------------+
| *support.arch*                                                     |
|                                                                    |
| **bus** MemBus                                                     |
|                                                                    |
| **valid**: **out** Bool;                                           |
|                                                                    |
| **ready**: **in** Bool;                                            |
|                                                                    |
| addr: **out** UInt\<32\>;                                          |
|                                                                    |
| rdata: **in** UInt\<32\>;                                          |
|                                                                    |
| wdata: **out** UInt\<32\>;                                         |
|                                                                    |
| wen: **out** Bool;                                                 |
|                                                                    |
| **end** **bus** MemBus                                             |
|                                                                    |
| // Priority arbiter --- Fetch (port 0) beats LSU (port 1)          |
|                                                                    |
| **arbiter** MemArbiter                                             |
|                                                                    |
| **param** NUM_REQ: **const** = 2;                                  |
|                                                                    |
| **param** NUM_RSRC: **const** = 1;                                 |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| ports\[NUM_REQ\] **request**                                       |
|                                                                    |
| **valid**: **in** Bool;                                            |
|                                                                    |
| **ready**: **out** Bool;                                           |
|                                                                    |
| **end** ports                                                      |
|                                                                    |
| ports\[NUM_RSRC\] **grant**                                        |
|                                                                    |
| **valid**: **out** Bool;                                           |
|                                                                    |
| requester: **out** UInt\<1\>;                                      |
|                                                                    |
| **end** ports                                                      |
|                                                                    |
| **policy** priority;                                               |
|                                                                    |
| **end** **arbiter** MemArbiter                                     |
|                                                                    |
| // 4-entry instruction queue between Fetch and Decode stages       |
|                                                                    |
| **fifo** InstrQueue                                                |
|                                                                    |
| **param** DEPTH: **const** = 4;                                    |
|                                                                    |
| **param** T: **type** = UInt\<32\>;                            |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| **port** push_valid: **in** Bool;                                  |
|                                                                    |
| **port** push_ready: **out** Bool;                                 |
|                                                                    |
| **port** push_data: **in** UInt\<32\>;                             |
|                                                                    |
| **port** pop_valid: **out** Bool;                                  |
|                                                                    |
| **port** pop_ready: **in** Bool;                                   |
|                                                                    |
| **port** pop_data: **out** UInt\<32\>;                             |
|                                                                    |
| **port** **full**: **out** Bool;                                   |
|                                                                    |
| **port** **empty**: **out** Bool;                                  |
|                                                                    |
| **end** **fifo** InstrQueue                                        |
+--------------------------------------------------------------------+

**28.4 The 3-Stage Pipeline**

+--------------------------------------------------------------------+
| *pipeline.arch*                                                    |
|                                                                    |
| **pipeline** RiscVPipe                                             |
|                                                                    |
| **param** XLEN: **const** = 32;                                    |
|                                                                    |
| **port** clk: **in** Clock\<SysDomain\>;                           |
|                                                                    |
| **port** rst: **in** Reset\<Sync\>;                                |
|                                                                    |
| **port** imem: **out** MemBus                                      |
|                                                                    |
| **end** **port** imem                                              |
|                                                                    |
| **port** dmem: **out** MemBus                                      |
|                                                                    |
| **end** **port** dmem                                              |
|                                                                    |
| // Register file read results arrive combinationally (async RAM)   |
|                                                                    |
| **port** rs1_val: **in** UInt\<XLEN\>;                             |
|                                                                    |
| **port** rs2_val: **in** UInt\<XLEN\>;                             |
|                                                                    |
| **port** rd_wen: **out** Bool;                                     |
|                                                                    |
| **port** rd_addr: **out** UInt\<5\>;                               |
|                                                                    |
| **port** rd_data: **out** UInt\<XLEN\>;                            |
|                                                                    |
| **stage** Fetch                                                    |
|                                                                    |
| **reg** pc: UInt\<32\> **init** 0;                                 |
|                                                                    |
| **reg** **on** clk rising, rst high                                |
|                                                                    |
| **if** rst                                                         |
|                                                                    |
| pc \<= 0;                                                          |
|                                                                    |
| **end** **if**                                                     |
|                                                                    |
| **else**                                                           |
|                                                                    |
| pc \<= pc + 4;                                                     |
|                                                                    |
| **end** **else**                                                   |
|                                                                    |
| **end** **reg**                                                    |
|                                                                    |
| **comb**                                                           |
|                                                                    |
| imem.addr = pc;                                                    |
|                                                                    |
| imem.**valid** = true;                                             |
|                                                                    |
| imem.wen = false;                                                  |
|                                                                    |
| imem.wdata = 0;                                                    |
|                                                                    |
| **end** **comb**                                                   |
|                                                                    |
| **end** **stage** Fetch                                            |
|                                                                    |
| **stage** Decode                                                   |
|                                                                    |
| **let** raw: UInt\<32\> = imem.rdata;                              |
|                                                                    |
| **comb**                                                           |
|                                                                    |
| **todo**!; // instruction decode --- fills DecodedInstr fields     |
|                                                                    |
| **end** **comb**                                                   |
|                                                                    |
| **end** **stage** Decode                                           |
|                                                                    |
| **stage** Execute                                                  |
|                                                                    |
| **comb**                                                           |
|                                                                    |
| **todo**!; // ALU, branch resolution, LSU address generation       |
|                                                                    |
| **end** **comb**                                                   |
|                                                                    |
| **end** **stage** Execute                                          |
|                                                                    |
| **stall** **when** iq_full == true;                                |
|                                                                    |
| **forward** Decode.rs1_val **from** Execute.rd_data                |
|                                                                    |
| **when** Execute.instr.rd == Decode.instr.rs1                      |
|                                                                    |
| **and** Execute.instr.rd != 0;                                     |
|                                                                    |
| **forward** Decode.rs2_val **from** Execute.rd_data                |
|                                                                    |
| **when** Execute.instr.rd == Decode.instr.rs2                      |
|                                                                    |
| **and** Execute.instr.rd != 0;                                     |
|                                                                    |
| **assert** pc_aligned: Fetch.pc\[1:0\] == 2\'b00;                  |
|                                                                    |
| **cover** fetch_stall: iq_full == true;                            |
|                                                                    |
| **end** **pipeline** RiscVPipe                                     |
+--------------------------------------------------------------------+

**28.5 Top-Level Module**

+------------------------------------------------------------------------+
| *top.arch*                                                             |
|                                                                        |
| **module** RiscVCore                                                   |
|                                                                        |
| **port** clk: **in** Clock\<SysDomain\>;                               |
|                                                                        |
| **port** rst: **in** Reset\<Sync\>;                                    |
|                                                                        |
| **port** imem: **out** MemBus                                          |
|                                                                        |
| **end** **port** imem                                                  |
|                                                                        |
| **port** dmem: **out** MemBus                                          |
|                                                                        |
| **end** **port** dmem                                                  |
|                                                                        |
| // ── Unified register + CSR RAM ───────────────────────────────       |
|                                                                        |
| **inst** regs: UnifiedRegs                                             |
|                                                                        |
| **clk \<- clk;                                               |
|                                                                        |
| **rst \<- rst;                                               |
|                                                                        |
| // Read port: address is either int_regs\[rs1\] or csr_regs\[csr_idx\] |
|                                                                        |
| // Compiler translates logical names to physical addresses             |
|                                                                        |
| **read_port.en \<- true;                                     |
|                                                                        |
| **read_port.addr \<- int_regs\[rs1_addr\];                   |
|                                                                        |
| **read_port.data -\> rs1_val;                                |
|                                                                        |
| // Write port: writeback from execute stage                            |
|                                                                        |
| **write_port.en \<- rd_wen;                                  |
|                                                                        |
| **write_port.addr \<- int_regs\[rd_addr\];                   |
|                                                                        |
| **write_port.data \<- rd_data;                               |
|                                                                        |
| **end** **inst** regs                                                  |
|                                                                        |
| // ── Instruction queue ────────────────────────────────────────       |
|                                                                        |
| **inst** iq: InstrQueue                                                |
|                                                                        |
| **param** DEPTH = 4;                                                   |
|                                                                        |
| **param** T = UInt\<32\>;                                          |
|                                                                        |
| **clk \<- clk;                                               |
|                                                                        |
| **rst \<- rst;                                               |
|                                                                        |
| **push_valid \<- imem.**valid**;                             |
|                                                                        |
| **push_data \<- imem.rdata;                                  |
|                                                                        |
| **push_ready -\> imem.**ready**;                             |
|                                                                        |
| **pop_ready \<- true;                                        |
|                                                                        |
| ****full** -\> iq_full;                                      |
|                                                                        |
| **end** **inst** iq                                                    |
|                                                                        |
| // ── Memory bus arbiter ───────────────────────────────────────       |
|                                                                        |
| **inst** arb: MemArbiter                                               |
|                                                                        |
| **param** NUM_REQ = 2;                                                 |
|                                                                        |
| **param** NUM_RSRC = 1;                                                |
|                                                                        |
| **clk \<- clk;                                               |
|                                                                        |
| **rst \<- rst;                                               |
|                                                                        |
| ****request**\[0\].**valid** \<- imem.**valid**;             |
|                                                                        |
| ****request**\[0\].**ready** -\> imem.**ready**;             |
|                                                                        |
| ****request**\[1\].**valid** \<- dmem.**valid**;             |
|                                                                        |
| ****request**\[1\].**ready** -\> dmem.**ready**;             |
|                                                                        |
| ****grant**\[0\].**valid** -\> bus_grant;                    |
|                                                                        |
| ****grant**\[0\].requester -\> bus_winner;                   |
|                                                                        |
| **end** **inst** arb                                                   |
|                                                                        |
| // ── Pipeline ─────────────────────────────────────────────────       |
|                                                                        |
| **inst** pipe: RiscVPipe                                               |
|                                                                        |
| **param** XLEN = 32;                                                   |
|                                                                        |
| **clk \<- clk;                                               |
|                                                                        |
| **rst \<- rst;                                               |
|                                                                        |
| **imem -\> imem;                                             |
|                                                                        |
| **dmem -\> dmem;                                             |
|                                                                        |
| **rs1_val \<- rs1_val;                                       |
|                                                                        |
| **rs2_val \<- rs2_val;                                       |
|                                                                        |
| **rd_wen -\> rd_wen;                                         |
|                                                                        |
| **rd_addr -\> rd_addr;                                       |
|                                                                        |
| **rd_data -\> rd_data;                                       |
|                                                                        |
| **end** **inst** pipe                                                  |
|                                                                        |
| **end** **module** RiscVCore                                           |
+------------------------------------------------------------------------+

> ◈ The entire design compiles with two todo! sites as the only incomplete logic. All types are checked, clock domains verified, all ports driven, pipeline hazard annotations structurally correct, and the RAM\'s logical variable mapping fully resolved. An AI fills in the two todo! sites independently without touching anything else.

---

**29. Packages and Imports**

**29.1 The package Construct**

A **package** groups related type definitions, constants, and functions into a reusable unit. Its names are published unqualified, so it is a grouping rather than a qualified namespace (§3.12). Visibility is still scoped to the declaring file and to files that `use` it (§29.2). Packages follow the universal block grammar:

> **package** PkgName
>
> // enum, struct, function, and param declarations
>
> **end** **package** PkgName

**What can go inside a package:**

| Item | Example |
|------|---------|
| `enum` | `enum BusOp Read, Write, Idle end enum BusOp` |
| `struct` | `struct BusReq op: BusOp; addr: UInt<32>; end struct BusReq` |
| `function` | `function max(a: UInt<32>, b: UInt<32>) -> UInt<32> ... end function max` |
| `param` | `param BUS_WIDTH: const = 64;` |
| `domain` | `domain FastClk freq_mhz: 500 end domain FastClk` |

Packages currently contain only compile-time definitions (types, functions, constants, domains). A planned extension will allow **package-scoped hardware constructs** (modules, FSMs, pipelines, etc.), enabling namespace-qualified instantiation:

```
package FloatLib
  module Adder
    ...
  end module Adder
end package FloatLib

package FixedLib
  module Adder
    ...
  end module Adder
end package FixedLib

module Top
  inst a: FloatLib::Adder
    ...
  end inst a
  inst b: FixedLib::Adder
    ...
  end inst b
end module Top
```

SV codegen flattens to unique names: `FloatLib_Adder`, `FixedLib_Adder`.

> *⚑ SystemVerilog does not allow modules inside packages --- modules are always in the global namespace, disambiguated only through tool-specific library mapping. ARCH's package-scoped modules provide compile-time namespace resolution without external tool configuration. This is a planned feature; currently all constructs share a flat global namespace.*

**29.2 The use Import**

A consumer file imports a package with the **use** statement at file scope (before any construct declaration):

> **use** PkgName;

This makes all names defined inside the package available unqualified in the importing file. Multiple `use` statements are allowed.

**Visibility rule.** A package's names are visible in exactly two places: the source file that declares the package, which needs no `use` (§3.12), and every file that has `use PkgName;`. In any other file they are undefined, even when the package's file is on the same command line. The only exception is the built-in domain `SysDomain`, which is visible everywhere even when a package declares it (§5.1).

**29.3 File Resolution**

The compiler resolves `use PkgName;` by searching for `PkgName.arch` in the same directory as the importing file. The package file must contain exactly one `package PkgName ... end package PkgName` construct whose name matches the file name.

When using multi-file compilation (`arch build a.arch b.arch`), packages included on the command line are also resolved.

**29.4 Complete Example**

Source file `BusPkg.arch`:

```
package BusPkg
  enum BusOp
    Read, Write, Idle
  end enum BusOp

  struct BusReq
    op: BusOp;
    addr: UInt<32>;
    data: UInt<32>;
  end struct BusReq

  function max(a: UInt<32>, b: UInt<32>) -> UInt<32>
    return a > b ? a : b;
  end function max
end package BusPkg
```

Consumer file `Consumer.arch`:

```
use BusPkg;

module Consumer
  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;
  port req: in BusReq;
  port addr_out: out UInt<32>;

  comb
    addr_out = req.addr;
  end comb
end module Consumer
```

**29.5 Generated SystemVerilog**

The compiler emits a standard SV `package` / `import` pair:

```sv
package BusPkg;
  typedef enum logic [1:0] { READ, WRITE, IDLE } BusOp;
  typedef struct packed {
    BusOp op;
    logic [31:0] addr;
    logic [31:0] data;
  } BusReq;
  function automatic logic [31:0] max(input logic [31:0] a, input logic [31:0] b);
    return (a > b) ? a : b;
  endfunction
endpackage

import BusPkg::*;
module Consumer (
  input  wire        clk,
  input  wire        rst,
  input  BusReq      req,
  output logic [31:0] addr_out
);
  assign addr_out = req.addr;
endmodule
```

Each `use PkgName;` in Arch emits one `import PkgName::*;` in SV, placed immediately before the consuming module.

**29.6 Module-Local Functions**

Functions can also be declared inside a module body for one-off helpers that don't warrant a full package:

```
module MyModule
  param T: const = 8;
  port a: in UInt<T>;
  port b: in UInt<T>;
  port sum: out UInt<T>;

  function add_wrap(x: UInt<T>, y: UInt<T>) -> UInt<T>
    return (x + y).trunc<T>();
  end function add_wrap

  let sum = add_wrap(a, b);
end module MyModule
```

The compiler emits module-local functions as SV `function automatic` inside the module block:

```sv
module MyModule #(parameter int T = 8) (input logic [T-1:0] a, ...);
  function automatic logic [T-1:0] add_wrap(input logic [T-1:0] x, input logic [T-1:0] y);
    return T'(x + y);
  endfunction
  assign sum = add_wrap(a, b);
endmodule
```

Module-local functions have access to the module's parameters. They are pure combinational (no state, no side effects).

### Shared functions

`shared function NAME(args) -> Ty ... end function NAME` declares a
function that is emitted **once** per module, at module scope, with its
operands selected by a mux over the thread states that call it. A plain
`function` is inlined at every call site.

Semantics are identical. Both forms compute the same value at every call
site in every cycle, and `arch check` accepts the same programs with or
without the keyword — only the emitted structure differs. Because the
two forms are behaviourally identical, changing the keyword and
re-synthesising is a complete evaluation of the trade-off, with no
re-verification needed.

**Binding rules (v0.72.4).** A call site is bound to the shared instance
only when both hold:

- the call sits inside a `thread` body, under a state comparison the
  emitter can read — after thread lowering each state body is guarded by
  `_tN_state == <state>`, and the emitter keys the call on that state;
- the function declaration is visible to the module being emitted:
  either declared in that module's body, or a top-level / `package`
  function.

One shared instance is created per (function, thread-state register)
pair, so two threads calling the same `shared function` get one instance
each, not one between them.

If several call sites **in the same state** pass different arguments,
only the first binds; the rest fall back to inlining, because one
instance cannot serve two different operand sets in one cycle. Call
sites in different states, or in the same state with identical
arguments, share the one instance.

**Any call site that does not bind is silently inlined.** There is no
diagnostic — see the warning below.

**Emitted SV.** One `function automatic` body, `__shared_<SVNAME>_in_<arg>`
and `__shared_<SVNAME>_out` wires, and an `always_comb` that decodes the
thread state onto the operand wires. `<SVNAME>` is the emitted (type-mangled)
function name, not the source name: `MacRes` with arguments
`Bool, UInt<16>, Bool, UInt<16>, UInt<34>` emits as `MacRes_b_16_b_16_34`, so
its output wire is `__shared_MacRes_b_16_b_16_34_out`. The function body itself is still
emitted (unused function definitions synthesise to nothing); what
changes is that call sites read `__shared_<NAME>_out` instead of calling
it.

> **Warning — no diagnostic exists.** `arch check` and `arch build` are
> both silent when `shared` has no effect. Three paths fall back to
> inlining without a word: a call outside a thread-state context, a
> declaration the emitter cannot see, and the same-state/different-args
> case. The one `CompileWarning` in the implementation (same state,
> different args) is pushed to `SvCodegen::warnings`, which **no caller
> reads**, so it never reaches the user either. The only way to confirm
> sharing is to inspect the emitted SV for wires starting `__shared_<NAME>_`
> (the full name carries the argument types, see above), or to
> count operator instances after synthesis. This is how a 2026-05-11
> change (per-thread state-name localparams) silently disabled sharing
> on arch-ibex's multiplier for four months — four multipliers where one
> was intended, +28,491 µm² on sky130 — until a per-module area audit
> found it. Tracked as arch#1032.

**When to use it.** For an operator that is expensive and called from
several states of one thread — a wide multiply, a divider step — where
one instance plus operand muxes is smaller than N copies. Whether it is
smaller **depends on the target**: on standard cells the copies are real
area, and on arch-ibex's `ibex_multdiv_fast` sharing a 17×17 MAC across
nine call sites took sky130 area from 50,595 µm² to 22,104 µm² (−56 %).
On an FPGA with hard multiplier blocks the copies may fold into one
block and the muxes then cost more than they save: the same change on
ECP5 *added* 232 LUT4, because both builds used exactly one
`MULT18X18D`. Measure on the target you care about.

```
shared function MacRes(sign_a: Bool, op_a16: UInt<16>,
                       sign_b: Bool, op_b16: UInt<16>,
                       accum: UInt<34>) -> UInt<34>
  ...
end function MacRes
```

**Choosing per parameter: `shared(when EXPR)`.** Because the better choice
depends on the target, sharing can be made conditional on a module parameter:

```
module ibex_multdiv_fast
  param ShareMac[0:0]: const = 1'b1;
  ...
  shared(when ShareMac) function MacRes(...) -> UInt<34>
    ...
  end function MacRes
```

The function is shared when `EXPR` is true and inlined when it is false, with
the same binding rules as `shared`. `EXPR` must be a 1-bit constant over the
enclosing module's params: a comparison or logical expression
(`shared(when SHARE == 1)`), a Bool or 1-bit literal, or a bare param declared
1 bit wide (`param X[0:0]`, `Bool`, `UInt<1>`). It may not reference ports,
signals or anything other than that module's params, and the form is only
allowed on a function declared inside a module (a top-level or package
function has no module params to test). Violations are compile errors.

Because the module's SV keeps its params symbolic (one SV module for every
param value, overridable with `#(...)` or a synthesis tool's `chparam`), the
emitter writes **both** structures: the shared harness as above, and every
bound call site as `((EXPR) ? __shared_<SVNAME>_out : <SVNAME>(args))`. Once
the param is known, synthesis folds the select and removes whichever form has
no readers. The result equals plain `shared` when `EXPR` is true and plain
`function` when it is false. Semantics are identical either way, as for
`shared`.

Measured on arch-ibex `ibex_multdiv_fast` (17×17 MAC, nine call sites), the
whole design: inlined instead of shared is **−489 LUT4 on ECP5** (16,608 →
16,119; one hard `MULT18X18D` in both, fmax unchanged within seed noise) but
**+28,877 µm² on sky130** (1,819,558 → 1,848,435 µm² at synthesis). So the
two targets want opposite settings, which is what `shared(when ...)` lets one
source express.

See also `shared(or)` / `shared(and)` in the thread chapter — a
different feature that happens to use the same word: those resolve
multiple thread drivers onto one port, whereas `shared function` shares
one combinational instance across call sites.

Function bodies support `let`, `return`, `if/elsif/else`, `for` loops, and local variable assignment (`=`):

```
function popcount(x: UInt<8>) -> UInt<4>
  let result: UInt<4> = 0;
  for i in 0..7
    if x[i]
      result = result + 1;
    end if
  end for
  return result;
end function popcount
```

> *⚑ **No-latch rule:** every code path in a function must reach a `return` statement. An `if` without an `else` that contains a `return` is a compile error — the missing branch would infer a latch on the return value. Fix by adding an `else` branch or a final `return` after the `if`:*
>
> ```
> // ✗ ERROR: not all code paths return a value
> function bad(x: UInt<8>) -> UInt<8>
>   if x[0]
>     return 42;
>   end if                     // ← missing else
> end function bad
>
> // ✓ OK: all paths return
> function good(x: UInt<8>) -> UInt<8>
>   if x[0]
>     return 42;
>   else
>     return 0;
>   end if
> end function good
>
> // ✓ OK: return after if (fallthrough)
> function also_good(x: UInt<8>) -> UInt<8>
>   let r: UInt<8> = 0;
>   if x[0]
>     r = 42;
>   end if
>   return r;
> end function also_good
> ```

---

## 30. Separate Compilation

**30.1 Interface Files (`.archi`)**

`arch build` automatically emits a `.archi` interface file alongside each `.sv` file. The `.archi` contains only the module signature — params and ports, no body:

```
// SubModule.archi (auto-generated)
module SubModule
  param T: const = 32;
  port clk: in Clock<SysDomain>;
  port data_in: in UInt<T>;
  port data_out: out UInt<T>;
end module SubModule
```

The `.archi` file is valid ARCH syntax and can be parsed by the compiler directly. It is named by **module name** (not source filename), so `fifo_async_r2w_sync.arch` (which defines `synchronizer r2w_sync`) generates `r2w_sync.archi`.

**Packages emit no `.archi`.** A `package` declares types, buses and functions — never an instantiable construct — so it never takes part in the construct-name resolution `.archi` exists for, and nothing would read one: `use` resolves only `<name>.arch`, and the `.archi` lookups in §30.2 are keyed on the *construct* name rather than the enclosing package's. A consumer of a package therefore needs its `.arch`, reached with `use <Package>;`. (A bus declared inside a package is still discoverable by its own name per §30.2, since that search keys on the bus.)

**30.2 Dependency Discovery**

When the compiler encounters `inst sub: SubModule` and `SubModule` is not defined in the input files, it automatically searches for:

1. `SubModule.arch` in the input file's directory
2. `SubModule.archi` in the input file's directory
3. `SubModule.arch` or `SubModule.archi` in directories listed in `ARCH_LIB_PATH` (colon-separated)

The same discovery applies to **bus port types**. A port declaration `port m: initiator BusName` or `port m: target BusName` whose `BusName` is not defined in the input files triggers the identical search for `BusName.arch` / `BusName.archi` (input directory, then `ARCH_LIB_PATH`, then the stdlib). This means `arch check ModuleWithBusPort.arch` resolves the bus on its own — there is no need to also pass the bus source. An explicit `use BusName;` takes precedence: when the bus is named in a `use`, that declaration drives resolution and the fallback bus scan is skipped, so a stale build-emitted `BusName.archi` in the source directory cannot shadow it. Emitted bus `.archi` files are round-trippable — bus members are written as bare `name: dir Type;`, matching the `bus` body grammar.

**`use` takes precedence for `inst` targets too.** Discovery above is keyed on the filename, so when two files in a directory define the same construct it would otherwise resolve to whichever one is named after it — silently, and possibly not the intended one. Naming the provider with `use <file>;` suppresses the filename lookup for the constructs that file supplies, which is the way to disambiguate when a name is defined more than once.

This enables separate compilation workflows:

```bash
# Step 1: build sub-module (generates .sv + .archi)
arch build SubModule.arch

# Step 2: build top module (auto-discovers SubModule.archi for type-checking)
arch build TopModule.arch

# Or build everything at once
arch build *.arch
```

**30.3 Error Diagnostics**

When a module reference cannot be resolved, the compiler provides an actionable hint:

```
× undefined module: `SubModule`
  help: build the sub-module first: `arch build SubModule.arch`
        (generates SubModule.archi), then re-compile this module
```

---

*ARCH Language Specification v0.1 · March 2026 · Draft for Review*
