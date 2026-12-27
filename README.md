# arch-com

A compiler for the **ARCH** hardware description language — ingests `.arch` source files and emits deterministic, readable SystemVerilog.

**Paper**: [arXiv:2604.05983](https://arxiv.org/abs/2604.05983)

## Why a new HDL?

SystemVerilog is the industry standard, but it was designed for human experts writing RTL by hand — not for AI agents generating hardware from natural-language specs. The result is a language where silent bugs are easy to write and hard to catch:

- **Implicit width conversions**: `assign out = a + b;` silently truncates or zero-extends depending on context. Width mismatches are the #1 source of hardware bugs, and SV makes them invisible. ARCH requires every width cast to be explicit (`.trunc<N>()`, `.zext<N>()`, `.sext<N>()`), or use wrapping operators (`+%`, `-%`, `*%`) when you genuinely want modular arithmetic.

- **No clock domain safety**: crossing clock domains in SV is a convention (use a synchronizer module, hope you picked the right one). ARCH tracks `Clock<Domain>` in the type system — a signal in `Clock<SysDomain>` cannot be assigned to a `Clock<MemDomain>` register without an explicit `synchronizer` construct. The compiler auto-inserts gray-code CDC for async FIFOs and rejects unsafe crossings at compile time.

- **Boilerplate-heavy patterns**: an FSM in SV requires a typedef enum, an always_ff for state_r, an always_comb for state_next, and a separate output block — ~60 lines of mechanical code that every engineer writes slightly differently. ARCH's `fsm` keyword is 15 lines with compiler-verified exhaustive transitions and auto-generated SVA assertions.

- **AI agents produce structurally broken SV**: LLMs frequently generate unbalanced `begin/end`, drive the same signal from multiple `always` blocks, or forget sensitivity lists. ARCH's brace-free `keyword Name ... end keyword Name` grammar, mandatory named block endings, single-driver rule, and all-ports-connected check make it structurally impossible for an AI to produce invalid RTL. The `todo!` escape hatch lets an LLM emit a compilable skeleton for parts it's unsure about.

- **No built-in verification**: SV requires users to manually add assertions, coverage, and simulation infrastructure. ARCH auto-generates overflow/underflow assertions for FIFOs, legal-state + state-reachability + transition coverage for FSMs, counter-range bounds, and `guard` contract assertions — all provable with EBMC formal and checkable with Verilator simulation, with zero user effort.

ARCH compiles to clean, readable SystemVerilog that works with any existing EDA tool (Verilator, VCS, QuestaSim, Vivado, Yosys). It's not a replacement for SV — it's a safer, AI-friendly front-end that generates the SV you'd write by hand, but with compile-time guarantees that the SV spec doesn't provide.

## Quick start

```sh
cargo build

# Type-check only
cargo run -- check mymodule.arch

# Emit SystemVerilog
cargo run -- build mymodule.arch [-o mymodule.sv]

# -o auto: name the .sv after each top-level construct's declared name
# instead of the source filename (one .sv per construct if the file
# declares more than one) — e.g. IbexAlu.arch's `module ibex_alu` writes
# ibex_alu.sv
cargo run -- build mymodule.arch -o auto

# Simulate with C++ testbench
cargo run -- sim mymodule.arch --tb mymodule_tb.cpp

# Simulate with Python testbench (cocotb-style)
cargo run -- sim mymodule.arch --pybind --test test_mymodule.py
```

## Simulation

ARCH is a **pure synthesizable design language** — it has no built-in testbench constructs, stimulus generators, or assertion libraries. Instead, it is designed to be compatible with existing open-source verification platforms: C++ testbenches (Verilator-style), Python testbenches (cocotb-style via pybind11), and formal tools (EBMC, SymbiYosys). This lets teams keep their verification methodology while adopting ARCH for design entry.

`arch sim` generates Verilator-compatible C++20 models from `.arch` sources, compiles them with `g++`, and runs the simulation binary — all in one command. Override the C++ standard with `ARCH_CXX_STD` only when needed, for example `ARCH_CXX_STD=-std=c++23`; optimization flags remain controlled by `ARCH_OPT`.

**C++ testbenches** use the same API as Verilator's generated models (`VModuleName` class with public port fields, `eval()`, `final()`). Existing Verilator C++ testbenches work with minimal changes — just replace the `#include "VModuleName.h"` header:

```cpp
#include "VMyModule.h"
#include "verilated.h"

int main(int argc, char** argv) {
    Verilated::commandArgs(argc, argv);
    VMyModule dut;
    dut.clk = 0; dut.rst = 1;
    for (int i = 0; i < 5; i++) { dut.clk = 0; dut.eval(); dut.clk = 1; dut.eval(); }
    dut.rst = 0;
    // ... drive inputs, check outputs ...
    dut.final();
    return 0;
}
```

**Python testbenches** use `--pybind` to generate a pybind11 wrapper, enabling cocotb-style testing without Verilator or a VPI shim:

```sh
arch sim --pybind --test test_mymodule.py MyModule.arch
```

The compiler binary embeds `arch_cocotb` and a drop-in `cocotb_shim/cocotb/`
package. It materializes its version-matched copy in the simulation build
directory and places it on `PYTHONPATH`, so installed binaries support plain
`import cocotb` without `ARCH_PYTHON_DIR`. The native scheduler is event-driven
at exact picosecond precision and supports tasks, phase/edge/timer/event
triggers, queues, timeouts, signal handles, and the installed `cocotbext-axi`
AXI4/AXI4-Lite masters. The complete surface and the remaining differences from
four-state GPI simulation are documented in
**[`doc/arch_sim_cocotb.md`](doc/arch_sim_cocotb.md)**.

**Built-in debug instrumentation** replaces manual `printf`/`$display` for diagnosing simulation failures:

```sh
arch sim --debug MyModule.arch --tb tb.cpp              # print I/O port changes
arch sim --debug+fsm --depth 2 MyModule.arch --tb tb.cpp # + FSM transitions, 2 levels deep
```

Additional flags: `--wave out.vcd` (VCD waveform), `--check-uninit` (uninitialized `reset none` reg / `pipe_reg` reads), `--inputs-start-uninit` (warn when the TB forgets to drive an input), `--check-uninit-ram` (warn on reads of RAM cells never written), `--cdc-random` (CDC metastability modeling).

Always-on runtime checks: out-of-range `Vec<T,N>` indexing, bit-selects `val[i]` on `UInt<W>`/`SInt<W>`, variable part-selects `val[start +: W]` / `val[start -: W]`, and divide-by-zero on `/` / `%` are a hard abort (`ARCH-ERROR: ...`). Compile-time constant indices/divisors are verified by the type checker; only runtime values carry the check. `arch build` also auto-emits matching SVA (concurrent `assert property`, wrapped in `translate_off/on`) so Verilator, iverilog, and formal tools (EBMC, SymbiYosys) see the same invariants. Pass `arch build --no-auto-asserts` to drop every compiler-generated SVA (bounds, divide-by-zero, FSM legal-state/reachability/transition, FIFO overflow/underflow, guard contracts, handshake/credit_channel/TLM protocol, and `--auto-thread-asserts` output) from the emitted SV — useful for Icarus-targeted flows that reject SVA syntax even under `-gno-assertions`. User-written `assert`/`cover` items are never affected by this flag; synthesizable RTL is identical either way.

## Formal verification

Five paths:

1. **SV-SVA path** — `arch build` emits SystemVerilog with concurrent assertions consumable by EBMC, Verilator `--assert`, and SymbiYosys. Nothing extra to configure.
2. **Direct SMT-LIB2 path** — `arch formal` lowers a module straight to SMT-LIB2 and shells out to a bit-vector solver. No Yosys in the loop; ARCH semantics (wrapping arithmetic, width casts) are encoded precisely.
3. **Lean thread-lowering proof path** — `arch formal --emit-thread-proof-lean` emits a Lean replay file proving the compiler-recorded thread-to-FSM lowering certificate. `--check-thread-proof-lean` immediately replays it with `lake env lean`; the compiler resolves `lake` from `PATH`, `ELAN_HOME/bin/lake`, or `~/.elan/bin/lake`. This is a compiler-lowering proof artifact, not a bounded design-property proof.
4. **Construct proof path** — `arch build --emit-construct-proof-lean` emits a Lean replay file for supported first-class FIFO/LIFO, built-in priority/round-robin arbiter, and bus `credit_channel` instances; `--emit-construct-proof-smt` emits SMT-LIB2 sanity queries for the same construct models. FIFO Lean certificates instantiate a parametric proof over arbitrary `DEPTH` and data width, including pointer/index range safety, next-pointer boundedness, generated equation replay, and refinement to an abstract queue step. FIFO SMT queries exercise the same IR-level full/empty, ready/valid, pointer-index, and next-pointer equations rather than a separate abstract counter model. Credit-channel certificates replay the sender-credit/receiver-occupancy accounting equations and prove legal send/credit-return steps preserve `credit + occupancy = DEPTH`. Those equations come from the shared construct formal IR, which also feeds the `credit_channel` BMC equations. `--check-construct-proof-lean` replays Lean with the same `lake` resolver; `--check-construct-proof-smt` checks every SMT query returns `unsat`.
5. **Lean RTL proofs** — [`arch prove`](doc/arch_prove.md) checks generated FIFO, shared queue, pipeline and arbiter RTL with Yosys and Lean. Pipeline proofs track conservation, ordering and payload integrity across stalls and flushes. [Ghost transaction IDs](doc/arch_prove.md#exactly-once-with-ghost-transaction-ids) distinguish equal payloads and prove exactly one retirement or cancellation per accepted transaction under fairness. They also prove eventual delivery under explicit fairness assumptions, including pipelines with independently waiting stages and multiple `wait until` and `do ... until` phases. FIFO proofs cover conservation, ordering and delivery under fairness assumptions. Arbiter proofs cover grant exclusivity, priority, lock ownership and bounded round-robin fairness for continuously eligible requesters.

```sh
arch prove tests/pipeline_wait_control.arch        # waits, stalls and flushes
arch prove-equiv --transactions --gold tests/pipeline_stalled.arch --gate tests/pipeline_wait_control.arch
arch prove-equiv --gold tests/fp_v1/FpPipe.arch --gate tests/prove_equiv/FpPipe3.arch  # compare at k+2 and k+3
arch prove-equiv --gold tests/prove_equiv/read_first --gate tests/buf_mgr  # cycle-by-cycle BufMgr equivalence
arch prove-equiv --gold tests/fifo_queue.arch --gate tests/linklist_queue.arch  # same delivered word stream
arch prove tests/buf_mgr/*.arch --top BufMgr --ram DataMem  # 256 queues, sustained paired transfers even when full
arch prove tests/buf_mgr_sm/*.arch --top BufMgrSm --ram DataMemSm  # four queues sharing 16 slots
arch prove tests/pipeline_buffered_read.arch tests/pipeline_multi_wait.arch tests/buf_mgr_sm/data_mem_sm.arch --top BufferedRead --ram DataMemSm
arch prove tests/pipeline_multi_wait.arch tests/buf_mgr_sm/data_mem_sm.arch --ram DataMemSm
arch prove tests/pipeline_multi_wait.arch tests/buf_mgr_sm/data_mem_sm.arch --ram DataMemSm --ram-top tests/pipeline_ram_top.sv
arch prove tests/pipeline_wait_chain.arch          # independently waiting stages
arch prove tests/pipeline_multi_wait.arch          # three independently timed waits
arch prove tests/pipeline_wait_stage.arch          # request ID, sampled reply and writeback
arch prove examples/cpu_pipeline.arch --defs examples/cpu_pipeline.defs.lean  # stalls, flushes, writeback
arch prove examples/nic400/Nic400ArbiterPolicy.arch  # highest QoS, rotate among ties
arch prove examples/nic400/Nic400ArCdcFifo.arch     # independent read and write clocks
arch prove tests/axi_dma/Mm2sFifo.arch --width 33    # include the packet boundary bit
arch formal MyModule.arch                            # defaults: z3, bound=20, 60s timeout
arch formal MyModule.arch --bound 64                 # deeper unroll
arch formal MyModule.arch --solver boolector         # or bitwuzla
arch formal MyModule.arch --emit-smt model.smt2      # dump the SMT-LIB2 for inspection
arch formal multi.arch --top MyTop                   # pick a top when the file has >1 module
arch formal MyModule.arch --emit-thread-proof-lean    # emit <input>.thread-proof.lean
arch formal MyModule.arch --check-thread-proof-lean \
  --thread-proof-lean-project proofs/lean_thread_lowering
arch formal MyModule.arch --check-thread-proof-lean \
  --thread-proof-lean-project proofs/lean_thread_lowering \
  --thread-proof-only                              # replay Lean and skip SMT
arch build MyModule.arch --check-construct-proof-lean \
  --construct-proof-lean-project proofs/lean_thread_lowering
arch build MyModule.arch --check-construct-proof-smt \
  --construct-proof-smt-solver z3
```

Output is one line per property — `PROVED up to bound N`, `REFUTED at cycle C` (with a per-cycle signal counterexample), `HIT at cycle C` for covers, `NOT REACHED within bound N`, or `INCONCLUSIVE` on solver timeout. Exit codes: `0` all-good, `1` any failure, `2` inconclusive, `3` compile error. Scope in v1 is flat modules with scalar signals (`UInt<N>` / `SInt<N>` / `Bool` / `Bit`), single clock, no sub-`inst`; anything out of scope errors out with a pointer at the offending construct.

## Learning from your own mistakes

Every `arch check`/`build`/`sim`/`formal` invocation quietly records an error→fix pair whenever a failed compile is followed by a successful one on the same file. Data lives locally under `~/.arch/learn/`, never leaves the machine, and is queryable by LLM agents (or you) through `arch advise`:

```sh
arch check MyModule.arch            # fails → pending entry stashed
# …edit the file to fix the error…
arch check MyModule.arch            # succeeds → prints: 📚 Learned: [width_mismatch] <diff>

arch learn-index                    # rebuild BM25 retrieval index
arch advise "width mismatch"        # top-K past fixes matching the query
arch learn-stats                    # counts by error_code
arch learn-prune --code other --dry-run    # preview removal by error code, substring, or age
arch learn-clear                    # wipe the store
```

Design goals: **local-first** (no telemetry, no network); **capped** (100 MB default via `ARCH_LEARN_MAX_MB`, warns at 90% full); **opt-out** (`ARCH_NO_LEARN=1` disables capture entirely). The long-term roadmap — idiom capture, contributor sharing, promoting stable patterns to compiler lints — lives in [`doc/archive/plan_arch_learning_system.md`](doc/archive/plan_arch_learning_system.md).

## Code graph tooling

`arch graph` emits and queries a compiler-native JSONL code graph for
downstream tooling, review workflows, and agent context retrieval. The graph is
a toolchain artifact, not HDL semantics: it summarizes files, constructs,
doc-comment provenance, calls, dependencies, and impact neighborhoods.

```sh
arch graph index src/ examples/ --out .archgraph --clean
arch graph query "fifo" --index .archgraph
arch graph callers "helper_fn" --index .archgraph
arch graph impact "AxiWriteArb" --depth 2 --index .archgraph
arch graph context "add coverage to the write arbiter" --index .archgraph
arch graph context "which module does this instance use?" --index .archgraph --token-budget 200 --include-source
arch graph dev-index --root . --out .archdevgraph
arch graph dev-query "pipe_reg declaration" --root . --index .archdevgraph --token-budget 400
arch graph dev-query "pipe_reg output-port reset" --root . --index .archdevgraph --token-budget 200 --include-source
arch graph html --index .archgraph --out arch-graph.html
```

`query`, `callers`, `impact`, and `context` accept `--json` for
machine-readable output. `graph html` renders a standalone searchable HTML
viewer with clickable source links, node details, incoming/outgoing edges, and a
local neighborhood view. The index directory defaults to `.archgraph/`.
`context` accepts `--token-budget` for compact agent retrieval. Queries reject
stale source files or a changed generator; rebuild the user index with
`arch graph index ... --clean`. The separate `.archdevgraph/` maps reviewed
language features to Rust symbols, tests, the specification, skill, and MCP
guidance. Its mappings are curated ownership links, not inferred call edges;
`dev-query` validates indexed source fingerprints and accepts `--role` filters
and `--best-match` (return only the uniquely highest-ranked feature, rejecting
a top-rank tie).
The bundled map tracks every variant in the core declaration, statement,
thread, type, expression, and operator AST inventories; CI rejects unmapped
new variants. See [developer graph coverage](doc/codegraph_feature_coverage.md)
for the exact boundary and ownership limitations.
Hosts can opt into [compiler context preflight](doc/compiler_context_preflight.md)
to retrieve verified owner evidence before invoking an agent; known-file reads
bypass graph, and incomplete evidence explicitly requests targeted search.
For text responses, `context` and `dev-query` accept `--include-source` to
append a short, freshness-checked source line. Context hits for imports and
instances also show the indexed target declaration.

## AI assistant support

This repo includes two optional Codex-facing helpers:

- [`mcp/`](mcp/) — an ARCH MCP server that exposes compiler-backed tools for
  construct syntax, file writing/checking, SystemVerilog build/lint, simulation,
  formal checks, and local `arch advise` learning-store retrieval.
- [`skills/arch-programming`](skills/arch-programming/) — an installable Codex
  skill with bundled ARCH reference snapshots and a workflow that prefers the
  MCP server when available.

Install the skill into the default Codex skill directory with:

```sh
mkdir -p "${CODEX_HOME:-$HOME/.codex}/skills"
cp -R skills/arch-programming "${CODEX_HOME:-$HOME/.codex}/skills/"
```

Register the MCP server separately by following [`mcp/README.md`](mcp/README.md).

## Language snapshot

### Combinational logic

```arch
module Adder
  param WIDTH: const = 32;
  port a:   in UInt<WIDTH>;
  port b:   in UInt<WIDTH>;
  port sum: out UInt<WIDTH>;

  comb
    sum = a +% b;   // wrapping add — result width = max(W(a), W(b)) = 32, no overflow widening
  end comb
end module Adder
```

Arch arithmetic follows IEEE 1800-2012 §11.6 (`a + b` on two `UInt<32>` yields `UInt<33>`), so the classic same-width-result spelling is `(a + b).trunc<32>()`. The wrapping operators `+%`, `-%`, `*%` are the shortcut for "same-width modular arithmetic" — `a +% b` drops the overflow bit directly. Mixing widths still requires explicit `.trunc<N>()`, `.zext<N>()`, or `.sext<N>()`.

### Finite state machine with `fsm`

Named states, exhaustive transition checking, automatic reset, auto-generated legal-state assertion and per-state / per-transition cover properties.

```arch
fsm TrafficLight
  port clk:  in Clock<SysDomain>;
  port rst:  in Reset<Async, High>;
  port tick: in Bool;
  port light: out pipe_reg<UInt<2>, 1> reset rst=>0;   // 0=Red, 1=Yellow, 2=Green

  state [Red, Green, Yellow]
  default state Red;
  default seq on clk rising;

  state Red
    seq
      light@1 <= 0;
    end seq
    -> Green when tick;
  end state Red

  state Green
    seq
      light@1 <= 2;
    end seq
    -> Yellow when tick;
  end state Green

  state Yellow
    seq
      light@1 <= 1;
    end seq
    -> Red when tick;
  end state Yellow
end fsm TrafficLight
```

### FIFO with `fifo`

One keyword covers sync / async / LIFO / overflow variants. Dual-clock async is auto-detected from two distinct `Clock<D>` ports and inserts gray-code pointer CDC automatically. Overflow/underflow SVA is auto-generated.

```arch
fifo SyncFifo
  param DEPTH: const = 16;
  param T: type = UInt<32>;

  port clk: in Clock<SysDomain>;
  port rst: in Reset<Sync>;

  port push_valid: in Bool;    port push_ready: out Bool;    port push_data: in T;
  port pop_valid:  out Bool;   port pop_ready:  in Bool;     port pop_data:  out T;

  port full:  out Bool;
  port empty: out Bool;
end fifo SyncFifo
```

Swap `Clock<SysDomain>` + a second `Clock<OtherDomain>` for a gray-code CDC async FIFO — no other code changes needed.

### Reusable port bundles with `bus`

Define a bus once, instantiate as `initiator` (keeps directions) or `target` (flips all directions). Codegen flattens `m_axi.aw_valid` → `m_axi_aw_valid` in the SV port list.

```arch
bus SimpleAxi
  param DATA_W: const = 32;

  // Signals from the initiator's perspective
  aw_valid: out Bool;
  aw_ready: in  Bool;
  aw_addr:  out UInt<32>;
  w_valid:  out Bool;
  w_ready:  in  Bool;
  w_data:   out UInt<DATA_W>;
  b_valid:  in  Bool;
  b_ready:  out Bool;
end bus SimpleAxi
```

Usage in a module:

```arch
module DmaTop
  port clk:     in Clock<SysDomain>;
  port rst:     in Reset<Sync>;
  port m_axi:   initiator SimpleAxi;     // drives aw_valid, reads aw_ready, etc.
  port s_ctrl:  target SimpleAxi;        // flipped — reads aw_valid, drives aw_ready
  // ...
end module DmaTop
```

### Multi-cycle protocols with `thread`

Thread blocks describe multi-cycle protocols as straight-line code. The compiler lowers each thread to a synthesizable FSM with `wait until`, `fork/join`, counted `for` loops, and `resource`/`lock` arbitration. See `doc/thread_spec_section.md`.

## First-class constructs

| Keyword | Purpose | Status |
|---------|---------|--------|
| `module` | Combinational / registered logic | Done |
| `fsm` | Finite state machine with named states | Done |
| `pipeline` | Staged datapath with hazard logic | Done |
| `thread` | Multi-cycle sequential protocol | Done |
| `fifo` / `lifo` | Sync / async FIFO | Done |
| `ram` | BRAM / SRAM / ROM | Done |
| `arbiter` | N-requester grant logic | Done |
| `counter` | Wrap / saturate / Gray / one-hot / Johnson | Done |
| `bus` | Reusable parameterized port bundle | Done |
| `synchronizer` | CDC primitives (FF, Gray, handshake, pulse, reset) | Done |
| `regfile` | Multi-port register file | Done |

Key rules:
- Every construct uses `keyword Name ... end keyword Name` — no braces
- No implicit width conversions — use `.trunc<N>()`, `.zext<N>()`, `.sext<N>()`
- Clock domain mismatches are compile errors, not warnings

See `doc/ARCH_HDL_Specification.md` for the full language reference and `doc/COMPILER_STATUS.md` for implementation status.

## Onboarding

- Start here for a fast contributor orientation: `doc/ONBOARDING_CHEATSHEET.md`

### PR review gate

Install the versioned local git hooks with:

```sh
scripts/setup_hooks.sh        # sets core.hooksPath=.githooks and chmods the hooks
```

This installs two guards: `pre-push` (the PR-review-marker gate below) and
`pre-commit`, which keeps work out of the shared **primary** checkout — commit
from your own linked worktree (`git worktree add ../arch-wt-<name> -b <branch>`)
so concurrent sessions don't share one working tree. Both are client-side guards
(bypass `pre-commit` for a one-off with `WORKTREE_ENFORCE_SKIP=1` or
`git commit --no-verify`).

### New-worktree setup

`.lake/` build output is untracked, so a freshly created worktree has none.
If you have the Lean toolchain installed, build the construct-proof project
once per worktree:

```sh
(cd proofs/lean_thread_lowering && lake build)   # ~4s; needed by cargo test
```

Skipping it does not fail cleanly — the two `construct_proof_lean_*` tests in
`tests/formal_test.rs` guard on `lake` being *available*, not on the project
being *built*, so they run and fail with `unknown module prefix
'ArchConstructProof'`, which reads like a broken proof rather than a missing
build. (Machines without `lake` skip these tests entirely and are unaffected;
the required `cargo test` gate in CI installs no Lean toolchain by design — see
the dependency-policy note in `.github/workflows/test.yml`. The `arch prove`
tests run in their own opt-in workflow, `.github/workflows/prove-tests.yml`.)

`proofs/lean_fp_equiv` is a standalone proof project — no cargo test depends
on it, and it takes ~2.5min to build. See `proofs/lean_fp_equiv/README.md` if
you need it.

Before opening a PR, run a code-review pass against the branch diff, address or
accept the findings, then record the reviewed HEAD:

```sh
scripts/pre_pr_review.sh mark
scripts/pre_pr_review.sh check
```

The installed `pre-push` hook checks `codex/*` branches and blocks the push when
the review marker is missing or stale, so review happens before PR creation.
After opening a PR, monitor GitHub Actions and fix any branch-caused failures:

```sh
scripts/monitor_pr_ci.sh              # current branch PR
scripts/monitor_pr_ci.sh 537          # explicit PR
```

If the monitor reports failed checks, inspect the linked logs, fix the branch,
push, and rerun the monitor until the PR checks pass.

## Tests

```sh
cargo test            # 52 snapshot + 12 error-case integration tests
```

The `tests/e203/` directory contains benchmark modules from the E203 HBirdv2 RISC-V core verified via `arch sim`:

| Module | Description | Tests |
|--------|-------------|-------|
| `e203_exu_regfile` | 2R1W register file | 5 (+ Verilator cross-check) |
| `e203_exu_wbck` | Write-back arbiter | 6 (+ Verilator cross-check) |
| `e203_ifu_litebpu` | Static branch predictor | 11 (+ Verilator cross-check) |
| `e203_exu_alu_dpath` | Shared ALU datapath | 26 |
| `e203_exu_alu_bjp` | Branch/jump unit | 25 |

The `tests/thread/` directory contains 10 thread construct tests (all Verilator-clean):

| Test | Feature |
|------|---------|
| `basic_thread` | `wait until` handshake, seq/comb assigns |
| `named_thread` | Multiple independent named threads |
| `thread_once` | One-shot calibration sequence |
| `wait_cycles` | Counter-based delay |
| `thread_if_else` | Conditional logic within a state |
| `fork_join` | AXI AW+W parallel handshake |
| `thread_for_loop` | Burst read with counted loop |
| `generate_thread` | 4-channel DMA via generate_for |
| `resource_lock` | Shared bus with priority arbiter |
| `shared_reduction` | Multi-driver `r_ready` with OR reduction |
| `shared_and_reduction` | Multi-driver `all_ready` with AND reduction (comb-driven, idle-thread identity) |
| `shared_and_reduction_seq` | Multi-driver `all_ready` with AND reduction (seq-driven, shadow-wire lowering) |

## Editor support

- **VSCode**: `editors/vscode/` — symlink to `~/.vscode/extensions/arch-hdl`
- **Vim**: `editors/vim/syntax/arch.vim`
