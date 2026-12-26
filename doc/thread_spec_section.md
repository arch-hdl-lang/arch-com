# 20.  Thread Block

> **Status: Implemented.** All features below are supported: `wait until`, `wait N cycle`, `thread once`, named threads, `fork`/`join`, `for` loops with `wait`, **`if/else` with `wait` inside either branch (dispatch-and-rejoin lowering, v0.45.0+)**, `generate for/if` with threads, `resource`/`lock`, `shared(or|and)`. Compiler lowers thread → FSM + inst at AST level.

A `thread` block is a sequential block that may span multiple clock cycles.  The compiler lowers it to a synthesizable FSM — each `wait` statement becomes a state boundary.  It provides the same expressive power as a hand-written `fsm` but reads as straight-line sequential code.

`seq` remains stateless (one clock edge, no implicit state).  `thread` is explicitly stateful.

> **For compiler contributors:** the algorithm that turns `thread` blocks into FSMs, arbiters, and a synthesized `_<Module>_threads` submodule lives in [`thread_lowering_algorithm.md`](thread_lowering_algorithm.md).  This section defines what users write and what they observe; the lowering doc defines how the compiler implements those guarantees.

## 20.1  Basic Syntax

```
thread on clk rising, rst_n low
  // Drive AXI read address
  ar_valid = 1;
  ar_addr  = addr_r;
  wait until ar_ready;
  ar_valid = 0;

  // Collect read response
  r_ready = 1;
  wait until r_valid;
  r_ready = 0;
  data_r <= r_data;
end thread
```

The clock and reset clause follows the same syntax as `seq`.  The thread repeats from the top after reaching `end thread` (implicit loop), or can be made one-shot with `thread once`.

### Compiler output

The above lowers to:

```
// Compiler-generated FSM (2-bit state register)
reg [1:0] _proc_state;

always_ff @(posedge clk or negedge rst_n) begin
  if (!rst_n)
    _proc_state <= 2'd0;
  else case (_proc_state)
    0: if (ar_ready) _proc_state <= 1;
    1: if (r_valid)  _proc_state <= 0;
  endcase
end

always_comb begin
  ar_valid = (_proc_state == 0);
  ar_addr  = addr_r;
  r_ready  = (_proc_state == 1);
end

always_ff @(posedge clk)
  if (_proc_state == 1 && r_valid)
    data_r <= r_data;
```

## 20.2  Protocol Primitives

All primitives from §19.2.2 are available inside `thread` blocks:

| Primitive | Meaning |
|-----------|---------|
| `wait until cond` | Pause until condition is true — becomes a state boundary |
| `if cond { … wait … } else { … wait … }` | Either or both branches may contain `wait`. Lowered as a single dispatch state plus per-branch substates that rejoin after the `if/else` (v0.45.0+; see [doc/thread_lowering_proof.md §II.10](thread_lowering_proof.md)). |
| `wait N cycle` | Pause for exactly N clock cycles — counter + state boundary |
| `fork ... and ... join` | Drive parallel channels — per-arm done-bit registers |
| `if/elsif/else` | Conditional logic within a state |
| `for i in 0..N` | Repeated operations — loop counter + state boundary per iteration |

## 20.3  Fork/Join

```
thread on clk rising, rst_n low
  // AXI write: address and data channels in parallel
  fork
    aw_valid = 1;
    aw_addr  = addr_r;
    wait until aw_ready;
    aw_valid = 0;
  and
    w_valid = 1;
    w_data  = data_r;
    wait until w_ready;
    w_valid = 0;
  join

  // Wait for write response
  b_ready = 1;
  wait until b_valid;
  b_ready = 0;
  resp_r <= b_resp;
end thread
```

The `fork/join` lowers to parallel done-bit tracking as described in §19.2.2 — no simulation-only constructs.

## 20.4  Loops

```
thread on clk rising, rst_n low
  // AXI burst read: issue one AR, collect N beats
  ar_valid = 1;
  ar_addr  = base_addr;
  ar_len   = BURST_LEN - 1;
  wait until ar_ready;
  ar_valid = 0;

  for i in 0..BURST_LEN-1
    r_ready = 1;
    wait until r_valid;
    buf[i] <= r_data;
  end for
  r_ready = 0;
end thread
```

The `for` loop with `wait` generates a counter register (`_loop_cnt`) and a loop-body state. The compiler infers the minimum counter width from the end expression's type: if the end expression references a `UInt<N>` port or register, the counter is `UInt<N>` rather than the default `UInt<16>`. For example, `for i in 0..burst_len_r-1` where `burst_len_r: UInt<8>` generates an 8-bit counter instead of 16-bit, saving FFs in synthesized designs.

## 20.5  One-Shot Thread

By default, a thread repeats from the top.  Use `thread once` for initialization or single-transaction sequences:

```
thread once on clk rising, rst_n low
  // One-time calibration sequence
  cal_start = 1;
  wait until cal_done;
  cal_start = 0;
  cal_valid_r <= 1;
end thread once
```

The compiler generates a terminal state that holds after completion.

## 20.6  Named Thread

Threads can be named for readability and to support multiple threades in one module:

```
thread WriteHandler on clk rising, rst_n low
  ...
end thread WriteHandler

thread ReadHandler on clk rising, rst_n low
  ...
end thread ReadHandler
```

Each named thread generates an independent FSM with its own state register (`_write_handler_state`, `_read_handler_state`).

## 20.7  Generate with Threads

Threads work with `generate for` and `generate if`.  The loop variable is a compile-time constant within each unrolled instance.

```
module MultiChannelDma
  param NUM_CH: const = 4;
  port clk:   in Clock<SysDomain>;
  port rst_n: in Reset<Async, Low>;
  port addr:  in Vec<UInt<32>, NUM_CH>;
  port data:  in Vec<UInt<32>, NUM_CH>;
  port done:  out Vec<Bool, NUM_CH>;

  generate for i in 0..NUM_CH-1
    thread DmaChannel_i on clk rising, rst_n low
      // each thread gets its own FSM, parameterized by i
      aw_valid[i] = 1;
      aw_addr[i]  = addr[i];
      wait until aw_ready[i];
      aw_valid[i] = 0;
      done[i] <= 1;
    end thread DmaChannel_i
  end generate for i
end module MultiChannelDma
```

The compiler unrolls and produces `NUM_CH` independent FSMs with state registers `_dma_channel_0_state`, `_dma_channel_1_state`, etc.

Conditional generation:

```
generate if HAS_WRITE
  thread WriteHandler on clk rising, rst_n low
    ...
  end thread WriteHandler
end generate if
```

## 20.8  Resource Locking (`resource` / `lock`)

When multiple threads share a bus or set of signals, they need exclusive access.  The `resource` declaration and `lock` block provide synthesizable mutual exclusion.

### 20.8.1  Declaration

```
resource axi_wr: mutex<round_robin>;
resource bus:    mutex<priority>;
resource bw:     mutex<weighted<8>>;
```

The `mutex<policy>` type declares a shared resource with an arbitration policy.  The policy reuses existing `arbiter` policies: `round_robin`, `priority`, `lru`, `weighted<W>`, and a user-named function for custom policies (v0.46.0+).

For custom policies, use the block form with an inline `hook` clause — same syntax as `arbiter`'s `hook grant_select(...)`:

```
resource bus: mutex<MyQosPolicy>
  hook grant_select(req_mask: UInt<4>, last_grant: UInt<4>, qos: UInt<8>) -> UInt<4>
       = MyQosPolicy(req_mask, last_grant, qos);
end resource bus
```

If a `lock` references a resource that has no explicit `resource` declaration, the compiler defaults to `mutex<priority>`.

### 20.8.2  Lock Block

```
generate for i in 0..NUM_CH-1
  thread DmaChannel_i on clk rising, rst_n low
    // ... prepare addr/data locally ...

    lock axi_wr
      fork
        axi.aw_valid = 1;
        axi.aw_addr  = ch_addr[i];
        wait until axi.aw_ready;
        axi.aw_valid = 0;
      and
        axi.w_valid = 1;
        axi.w_data  = ch_data[i];
        wait until axi.w_ready;
        axi.w_valid = 0;
      join

      axi.b_ready = 1;
      wait until axi.b_valid;
      axi.b_ready = 0;
    end lock axi_wr

    ch_done[i] <= 1;
  end thread DmaChannel_i
end generate for i
```

A thread reaching `lock` asserts its request.  The thread stalls until granted.  Signals inside the `lock` body are driven through a grant-indexed mux.  When execution reaches `end lock`, the thread releases the resource.

### 20.8.3  Compiler-Generated Hardware

The compiler generates three components:

1. **Arbiter** — synthesised as a real `arbiter` Item (named `_arb_<Mod>_<res>`) and instantiated inside the merged threads module (v0.46.0+).  This makes every `arbiter`-supported policy directly available to `lock`-block arbitration without duplicate codegen — round_robin, priority, lru, weighted, and custom-via-hook all just work.  Each thread produces a `req[i]` signal packed into `request_valid[N]`; the arbiter drives `request_ready[N]`, unpacked back into per-thread `grant[i]` wires.  Unlike a standalone `arbiter` (per-cycle transactional grants), the synthesized lock arbiter carries a **hold latch**: the grant is pinned to the current owner until it releases — either its request deasserts (re-arbitration is combinational that same cycle, so a waiting thread is admitted the *same cycle* the holder reaches `end lock`), or its `request_release[i]` pulse fires (asserted by the lock's last body state on its exit transition, so a thread that re-locks back-to-back in a loop — request never deasserting — still rotates the grant to a waiting contender at each `end lock` boundary).  No policy rotation or later-arriving higher-priority requester can take the grant mid-critical-section.

2. **Mux** — all signals driven inside `lock` bodies are routed through a `grant`-indexed mux.  Only the granted thread's values reach the shared signals.

3. **Stall logic** — a thread's FSM holds at the `lock` entry state while `grant[i]` is deasserted.

```systemverilog
// Compiler-generated sketch for mutex<round_robin> with 4 threads:
wire [3:0] axi_wr_req;
wire [3:0] axi_wr_grant;
wire [1:0] grant_idx;

// Arbiter (round-robin)
// ... standard round-robin logic ...

// Mux: granted thread drives the bus
always_comb begin
  case (grant_idx)
    0: begin axi_aw_addr = ch_addr_0; axi_w_data = ch_data_0; end
    1: begin axi_aw_addr = ch_addr_1; axi_w_data = ch_data_1; end
    2: begin axi_aw_addr = ch_addr_2; axi_w_data = ch_data_2; end
    3: begin axi_aw_addr = ch_addr_3; axi_w_data = ch_data_3; end
  endcase
end

// Per-thread FSM stalls at lock state when not granted
// Thread 0: if (_dma_channel_0_state == LOCK_ENTRY && !axi_wr_grant[0]) hold;
```

### 20.8.4  Resource Types

| Type | Meaning | Hardware | Use case |
|------|---------|----------|----------|
| `mutex<policy>` | Exclusive — one holder at a time | Arbiter + mux | Single-port bus sharing |
| `semaphore<N, policy>` | Up to N concurrent holders | Counter-based arbiter | Multi-port memories, banked buses; limiting concurrency (e.g. only 4 of 32 threads in an AR phase) |

`semaphore<N, policy>` (v0.71.0+) declares a resource with up to `N`
concurrent holders instead of `mutex`'s exclusive one. `N` is a const expr —
a literal or a module-param reference (`param WORKERS: const = 4; resource
pool: semaphore<WORKERS, round_robin>;`) — evaluated at elaboration time; it
must be `>= 1` (a `semaphore<0, ...>` is a compile error). `policy` reuses
the exact same vocabulary as `mutex`: `round_robin`, `priority`, `lru`,
`weighted<W>`, and custom-via-`hook`.

```
resource pool: semaphore<4, round_robin>;

generate for i in 0..NUM_WORKERS-1
  thread Worker_i on clk rising, rst_n low
    wait until start[i];
    lock pool
      // only 4 of NUM_WORKERS workers are ever inside here at once
      ar_valid[i] = 1;
      wait until ar_ready[i];
      ar_valid[i] = 0;
    end lock pool
  end thread Worker_i
end generate for i
```

**`semaphore<1, policy>` is semantically identical to `mutex<policy>`** —
the compiler lowers the two identically (`semaphore<1, policy>` takes
exactly the same codegen path as `mutex<policy>`; no separate
holder-counting machinery is synthesized for `N == 1`).

**Hardware.** For `N > 1`, on top of the synthesized arbiter (§20.8.3)
shared with `mutex`, the compiler additionally synthesizes, per thread `i`:

- `held_i` — a register, set when thread `i` is admitted and cleared when
  it releases (its `req` deasserts because it has exited the `lock` body).
- `waiting_i = req_i & !held_i` — only *not-yet-admitted* requesters
  compete for arbitration; an already-held thread stops asserting its
  request into the arbiter the cycle after admission, freeing the arbiter
  to pick the next waiter while the first thread keeps holding.
- `holder_count = Σ held_i` and `admit_i = arb_grant_i & waiting_i &
  (holder_count < N)` — the arbiter's per-cycle single winner is admitted
  only while there's a free slot.
- `grant_i = held_i | admit_i` — the signal `lock` gates output-driving
  and state transitions on (same role `grant_i` plays for `mutex`).

Because `admit_i` is purely combinational, a thread that wins arbitration
while the semaphore isn't fully occupied sees `grant_i` go high the *same*
cycle — the "zero-cycle lock" property `mutex` already has (§20.8.2)
generalizes per-holder to `semaphore`. What does **not** generalize
cycle-for-cycle: when a holder releases, the freed slot becomes visible to
a waiting thread's `admit_i` only once that holder's `req` has actually
deasserted, which (in the default FSM/SV lowering) happens one clock edge
after the release condition becomes true — a release and the next thread's
admission are never in the same cycle in the SV/FSM backend. (This is not
new to `semaphore`: `mutex` has the exact same one-cycle release-to-re-grant
latency for the same structural reason — it's just newly worth calling out
here because `semaphore` is where multiple waiters commonly matter. Note
`--thread-sim parallel`'s coroutine model releases and re-admits within the
same `eval()`, so it does *not* have this one-cycle bubble — the two
backends are independently correct but not cycle-identical for a
release-then-recontend `lock` body; see
`tests/thread/tb_semaphore_basic.cpp` and its two independent PASS checks.)

**Deadlock freedom.** See §20.8.5's "Deadlock prevention" rule below — the
nested-lock ban is the deadlock-prevention mechanism, and that argument is
resource-kind agnostic (it never assumed exclusive, single-holder locking),
so it covers `semaphore<N>` unchanged.

### 20.8.5  Rules

- **Exclusive drive**: signals driven inside a `lock` block must not be driven outside any `lock` on the same resource.  The compiler enforces this — these signals have no defined driver when no thread holds the lock (the mux defaults to zero or the last granted value, configurable).
- **Multiple resources**: a thread may lock different resources in sequence, but nested `lock` blocks are a compile error.  The compiler currently does not support holding multiple resource locks simultaneously.
- **Nested locks**: any `lock` block inside another `lock` block — including nesting through `if`/`elsif`/`else`, `for`, `fork`/`join`, or `do..until` — is rejected at elaboration time with `nested lock blocks are not supported`, regardless of resource kind (`mutex` or `semaphore`, in any combination — see `test_nested_lock_rejects_mutex_inside_semaphore` / `test_nested_lock_rejects_semaphore_inside_mutex` in `tests/integration_test.rs`).  This keeps the implemented mutual-exclusion invariant simple.
- **Deadlock prevention (implemented)**: the nested-lock ban *is* the deadlock-prevention mechanism.  The classic lock-order deadlock (thread 1 holds A while acquiring B; thread 2 holds B while acquiring A) requires a thread to hold one resource while requesting another — exactly the hold-and-wait shape the nesting ban makes unrepresentable.  With hold-and-wait impossible and a fixed-priority total order on threads at each arbiter, the waits-for graph is a DAG by construction; see the formal proof in `doc/thread_lowering_algorithm.md` §"Liveness and Safety: Lock Correctness" (invariant 5, "Lock deadlock freedom"; introduced together with the nesting ban in commit `f91e78a`).  No separate lock-order warning is emitted — none is needed while the ban holds.  This argument is resource-kind agnostic (it never assumed exclusive, single-holder locking), so it covers `semaphore<N>` unchanged: an edge in the waits-for graph is still an edge no matter how many concurrent holders a resource allows.  If a future compiler version relaxes the nesting ban, a static lock-order cycle analysis must be added as part of that change.
- **No lock in `comb`/`seq`**: `lock` is only valid inside `thread` blocks.

## 20.9  Interaction with Other Blocks

| Block | Reads from thread | Writes to thread |
|-------|-------------------|-------------------|
| `comb` | Can read registers written by thread | Can drive wires read by `wait until` conditions |
| `seq` | Can read registers written by thread | Can write registers read by thread (separate driver — no conflict if different signals) |
| `thread` | Can read registers from another thread | Must not write the same register as another thread (single-driver rule) |

The single-driver rule applies per signal: a register may be driven by exactly one `thread`, `seq`, or `fsm` block.

## 20.10  Thread vs FSM vs Seq

| Feature | `seq` | `fsm` | `thread` |
|---------|-------|-------|-----------|
| Spans multiple cycles | No | Yes | Yes |
| Explicit states | — | Yes (named) | No (implicit from `wait`) |
| State visible to user | — | Yes (enum) | No (compiler-internal) |
| `wait until` | No | No (use `transition ... when`) | Yes |
| `fork/join` | No | No | Yes |
| Best for | Simple registered logic | Complex control with named states | Sequential protocols, handshakes |

**Rule of thumb:** use `seq` for single-cycle register updates, `fsm` when you want named states and explicit transitions, `thread` when the logic is naturally sequential but spans multiple cycles.

## 20.11  Relation to TLM Method Threads

`tlm_method` uses `thread` as its implementation vocabulary. A target method is written as a dotted-name thread (`thread s.read(addr) ... return data; end thread s.read`) or as the equivalent named form with `implement target s.read(addr)`. An initiator method call is legal only inside a thread body as a direct assignment RHS (`dst <= m.read(addr);`) or as an RHS-fork issue (`dst <= fork m.read(addr); ... join all;`). Serialized direct blocking initiator calls may appear in counted `for` loops and in `if`/`elsif`/`else` branches; conditional branches lower to branch/join states, so only the selected branch issues its TLM calls before control rejoins. RHS-fork groups may run a compute-only tail after `join all;`; the tail is limited to sequential assignments and nested compute-only `if`/`elsif`/`else` branches.

Target method threads reuse ordinary thread lowering before generated response states, including waits, branches, counted loops, `fork`/`join`, locks, and branch-local returns. Statements after a `return` in the same block are rejected.

The current compiler does not have a file-scope `implement BusName.method rtl` block. The accepted `implement` spelling is a thread-header annotation, and it lowers through the same TLM call-site/cohort machinery as ordinary TLM threads.

## 20.12  Multi-Round Threads: Static Round-Robin Assignment

When a thread must process more work items than there are threads (e.g. `total_xfers > NUM_OUTSTANDING`), the natural pattern is **static round-robin assignment**: thread `i` owns work items `i, i+N, i+2N, ...`.  No shared counter is needed — each thread tracks only its own completion count.

### Pattern

```arch
// Per-thread completion counter (module-level reg)
reg thread_complete: Vec<UInt<16>, NUM_OUTSTANDING> reset rst => 0;

generate_for i in 0..NUM_OUTSTANDING-1
  thread Worker_i on clk rising, rst high
    // Wait condition: thread i's next item must be in range.
    // Item index = i + thread_complete[i] * NUM_OUTSTANDING
    wait until active and ((thread_complete[i] << $clog2(NUM_OUTSTANDING)) + i < total_work_r);

    // ... do work for item index (thread_complete[i] * NUM_OUTSTANDING + i) ...

    // Advance this thread's counter — no race, only thread i writes thread_complete[i]
    thread_complete[i] <= (thread_complete[i] + 1).trunc<16>();
  end thread Worker_i
end generate_for
```

### Done detection

```arch
// Sum completions across all threads
let tc01: UInt<17> = thread_complete[0] + thread_complete[1];
let tc23: UInt<17> = thread_complete[2] + thread_complete[3];
let total_complete: UInt<18> = tc01 + tc23;
let all_done: Bool = active_r and (total_work_r != 0)
    and (total_complete == total_work_r.zext<18>());
```

### Why not a shared counter?

A shared counter (`xfers_issued_r`) appears simpler but has a race condition: all threads see `issued < total` simultaneously and all advance to the lock-request state in the same cycle.  By the time later threads acquire the lock, the counter may already be at `total`, but they are committed to issuing work — causing over-issuance and `done` never firing.

Static round-robin avoids this entirely: thread `i` can only issue its own subset of items, and its local completion counter is only incremented by thread `i`.

### Performance

Static round-robin achieves the same throughput as a shared counter in the common case (work items ≥ NUM_OUTSTANDING), with zero arbitration overhead.  For unbalanced workloads where some items complete faster than others, threads with a higher assigned load finish last, but there is no work-stealing.  If load balancing is required, a shared counter with a larger lock scope (locking while reading AND incrementing the counter) is correct but limits parallelism.

## 20.13  `do..until` Inside `lock` — No Dead Cycle

The `do..until` loop inside a `lock` block has a subtle but important timing property: the first iteration fires **the same cycle the lock is granted**.

```arch
lock ar_ch
  do
    ar_valid = 1;
    ar_addr  = addr_r;
    ar_id    = i;
  until ar_ready;    // exits when ar_ready is asserted
end lock ar_ch
```

The compiler generates:
- **Comb outputs** (`ar_valid`, `ar_addr`, `ar_id`) are gated by `grant_i` — they appear the cycle the grant is asserted
- **State transition** fires when `grant_i && ar_ready` — same edge
- If `ar_ready` is already high when the grant fires, the lock is acquired and released in a single cycle (zero lock latency for trivially ready slaves)

Contrast with `wait until` after the lock header: `wait until` always adds a one-cycle pause between arriving at the state and observing the condition.  Use `do..until` when the loop body should drive combinationally while waiting.

## 20.14  Trailing Seq Assigns After State Boundaries

Seq assigns (`<=`) that appear immediately after a `do..until` or `wait until` statement are **automatically merged** into the preceding state's exit condition by the compiler.  This eliminates a dead cycle:

```arch
// Without merge: seq assign would fire a cycle AFTER the do..until exits
do
  ar_valid = 1;
until ar_ready;
ar_done_r <= 1;   // ← compiler merges this into the do..until exit guard
```

The merge fires `ar_done_r <= 1` on the same clock edge as the `ar_ready` handshake — no extra cycle.  This is only applied when:
- The seq assign follows immediately after the `do..until` / `wait until` (no intervening comb assigns or control flow)
- The state has a single, unconditional-except-for-condition transition

If the seq assign appears after a multi-transition state (e.g. inside a `for` loop), the compiler uses the loop exit condition as the guard instead of every iteration.

## 20.15  Comb Overlap Across State Transitions

When a state's single conditional transition fires (`wait until cond` or `do..until cond`), the compiler additionally drives the **next state's comb outputs during the transition cycle**.  This removes the dead cycle between back-to-back states:

```arch
thread on clk rising, rst_n low
  ar_valid = 1;
  ar_addr  = 32'd100;
  wait until ar_ready;   // ← the cycle ar_ready is high, r_ready is ALREADY driven

  r_ready = 1;
  wait until r_valid;
  data_r <= r_data;
end thread
```

The generated comb block contains an overlap arm alongside the normal per-state arm:

```sv
if (_t0_state == _t0_S1_wait_until) r_ready = 1;                 // normal
if (_t0_state == _t0_S0_wait_until && ar_ready) r_ready = 1;     // overlap
```

The overlap is Mealy-style: the next state's outputs respond to the transition condition combinationally. The next state's sequential body also executes on that edge, so a ready/valid successor cannot advertise `ready` without consuming an already asserted `valid` and its payload. If the successor's own transition condition is true, the state register advances through that successor on the same edge. Register values read by the overlapped comb and sequential logic are the *pre-transition* values.

**The overlap never applies when the next state is inside a `lock` body.** Lock-body outputs are gated by the arbiter grant (§20.8, §20.13); driving them from the preceding state would leak critical-section signals before the grant cycle.  Transitions *into* a lock block therefore always take the full cycle — the lock's own zero-cycle grant path (§20.13) is the mechanism that removes lock-entry latency, not the overlap.

The overlap also does not apply to:
- multi-transition states (fork/join dispatch, `if`/`else` dispatch) — the successor is condition-dependent
- successor states that are multi-transition dispatches, counter-based `wait N cycle` states, or unconditional action states — only a successor with one conditional transition has defined atomic-overlap semantics
- terminal states of `thread once` (self-loop; nothing to overlap)
- a successor that reads a register the current state assigns with `<=` — the successor's body runs on the current state's edge, where that register still holds its old value, so the successor would present (and a ready/valid successor could hand over) a payload from before the assignment. This covers the successor's comb outputs, its sequential body and its transition condition. The transition then takes the full cycle

TLM method target threads are lowered by a dedicated response-router path and do not participate in the overlap.  As with each state's own comb arm, a thread's `default_when` condition does not gate the overlap arm — `default_when` preempts the *seq* side (state register and registered assigns) only.

## 20.16  Auto-Emitted Spec-Contract SVA (`--auto-thread-asserts`)

Off-by-default flag on `arch build` / `arch sim` / `arch formal`. When set, the thread lowerer emits SVA properties anchored to the lowered state register `_t{i}_state` and per-thread counter `_t{i}_cnt`. They encode contracts the source spelled out (`wait until`, `wait N cycle`, `fork/join` branches) but the lowered comb+seq blob has lost — no downstream pass can recover them.

| Source construct | Property class | SVA shape |
|---|---|---|
| `wait until <cond>` | `_auto_thread_t{i}_wait_until_s{si}` | `(rst_inactive && state==si && cond) \|=> state==next` (or the overlapped successor's exit state when it also completes on that edge) |
| `wait <N> cycle` | `_auto_thread_t{i}_wait_stay_s{si}` + `_..._wait_done_s{si}` | stay (`cnt!=0` ⇒ stay) and done (`cnt==0` ⇒ advance) |
| `fork`/`join` branches | `_auto_thread_t{i}_branch_s{si}_b{bi}` | per-(cond, target) `(rst_inactive && state==si && cond) \|=> state==target` |

All wrapped in `synopsys translate_off/on`. Reset polarity inverted to the not-in-reset guard (active-low → bare `rst`, active-high → `!rst`). Skipped for terminal `thread once` last states (vacuous) and threads with `default_when` (the soft-reset escape can preempt any state). Unconditional transitions are not asserted: `|=> next` is trivially true and adds noise without catching anything new.

State-space-integrity properties (reachability cover, "state stays in declared range") are out of scope here — they belong with FSM-construct auto-gen and lowered threads will inherit them.

**Why these properties hold by construction.** Each property is a corollary of the lowering equivalence proof in [doc/thread_lowering_proof.md](thread_lowering_proof.md): Corollary W (wait_until progress, §II.11.1) follows from Theorem 1 / Lemma 2 clause (c); Corollary C (wait_cycles bounded liveness, §II.11.2) from Lemma 2 clause (d); Corollary B (fork/join branch faithfulness, §II.11.3) from Lemma F. An `ASSERTION FAILED` from one of these labels is therefore evidence of a compiler bug or a hand-edit of the lowered RTL, not a user-program bug.
