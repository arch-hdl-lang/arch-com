//! `emit_linklist` SV emitter (with op-controller helpers) — extracted from `codegen/mod.rs`.
//!
//! Lives in a child module of `codegen` so it can access `Codegen`'s
//! private fields and helpers without bumping their visibility. Mirrors
//! the per-construct submodule layout `sim_codegen/` already uses.

use super::*;

impl<'a> Codegen<'a> {
    pub(crate) fn emit_linklist(&mut self, l: &crate::ast::LinklistDecl) {
        use crate::ast::LinklistKind;
        let n = &l.name.name;
        let is_doubly = matches!(l.kind, LinklistKind::Doubly | LinklistKind::CircularDoubly);
        let is_circular = matches!(
            l.kind,
            LinklistKind::CircularSingly | LinklistKind::CircularDoubly
        );

        // Multi-head linklist support. NUM_HEADS defaults to 1; when set
        // to N > 1, the head / tail / length registers become arrays
        // indexed by a per-op `req_head_idx` port (validated at typecheck).
        // The node pool and free list stay shared across all heads.
        let num_heads = crate::typecheck::linklist_num_heads(l);
        let multi_head = num_heads > 1;
        // A queue of exactly `insert_tail` and `delete_head` on one singly
        // linked chain lets the two ops overlap in every phase. `arch prove`
        // checks this shape, so it gets the overlap handling below.
        let queue_pair = crate::typecheck::linklist_queue_pair(l);
        let multi_queue = crate::typecheck::linklist_multi_queue(l);
        let stack_pair = crate::typecheck::linklist_stack_pair(l);
        // `alloc` hands out slots that are not on the chain, so the free
        // count no longer says how many nodes are linked. A single-head list
        // that declares `alloc` next to an insert or delete op counts its
        // linked nodes in `_len_r`; `empty`, `length`, the delete ready and
        // the first-node test read that, and `full` stays the pool's.
        let list_len = crate::typecheck::linklist_counts_nodes(l);
        // `track tail: true`, or an op that needs the last node.
        let keeps_tail = crate::typecheck::linklist_keeps_tail(l);
        // Every other op set runs one state-changing op at a time: an op is
        // accepted only while none is in flight, and the op declared first
        // wins a tie. Its controllers were written for one op alone, and two
        // of them in one cycle assign the same free-list registers.
        let serial = !queue_pair && !multi_queue && !stack_pair;
        let num_heads_expr = l
            .params
            .iter()
            .find(|p| p.name.name == "NUM_HEADS")
            .and_then(|p| p.default.as_ref())
            .map(|e| self.emit_expr_str(e))
            .unwrap_or_else(|| "1".to_string());

        // Resolve DEPTH default expression and DATA SV type
        let depth_expr = l
            .params
            .iter()
            .find(|p| p.name.name == "DEPTH")
            .and_then(|p| p.default.as_ref())
            .map(|e| self.emit_expr_str(e))
            .unwrap_or_else(|| "16".to_string());

        let data_default_sv = l
            .params
            .iter()
            .find(|p| p.name.name == "DATA")
            .and_then(|p| match &p.kind {
                crate::ast::ParamKind::Type(ty) => Some(self.emit_port_type_str(ty)),
                _ => None,
            })
            .unwrap_or_else(|| "logic [7:0]".to_string());

        // Operations that touch a specific head (need `req_head_idx` when
        // multi-head). Shared-pool ops (alloc, free) and slot-addressed
        // ops (read_data, write_data, next, prev) don't.
        let head_addressed_op = |name: &str| {
            matches!(
                name,
                "insert_head" | "insert_tail" | "insert_after" | "delete_head" | "delete"
            )
        };

        // Ops that move the free list or the chain.
        let changes_state = |name: &str| {
            matches!(
                name,
                "alloc"
                    | "free"
                    | "insert_head"
                    | "insert_tail"
                    | "insert_after"
                    | "delete_head"
                    | "delete"
            )
        };

        // Find clk/rst port names
        let clk_name = l
            .ports
            .iter()
            .find(|p| matches!(&p.ty, crate::ast::TypeExpr::Clock(_)))
            .map(|p| p.name.name.as_str())
            .unwrap_or("clk");
        let rst_name = l
            .ports
            .iter()
            .find(|p| matches!(&p.ty, crate::ast::TypeExpr::Reset(_, _)))
            .map(|p| p.name.name.as_str())
            .unwrap_or("rst");

        // ── Module header ─────────────────────────────────────────────────────
        self.line(&format!("module {n} #("));
        self.indent += 1;
        // Preserve additional user parameters referenced by operation port
        // types, and keep them available for instance overrides.
        for p in &l.params {
            if !matches!(p.name.name.as_str(), "DEPTH" | "DATA" | "NUM_HEADS") {
                self.emit_param_decl(p, ",");
            }
        }
        if multi_head {
            self.line(&format!("parameter int  NUM_HEADS = {num_heads_expr},"));
        }
        self.line(&format!("parameter int  DEPTH = {depth_expr},"));
        self.line(&format!("parameter type DATA  = {data_default_sv}"));
        self.indent -= 1;
        self.line(") (");
        self.indent += 1;

        // clk / rst ports
        self.line(&format!("input  logic {clk_name},"));
        self.line(&format!("input  logic {rst_name},"));

        // Op ports — one group per declared op
        let all_ops = &l.ops;
        let status_ports: Vec<&crate::ast::PortDecl> = l
            .ports
            .iter()
            .filter(|p| {
                !matches!(
                    &p.ty,
                    crate::ast::TypeExpr::Clock(_) | crate::ast::TypeExpr::Reset(_, _)
                )
            })
            .collect();

        // Collect all port lines then emit with trailing comma logic
        let mut port_lines: Vec<String> = Vec::new();
        for op in all_ops {
            for p in &op.ports {
                let dir = match p.direction {
                    Direction::In => "input ",
                    Direction::Out => "output",
                };
                let ty_str = self.emit_ll_port_type(&p.ty);
                port_lines.push(format!("{dir} {ty_str} {}_{}", op.name.name, p.name.name));
            }
        }
        for p in &status_ports {
            let dir = match p.direction {
                Direction::In => "input ",
                Direction::Out => "output",
            };
            let ty_str = self.emit_ll_port_type(&p.ty);
            port_lines.push(format!("{dir} {ty_str} {}", p.name.name));
        }
        for (i, line) in port_lines.iter().enumerate() {
            let comma = if i < port_lines.len() - 1 { "," } else { "" };
            self.line(&format!("{line}{comma}"));
        }
        self.indent -= 1;
        self.line(");");
        self.line("");
        self.indent += 1;

        // Emit any functions defined in the same file as local `function
        // automatic` declarations (arch#852) — an `assert`/`cover` on this
        // linklist may call one, and SV has no free functions.
        self.emit_pending_functions();

        // ── Internal constants ────────────────────────────────────────────────
        self.line("localparam int HANDLE_W = $clog2(DEPTH);");
        self.line("localparam int CNT_W    = $clog2(DEPTH + 1);");
        if multi_head {
            self.line("localparam int HEAD_IDX_W = $clog2(NUM_HEADS);");
        }
        self.line("");

        // ── Free list: circular FIFO of slot indices ──────────────────────────
        self.line("// Free list — circular FIFO of available slot indices");
        self.line("logic [HANDLE_W-1:0] _fl_mem  [0:DEPTH-1];");
        self.line("logic [CNT_W-1:0]    _fl_rdp;");
        self.line("logic [CNT_W-1:0]    _fl_wrp;");
        self.line("logic [CNT_W-1:0]    _fl_cnt;");
        // The pointers wrap at DEPTH, not at the next power of two, so a
        // non-power-of-two DEPTH never indexes past the end of `_fl_mem`.
        self.line("logic [CNT_W-1:0]    _fl_rdp_nxt;");
        self.line("logic [CNT_W-1:0]    _fl_wrp_nxt;");
        self.line("assign _fl_rdp_nxt = (_fl_rdp[HANDLE_W-1:0] == HANDLE_W'(DEPTH - 1)) ? '0 : _fl_rdp + 1'b1;");
        self.line("assign _fl_wrp_nxt = (_fl_wrp[HANDLE_W-1:0] == HANDLE_W'(DEPTH - 1)) ? '0 : _fl_wrp + 1'b1;");
        self.line("");

        // ── Payload and link RAMs ─────────────────────────────────────────────
        self.line("// Payload and link RAMs");
        self.line("DATA                 _data_mem [0:DEPTH-1];");
        self.line("logic [HANDLE_W-1:0] _next_mem [0:DEPTH-1];");
        if is_doubly {
            self.line("logic [HANDLE_W-1:0] _prev_mem [0:DEPTH-1];");
        }
        self.line("");

        // ── Head / tail / length registers ───────────────────────────────────
        self.line("// Head / tail registers");
        if multi_head {
            self.line("logic [HANDLE_W-1:0] _head_r [NUM_HEADS];");
            if keeps_tail {
                self.line("logic [HANDLE_W-1:0] _tail_r [NUM_HEADS];");
            }
            // Internal per-head occupancy counter — used for "this head
            // is empty" detection (insert vs. append branch, delete
            // req_ready gating). Always emitted in multi-head mode;
            // not user-visible.
            self.line("logic [CNT_W-1:0]    _length_r [NUM_HEADS];");
        } else {
            self.line("logic [HANDLE_W-1:0] _head_r;");
            if keeps_tail {
                self.line("logic [HANDLE_W-1:0] _tail_r;");
            }
            if list_len {
                self.line("logic [CNT_W-1:0]    _len_r;");
            }
        }
        self.line("");

        // ── Per-op controller registers ───────────────────────────────────────
        for op in all_ops {
            let on = &op.name.name;
            // Every op gets a busy flag (for latency > 1) and resp_valid pipeline
            self.line(&format!("// {on} controller registers"));
            if op.latency > 1 {
                self.line(&format!("logic _ctrl_{on}_busy;"));
            }
            // resp_valid output register
            let has_resp_valid = op.ports.iter().any(|p| p.name.name == "resp_valid");
            if has_resp_valid {
                self.line(&format!("logic _ctrl_{on}_resp_v;"));
            }
            // latch any output data ports
            for p in op.ports.iter().filter(|p| {
                p.direction == Direction::Out
                    && p.name.name != "req_ready"
                    && p.name.name != "resp_valid"
            }) {
                let ty = self.emit_ll_port_type(&p.ty);
                self.line(&format!("{ty} _ctrl_{on}_{};", p.name.name));
            }
            // Op-specific internal temporaries
            match on.as_str() {
                "delete_head" if op.latency > 1 => {
                    self.line(&format!("logic [HANDLE_W-1:0] _ctrl_{on}_slot;"));
                }
                "delete" => {
                    self.line(&format!("logic [HANDLE_W-1:0] _ctrl_{on}_slot;"));
                    if !is_doubly {
                        // The node the walk from the head has reached.
                        self.line(&format!("logic [HANDLE_W-1:0] _ctrl_{on}_cur;"));
                    }
                }
                "insert_tail" | "insert_head"
                    if op.latency > 1 && !queue_pair && !multi_queue && !stack_pair =>
                {
                    self.line(&format!("logic _ctrl_{on}_was_empty;"));
                }
                "insert_after" => {
                    self.line(&format!("logic [HANDLE_W-1:0] _ctrl_{on}_after_handle;"));
                }
                _ => {}
            }
            // Multi-head: latch the requested head idx at accept cycle so
            // the busy cycle can reuse it without re-reading the live port.
            if multi_head && head_addressed_op(on) && op.latency > 1 {
                self.line(&format!("logic [HEAD_IDX_W-1:0] _ctrl_{on}_head_idx;"));
            }
            self.line("");
        }

        // ── Status assigns ────────────────────────────────────────────────────
        self.line("// Status outputs");
        // empty: free list count == DEPTH (all slots available = list is empty)
        if status_ports.iter().any(|p| p.name.name == "empty") {
            if list_len {
                self.line("assign empty  = (_len_r == '0);");
            } else {
                self.line("assign empty  = (_fl_cnt == CNT_W'(DEPTH));");
            }
        }
        // full: free list count == 0 (no slots available = list is full)
        if status_ports.iter().any(|p| p.name.name == "full") {
            self.line("assign full   = (_fl_cnt == '0);");
        }
        // length: occupied slots = DEPTH - free count
        if status_ports.iter().any(|p| p.name.name == "length") {
            if list_len {
                self.line("assign length = _len_r;");
            } else {
                self.line("assign length = CNT_W'(DEPTH) - _fl_cnt;");
            }
        }

        // req_ready assigns (combinational: not busy and not full/empty as applicable)
        self.line("");
        self.line("// req_ready: combinational");
        if serial {
            let busy: Vec<String> = all_ops
                .iter()
                .filter(|op| changes_state(&op.name.name) && op.latency > 1)
                .map(|op| format!("_ctrl_{}_busy", op.name.name))
                .collect();
            self.line("// One state-changing op at a time; the op declared first wins a tie.");
            self.line("logic _ll_idle;");
            if busy.is_empty() {
                self.line("assign _ll_idle = 1'b1;");
            } else {
                self.line(&format!("assign _ll_idle = !({});", busy.join(" || ")));
            }
        }
        let mut earlier: Vec<String> = Vec::new();
        for op in all_ops {
            let on = &op.name.name;
            let is_head_addr = head_addressed_op(on);
            let has_ready = op.ports.iter().any(|p| p.name.name == "req_ready");
            if has_ready || (serial && changes_state(on)) {
                let guard = if serial {
                    String::new()
                } else if op.latency > 1 {
                    format!("!_ctrl_{on}_busy && ")
                } else {
                    String::new()
                };
                // Multi-head delete: gate on "this head has entries"
                // rather than "pool has any entries". Insert ops still
                // gate on the shared free list (full pool = stall).
                let cond = match on.as_str() {
                    "alloc" | "insert_head" | "insert_tail" => {
                        format!("{guard}!(_fl_cnt == '0)")
                    }
                    // A slot to take, and a node to insert after.
                    "insert_after" => {
                        let some = if multi_head {
                            format!("(_length_r[{on}_req_head_idx] != '0)")
                        } else if list_len {
                            "(_len_r != '0)".to_string()
                        } else {
                            "!(_fl_cnt == CNT_W'(DEPTH))".to_string()
                        };
                        format!("{guard}!(_fl_cnt == '0) && {some}")
                    }
                    "free" => {
                        format!("{guard}!(_fl_cnt == CNT_W'(DEPTH))")
                    }
                    "delete_head" | "delete" if multi_head && is_head_addr => {
                        format!("{guard}(_length_r[{on}_req_head_idx] != '0)")
                    }
                    "delete_head" | "delete" if list_len => {
                        format!("{guard}(_len_r != '0)")
                    }
                    "delete_head" | "delete" => {
                        format!("{guard}!(_fl_cnt == CNT_W'(DEPTH))")
                    }
                    _ => format!("{guard}1'b1"),
                };
                if serial && changes_state(on) {
                    // `_ll_rdy_<op>`: the op may be accepted in this cycle.
                    // `_ll_go_<op>`: it is.
                    let wins = if earlier.is_empty() {
                        String::new()
                    } else {
                        format!(" && !({})", earlier.join(" || "))
                    };
                    self.line(&format!("logic _ll_rdy_{on}, _ll_go_{on};"));
                    self.line(&format!("assign _ll_rdy_{on} = _ll_idle{wins} && {cond};"));
                    if op.ports.iter().any(|p| p.name.name == "req_valid") {
                        self.line(&format!(
                            "assign _ll_go_{on} = {on}_req_valid && _ll_rdy_{on};"
                        ));
                    } else {
                        self.line(&format!("assign _ll_go_{on} = _ll_rdy_{on};"));
                    }
                    earlier.push(format!("_ll_go_{on}"));
                    if has_ready {
                        self.line(&format!("assign {on}_req_ready = _ll_rdy_{on};"));
                    }
                } else {
                    self.line(&format!("assign {on}_req_ready = {cond};"));
                }
            }
            // wire resp_valid output from register
            if op.ports.iter().any(|p| p.name.name == "resp_valid") {
                self.line(&format!("assign {on}_resp_valid = _ctrl_{on}_resp_v;"));
            }
            // wire other output data ports
            for p in op.ports.iter().filter(|p| {
                p.direction == Direction::Out
                    && p.name.name != "req_ready"
                    && p.name.name != "resp_valid"
            }) {
                self.line(&format!(
                    "assign {}_{} = _ctrl_{on}_{};",
                    on, p.name.name, p.name.name
                ));
            }
        }
        self.line("");

        // ── Reset + free-list init + op controllers ───────────────────────────
        // Honor the reset port's kind and polarity, matching fifo/module/pipe_reg
        // codegen. A `Reset<Async, Low>` port needs `posedge clk or negedge rst`
        // in the sensitivity list and `if ((!rst))` as the guard; hard-coding
        // `posedge clk` + `if (rst)` inverts an active-low reset (the free-list
        // is re-initialized every normal cycle and never on the real reset) and
        // drops the async edge. See arch-com #1043 for the same fix in pipe_reg.
        let (rst_sig, rst_is_async, rst_is_low) = Self::extract_reset_info(&l.ports);
        let ff_sens = Self::ff_sensitivity(clk_name, &rst_sig, rst_is_async, rst_is_low);
        let rst_cond = Self::rst_condition(&rst_sig, rst_is_low);
        if queue_pair {
            // `_fl_cnt` counts an insert from its accept cycle, one cycle
            // before the node is linked. With an insert busy, the chain is
            // empty when one slot is taken, or two when the busy delete
            // removes the only linked node in this cycle.
            self.line("logic _ll_ins_take, _ll_del_give, _ll_ins_first;");
            self.line("logic [HANDLE_W-1:0] _ll_head;");
            self.line("assign _ll_ins_take = !_ctrl_insert_tail_busy && insert_tail_req_valid && !(_fl_cnt == '0);");
            self.line("assign _ll_del_give = _ctrl_delete_head_busy;");
            self.line("assign _ll_ins_first = (_fl_cnt == CNT_W'(DEPTH - 1)) || (_ll_del_give && _fl_cnt == CNT_W'(DEPTH - 2));");
            // A delete accepted while the first node is being linked reads it directly.
            self.line("assign _ll_head = (_ctrl_insert_tail_busy && _fl_cnt == CNT_W'(DEPTH - 1)) ? _ctrl_insert_tail_resp_handle : _head_r;");
            self.line("");
        }
        if stack_pair {
            // A delete accepted while an insert links its node takes that
            // node: the insert was accepted first.
            self.line("logic _ll_ins_take, _ll_del_give;");
            self.line("logic [HANDLE_W-1:0] _ll_head;");
            self.line("assign _ll_ins_take = !_ctrl_insert_head_busy && insert_head_req_valid && !(_fl_cnt == '0);");
            self.line("assign _ll_del_give = _ctrl_delete_head_busy;");
            self.line("assign _ll_head = _ctrl_insert_head_busy ? _ctrl_insert_head_resp_handle : _head_r;");
            if keeps_tail {
                // As for the queue: no node is linked below the new one.
                self.line("logic _ll_ins_first;");
                self.line("assign _ll_ins_first = (_fl_cnt == CNT_W'(DEPTH - 1)) || (_ll_del_give && _fl_cnt == CNT_W'(DEPTH - 2));");
            }
            self.line("");
        }
        if multi_queue {
            // `_length_r` counts linked nodes, so the list is empty when an
            // insert links onto a count of zero, or onto a count of one whose
            // node a delete on the same head removes in this cycle.
            let ins = "_ctrl_insert_tail_head_idx";
            self.line("logic _ll_ins_take, _ll_del_give, _ll_same, _ll_ins_first;");
            self.line("assign _ll_ins_take = !_ctrl_insert_tail_busy && insert_tail_req_valid && !(_fl_cnt == '0);");
            self.line("assign _ll_del_give = _ctrl_delete_head_busy;");
            self.line(&format!("assign _ll_same = _ctrl_insert_tail_busy && _ctrl_delete_head_busy && ({ins} == _ctrl_delete_head_head_idx);"));
            self.line(&format!("assign _ll_ins_first = (_length_r[{ins}] == '0) || (_ll_same && _length_r[{ins}] == CNT_W'(1));"));
            self.line("");
        }
        if serial && all_ops.iter().any(|op| op.name.name == "delete") {
            // `delete` by handle. The node is the head or the tail when its
            // handle is in that register: the links of those two nodes that
            // point off the chain are never written, so they prove nothing.
            let (head, tail) = if multi_head {
                (
                    "_head_r[_ctrl_delete_head_idx]",
                    "_tail_r[_ctrl_delete_head_idx]",
                )
            } else {
                ("_head_r", "_tail_r")
            };
            self.line("logic _ll_del_at_head, _ll_del_at_tail, _ll_del_hit;");
            self.line(&format!(
                "assign _ll_del_at_head = (_ctrl_delete_slot == {head});"
            ));
            self.line(&format!(
                "assign _ll_del_at_tail = (_ctrl_delete_slot == {tail});"
            ));
            if is_doubly {
                self.line("assign _ll_del_hit = _ctrl_delete_busy;");
            } else {
                // A singly linked node has no way back, so the controller
                // walks from the head, one node a cycle, to the node before
                // it. Reaching the tail first means the handle is not on
                // this chain: nothing is removed.
                self.line("logic _ll_del_end, _ll_del_miss;");
                self.line(&format!(
                    "assign _ll_del_end  = (_ctrl_delete_cur == {tail});"
                ));
                self.line("assign _ll_del_hit  = _ctrl_delete_busy && (_ll_del_at_head || (!_ll_del_end && _next_mem[_ctrl_delete_cur] == _ctrl_delete_slot));");
                self.line(
                    "assign _ll_del_miss = _ctrl_delete_busy && !_ll_del_at_head && _ll_del_end;",
                );
            }
            self.line("");
        }
        if list_len {
            // One update for the node count: an insert counts from the cycle
            // it is accepted and a delete from the cycle it finishes, the
            // same cycles in which they move the free count.
            let mut terms = String::from("_len_r");
            for op in all_ops {
                let on = &op.name.name;
                match on.as_str() {
                    "insert_head" | "insert_tail" | "insert_after" => {
                        terms.push_str(&format!(" + CNT_W'(_ll_go_{on})"));
                    }
                    "delete_head" if op.latency > 1 => {
                        terms.push_str(&format!(" - CNT_W'(_ctrl_{on}_busy)"));
                    }
                    "delete_head" => {
                        terms.push_str(&format!(" - CNT_W'(_ll_go_{on})"));
                    }
                    "delete" => {
                        terms.push_str(" - CNT_W'(_ll_del_hit)");
                    }
                    _ => {}
                }
            }
            self.line("logic [CNT_W-1:0] _ll_len_nxt;");
            self.line(&format!("assign _ll_len_nxt = {terms};"));
            self.line("");
        }
        self.line(&format!("integer _ll_i;"));
        self.line(&format!("always_ff @({ff_sens}) begin"));
        self.indent += 1;
        self.line(&format!("if ({rst_cond}) begin"));
        self.indent += 1;
        self.line("for (_ll_i = 0; _ll_i < DEPTH; _ll_i++)");
        self.indent += 1;
        self.line("_fl_mem[_ll_i] <= HANDLE_W'(_ll_i);");
        self.indent -= 1;
        self.line("_fl_rdp <= '0;");
        self.line("_fl_wrp <= '0;");
        self.line("_fl_cnt <= CNT_W'(DEPTH);");
        if multi_head {
            self.line("for (_ll_i = 0; _ll_i < NUM_HEADS; _ll_i++) begin");
            self.indent += 1;
            self.line("_head_r[_ll_i] <= '0;");
            if keeps_tail {
                self.line("_tail_r[_ll_i] <= '0;");
            }
            self.line("_length_r[_ll_i] <= '0;");
            self.indent -= 1;
            self.line("end");
        } else {
            self.line("_head_r <= '0;");
            if keeps_tail {
                self.line("_tail_r <= '0;");
            }
            if list_len {
                self.line("_len_r <= '0;");
            }
        }
        for op in all_ops {
            let on = &op.name.name;
            if op.latency > 1 {
                self.line(&format!("_ctrl_{on}_busy <= 1'b0;"));
            }
            if op.ports.iter().any(|p| p.name.name == "resp_valid") {
                self.line(&format!("_ctrl_{on}_resp_v <= 1'b0;"));
            }
        }
        self.indent -= 1;
        self.line("end else begin");
        self.indent += 1;

        // Clear resp_valid by default each cycle (pulse behaviour)
        for op in all_ops {
            if op.ports.iter().any(|p| p.name.name == "resp_valid") {
                self.line(&format!("_ctrl_{}_resp_v <= 1'b0;", op.name.name));
            }
        }
        self.line("");

        // Per-op logic
        for op in all_ops {
            self.emit_ll_op_controller(
                op,
                keeps_tail,
                is_doubly,
                is_circular,
                num_heads,
                queue_pair,
                multi_queue,
                stack_pair,
                list_len,
                serial,
            );
        }
        if list_len {
            self.line("_len_r <= _ll_len_nxt;");
        }
        if multi_queue {
            // After both controllers, one write per register. A first node
            // sets its head in place of a delete's advance on the same head,
            // and a link and a finish on one head leave its count unchanged.
            let (ins, del) = ("_ctrl_insert_tail_head_idx", "_ctrl_delete_head_head_idx");
            self.line(&format!("if (_ll_del_give && !(_ll_same && _ll_ins_first)) _head_r[{del}] <= _next_mem[_ctrl_delete_head_slot];"));
            self.line(&format!("if (_ctrl_insert_tail_busy && _ll_ins_first) _head_r[{ins}] <= _ctrl_insert_tail_resp_handle;"));
            self.line(&format!("if (_ctrl_insert_tail_busy && !_ll_same) _length_r[{ins}] <= _length_r[{ins}] + 1'b1;"));
            self.line(&format!(
                "if (_ll_del_give && !_ll_same) _length_r[{del}] <= _length_r[{del}] - 1'b1;"
            ));
            self.line("_fl_cnt <= _fl_cnt - CNT_W'(_ll_ins_take) + CNT_W'(_ll_del_give);");
        }
        if stack_pair {
            // After both controllers, one write per register. A new node
            // becomes the head even when a delete finishes in the same cycle.
            self.line("if (_ctrl_insert_head_busy) _head_r <= _ctrl_insert_head_resp_handle;");
            self.line("else if (_ll_del_give) _head_r <= _next_mem[_ctrl_delete_head_slot];");
            self.line("_fl_cnt <= _fl_cnt - CNT_W'(_ll_ins_take) + CNT_W'(_ll_del_give);");
        }
        if queue_pair {
            // After both controllers: the first node wins over the head
            // advance, and one update carries both changes to the free count.
            self.line("if (_ctrl_insert_tail_busy && _ll_ins_first) _head_r <= _ctrl_insert_tail_resp_handle;");
            self.line("_fl_cnt <= _fl_cnt - CNT_W'(_ll_ins_take) + CNT_W'(_ll_del_give);");
        }

        self.indent -= 1;
        self.line("end"); // else
        self.indent -= 1;
        self.line("end"); // always_ff
        self.line("");

        // A NUM_HEADS that is not a power of two leaves `req_head_idx` values
        // that name no head. Indexing the head registers with one is out of
        // bounds, so each per-head op gets the bounds assertion a `Vec` index
        // gets. `arch sim` aborts on the same request. The test is on the
        // parameter, not its default, so an instance override is covered.
        if multi_head {
            let rst_active = Codegen::rst_active_from_ports(&l.ports);
            let disable = rst_active
                .map(|r| format!(" disable iff ({r})"))
                .unwrap_or_default();
            self.sva_region_begin();
            self.line("if ((NUM_HEADS & (NUM_HEADS - 1)) != 0) begin : _auto_bound_head");
            self.indent += 1;
            for op in all_ops {
                let on = &op.name.name;
                if !head_addressed_op(on) {
                    continue;
                }
                self.line(&format!(
                    "{on}: assert property (@(posedge {clk_name}){disable} {on}_req_valid |-> ({on}_req_head_idx) < (NUM_HEADS))"
                ));
                self.line(&format!(
                    "  else $fatal(1, \"BOUNDS VIOLATION: {n}._auto_bound_head.{on}\");"
                ));
            }
            self.indent -= 1;
            self.line("end");
            self.sva_region_end();
            self.line("");
        }

        // A singly linked `delete` whose handle is not on the chain removes
        // nothing. It is an error of the caller, reported like an index out
        // of bounds; `arch sim` aborts on the same request.
        if serial && !is_doubly && all_ops.iter().any(|op| op.name.name == "delete") {
            let rst_active = Codegen::rst_active_from_ports(&l.ports);
            let disable = rst_active
                .map(|r| format!(" disable iff ({r})"))
                .unwrap_or_default();
            self.sva_region_begin();
            self.line(&format!(
                "_auto_bound_delete: assert property (@(posedge {clk_name}){disable} !_ll_del_miss)"
            ));
            self.line(&format!(
                "  else $fatal(1, \"BOUNDS VIOLATION: {n}._auto_bound_delete\");"
            ));
            self.sva_region_end();
            self.line("");
        }

        // `insert_after` and a doubly linked `delete` act on the handle they
        // are given without a way to tell whether it is a node of the chain.
        // Which slot is on which chain is recorded here for checking only,
        // outside synthesis: a request with a handle that is not on its chain
        // fails an assertion, and `arch sim` aborts on it.
        let checked: Vec<&str> = all_ops
            .iter()
            .map(|op| op.name.name.as_str())
            .filter(|on| *on == "insert_after" || (*on == "delete" && is_doubly))
            .collect();
        if serial && !checked.is_empty() {
            let rst_active = Codegen::rst_active_from_ports(&l.ports);
            let disable = rst_active
                .map(|r| format!(" disable iff ({r})"))
                .unwrap_or_default();
            self.sva_region_begin();
            self.line("logic _ll_chk_on [0:DEPTH-1];");
            if multi_head {
                self.line("logic [HEAD_IDX_W-1:0] _ll_chk_head [0:DEPTH-1];");
            }
            self.line(&format!("always_ff @({ff_sens}) begin"));
            self.indent += 1;
            self.line(&format!("if ({rst_cond}) begin"));
            self.indent += 1;
            self.line("for (int i = 0; i < DEPTH; i++) _ll_chk_on[i] <= 1'b0;");
            self.indent -= 1;
            self.line("end else begin");
            self.indent += 1;
            for op in all_ops {
                let on = op.name.name.as_str();
                let slot = "_fl_mem[_fl_rdp[HANDLE_W-1:0]]";
                match on {
                    "insert_head" | "insert_tail" | "insert_after" => {
                        if multi_head {
                            self.line(&format!("if (_ll_go_{on}) begin"));
                            self.indent += 1;
                            self.line(&format!("_ll_chk_on[{slot}] <= 1'b1;"));
                            self.line(&format!("_ll_chk_head[{slot}] <= {on}_req_head_idx;"));
                            self.indent -= 1;
                            self.line("end");
                        } else {
                            self.line(&format!("if (_ll_go_{on}) _ll_chk_on[{slot}] <= 1'b1;"));
                        }
                    }
                    "delete_head" => {
                        let head = if multi_head {
                            format!("_head_r[{on}_req_head_idx]")
                        } else {
                            "_head_r".to_string()
                        };
                        self.line(&format!("if (_ll_go_{on}) _ll_chk_on[{head}] <= 1'b0;"));
                    }
                    // A slot returned with `free` is no node either.
                    "delete" | "free" => {
                        self.line(&format!(
                            "if (_ll_go_{on}) _ll_chk_on[{on}_req_handle] <= 1'b0;"
                        ));
                    }
                    _ => {}
                }
            }
            self.indent -= 1;
            self.line("end");
            self.indent -= 1;
            self.line("end");
            for on in &checked {
                let same = if multi_head {
                    format!(" && _ll_chk_head[{on}_req_handle] == {on}_req_head_idx")
                } else {
                    String::new()
                };
                self.line(&format!(
                    "_auto_bound_{on}: assert property (@(posedge {clk_name}){disable} _ll_go_{on} |-> _ll_chk_on[{on}_req_handle]{same})"
                ));
                self.line(&format!(
                    "  else $fatal(1, \"BOUNDS VIOLATION: {n}._auto_bound_{on}\");"
                ));
            }
            self.sva_region_end();
            self.line("");
        }

        if !l.asserts.is_empty() {
            let clk = l
                .ports
                .iter()
                .find(|p| matches!(&p.ty, TypeExpr::Clock(_)))
                .map(|p| p.name.name.clone())
                .unwrap_or_else(|| "clk".to_string());
            self.line("");
            let asserts = l.asserts.clone();
            let lname = l.name.name.clone();
            let rst_active = Codegen::rst_active_from_ports(&l.ports);
            self.emit_asserts_for_construct(&asserts, &lname, &clk, rst_active.as_deref());
        }

        self.indent -= 1;
        self.line("endmodule");
        self.line("");
    }

    /// Emit SV type string for a linklist port — DATA named type → "DATA".
    fn emit_ll_port_type(&self, ty: &crate::ast::TypeExpr) -> String {
        match ty {
            crate::ast::TypeExpr::Named(id) if id.name == "DATA" => "DATA".to_string(),
            crate::ast::TypeExpr::Bool => "logic".to_string(),
            other => self.emit_port_type_str(other),
        }
    }

    /// Emit the always_ff body for one declared op.
    fn emit_ll_op_controller(
        &mut self,
        op: &crate::ast::OpDecl,
        track_tail: bool,
        is_doubly: bool,
        _is_circular: bool,
        num_heads: u32,
        queue_pair: bool,
        multi_queue: bool,
        stack_pair: bool,
        list_len: bool,
        serial: bool,
    ) {
        // Both queue shapes write the free count once, after the controllers.
        let one_count = queue_pair || multi_queue || stack_pair;
        // "No node is linked": the pool is untouched, or with `_len_r` the
        // chain itself is empty whatever `alloc` has taken.
        let chain_empty = if list_len {
            "(_len_r == '0)"
        } else {
            "(_fl_cnt == CNT_W'(DEPTH))"
        };
        let on = &op.name.name;
        let has_req_valid = op.ports.iter().any(|p| p.name.name == "req_valid");
        let has_resp_valid = op.ports.iter().any(|p| p.name.name == "resp_valid");
        let has_req_handle = op.ports.iter().any(|p| p.name.name == "req_handle");
        let has_req_data = op.ports.iter().any(|p| p.name.name == "req_data");
        let multi_head = num_heads > 1;
        let is_head_addr = matches!(
            on.as_str(),
            "insert_head" | "insert_tail" | "insert_after" | "delete_head" | "delete"
        );
        // Head-register access expressions.
        // - `_accept` variant is used in the accept cycle (latency==1 or
        //   the first branch of a latency>1 op). Reads the live
        //   `req_head_idx` port directly.
        // - `_busy` variant is used in subsequent busy cycles. Reads the
        //   latched `_ctrl_<op>_head_idx`.
        // For single-head lists both resolve to bare `_head_r` / `_tail_r`
        // so the emitted SV stays byte-identical with the pre-multi-head
        // compiler.
        let head_r_accept = if multi_head && is_head_addr {
            format!("_head_r[{on}_req_head_idx]")
        } else {
            "_head_r".to_string()
        };
        let head_r_busy = if multi_head && is_head_addr {
            format!("_head_r[_ctrl_{on}_head_idx]")
        } else {
            "_head_r".to_string()
        };
        // The accept-cycle forms are for the one-cycle ops.
        let tail_r_accept = if multi_head && is_head_addr {
            format!("_tail_r[{on}_req_head_idx]")
        } else {
            "_tail_r".to_string()
        };
        let empty_accept = if multi_head && is_head_addr {
            format!("(_length_r[{on}_req_head_idx] == '0)")
        } else {
            chain_empty.to_string()
        };
        let tail_r_busy = if multi_head && is_head_addr {
            format!("_tail_r[_ctrl_{on}_head_idx]")
        } else {
            "_tail_r".to_string()
        };

        self.line(&format!(
            "// ── {on} ─────────────────────────────────────────"
        ));

        match on.as_str() {
            "alloc" => {
                // Latency-1: dequeue one slot from free list
                let guard = if serial {
                    format!("_ll_go_{on}")
                } else if has_req_valid {
                    format!("{on}_req_valid && !(_fl_cnt == '0)")
                } else {
                    "1'b1".into()
                };
                self.line(&format!("if ({guard}) begin"));
                self.indent += 1;
                self.line("_fl_rdp <= _fl_rdp_nxt;");
                self.line("_fl_cnt <= _fl_cnt - 1'b1;");
                if has_resp_valid {
                    self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                    self.line(&format!(
                        "_ctrl_{on}_resp_handle <= _fl_mem[_fl_rdp[HANDLE_W-1:0]];"
                    ));
                }
                self.indent -= 1;
                self.line("end");
            }
            "free" => {
                // Latency-1: enqueue slot back onto free list
                let guard = if serial {
                    format!("_ll_go_{on}")
                } else if has_req_valid {
                    format!("{on}_req_valid")
                } else {
                    "1'b1".into()
                };
                self.line(&format!("if ({guard}) begin"));
                self.indent += 1;
                if has_req_handle {
                    self.line(&format!(
                        "_fl_mem[_fl_wrp[HANDLE_W-1:0]] <= {on}_req_handle;"
                    ));
                }
                self.line("_fl_wrp <= _fl_wrp_nxt;");
                self.line("_fl_cnt <= _fl_cnt + 1'b1;");
                self.indent -= 1;
                self.line("end");
            }
            "insert_head" => {
                // Latency-2: alloc slot, write data, update head
                if op.latency >= 2 {
                    let guard = if serial {
                        format!("_ll_go_{on}")
                    } else {
                        format!("!_ctrl_{on}_busy && {on}_req_valid && !(_fl_cnt == '0)")
                    };
                    self.line(&format!("if ({guard}) begin"));
                    self.indent += 1;
                    let slot = format!("_fl_mem[_fl_rdp[HANDLE_W-1:0]]");
                    self.line(&format!("_ctrl_{on}_resp_handle <= {slot};"));
                    if has_req_data {
                        self.line(&format!("_data_mem[{slot}] <= {on}_req_data;"));
                    }
                    self.line("_fl_rdp <= _fl_rdp_nxt;");
                    if !stack_pair {
                        self.line("_fl_cnt <= _fl_cnt - 1'b1;");
                    }
                    // Empty check: single-head uses pool occupancy; multi-head
                    // uses the per-head length counter so chains from other
                    // heads don't mask this head's emptiness.
                    if stack_pair {
                        // Decided when the node links.
                    } else if multi_head {
                        self.line(&format!(
                            "_ctrl_{on}_was_empty <= (_length_r[{on}_req_head_idx] == '0);"
                        ));
                        self.line(&format!("_ctrl_{on}_head_idx  <= {on}_req_head_idx;"));
                    } else {
                        self.line(&format!("_ctrl_{on}_was_empty <= {chain_empty};"));
                    }
                    self.line(&format!("_ctrl_{on}_busy <= 1'b1;"));
                    self.indent -= 1;
                    self.line(&format!("end else if (_ctrl_{on}_busy) begin"));
                    self.indent += 1;
                    if stack_pair {
                        // A delete finishing in this cycle removes the head,
                        // so the new node links to the node below it.
                        self.line(&format!(
                            "_next_mem[_ctrl_{on}_resp_handle] <= _ll_del_give ? _next_mem[_ctrl_delete_head_slot] : _head_r;"
                        ));
                    } else {
                        self.line(&format!(
                            "_next_mem[_ctrl_{on}_resp_handle] <= {head_r_busy};"
                        ));
                    }
                    if is_doubly {
                        // old head.prev = new node. An empty chain has no
                        // old head: its register holds a slot that may by
                        // now be a node of another chain.
                        self.line(&format!(
                            "if (!_ctrl_{on}_was_empty) _prev_mem[{head_r_busy}] <= _ctrl_{on}_resp_handle;"
                        ));
                    }
                    if !stack_pair {
                        self.line(&format!("{head_r_busy} <= _ctrl_{on}_resp_handle;"));
                    }
                    if track_tail {
                        let first = if stack_pair {
                            "_ll_ins_first".to_string()
                        } else {
                            format!("_ctrl_{on}_was_empty")
                        };
                        self.line(&format!(
                            "if ({first}) {tail_r_busy} <= _ctrl_{on}_resp_handle;"
                        ));
                    }
                    if multi_head {
                        self.line(&format!("_length_r[_ctrl_{on}_head_idx] <= _length_r[_ctrl_{on}_head_idx] + 1'b1;"));
                    }
                    if has_resp_valid {
                        self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                    }
                    self.line(&format!("_ctrl_{on}_busy <= 1'b0;"));
                    self.indent -= 1;
                    self.line("end");
                } else {
                    // One cycle: every write lands at the accept edge.
                    let slot = "_fl_mem[_fl_rdp[HANDLE_W-1:0]]";
                    self.line(&format!("if (_ll_go_{on}) begin"));
                    self.indent += 1;
                    self.line(&format!("_ctrl_{on}_resp_handle <= {slot};"));
                    if has_req_data {
                        self.line(&format!("_data_mem[{slot}] <= {on}_req_data;"));
                    }
                    self.line(&format!("_next_mem[{slot}] <= {head_r_accept};"));
                    if is_doubly {
                        self.line(&format!(
                            "if (!{empty_accept}) _prev_mem[{head_r_accept}] <= {slot};"
                        ));
                    }
                    self.line(&format!("{head_r_accept} <= {slot};"));
                    if track_tail {
                        self.line(&format!("if ({empty_accept}) {tail_r_accept} <= {slot};"));
                    }
                    self.line("_fl_rdp <= _fl_rdp_nxt;");
                    self.line("_fl_cnt <= _fl_cnt - 1'b1;");
                    if multi_head {
                        self.line(&format!(
                            "_length_r[{on}_req_head_idx] <= _length_r[{on}_req_head_idx] + 1'b1;"
                        ));
                    }
                    if has_resp_valid {
                        self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                    }
                    self.indent -= 1;
                    self.line("end");
                }
            }
            "insert_tail" if op.latency < 2 => {
                // One cycle: every write lands at the accept edge.
                let slot = "_fl_mem[_fl_rdp[HANDLE_W-1:0]]";
                self.line(&format!("if (_ll_go_{on}) begin"));
                self.indent += 1;
                self.line(&format!("_ctrl_{on}_resp_handle <= {slot};"));
                if has_req_data {
                    self.line(&format!("_data_mem[{slot}] <= {on}_req_data;"));
                }
                self.line(&format!(
                    "if (!{empty_accept}) _next_mem[{tail_r_accept}] <= {slot};"
                ));
                if is_doubly {
                    self.line(&format!("_prev_mem[{slot}] <= {tail_r_accept};"));
                }
                self.line(&format!("{tail_r_accept} <= {slot};"));
                self.line(&format!("if ({empty_accept}) {head_r_accept} <= {slot};"));
                self.line("_fl_rdp <= _fl_rdp_nxt;");
                self.line("_fl_cnt <= _fl_cnt - 1'b1;");
                if multi_head {
                    self.line(&format!(
                        "_length_r[{on}_req_head_idx] <= _length_r[{on}_req_head_idx] + 1'b1;"
                    ));
                }
                if has_resp_valid {
                    self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                }
                self.indent -= 1;
                self.line("end");
            }
            "delete_head" if op.latency < 2 => {
                // One cycle: the head moves and its slot is freed at the
                // accept edge.
                self.line(&format!("if (_ll_go_{on}) begin"));
                self.indent += 1;
                self.line(&format!(
                    "_ctrl_{on}_resp_data <= _data_mem[{head_r_accept}];"
                ));
                self.line(&format!(
                    "_fl_mem[_fl_wrp[HANDLE_W-1:0]] <= {head_r_accept};"
                ));
                self.line("_fl_wrp <= _fl_wrp_nxt;");
                self.line("_fl_cnt <= _fl_cnt + 1'b1;");
                self.line(&format!("{head_r_accept} <= _next_mem[{head_r_accept}];"));
                if multi_head {
                    self.line(&format!(
                        "_length_r[{on}_req_head_idx] <= _length_r[{on}_req_head_idx] - 1'b1;"
                    ));
                }
                if has_resp_valid {
                    self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                }
                self.indent -= 1;
                self.line("end");
            }
            "insert_tail" => {
                // Latency-2: alloc, write data, patch tail's next, update tail
                let guard = if serial {
                    format!("_ll_go_{on}")
                } else {
                    format!("!_ctrl_{on}_busy && {on}_req_valid && !(_fl_cnt == '0)")
                };
                self.line(&format!("if ({guard}) begin"));
                self.indent += 1;
                let slot = "_fl_mem[_fl_rdp[HANDLE_W-1:0]]";
                self.line(&format!("_ctrl_{on}_resp_handle <= {slot};"));
                if has_req_data {
                    self.line(&format!("_data_mem[{slot}] <= {on}_req_data;"));
                }
                self.line("_fl_rdp <= _fl_rdp_nxt;");
                if !one_count {
                    self.line("_fl_cnt <= _fl_cnt - 1'b1;");
                }
                // Empty check: single-head uses pool occupancy; multi-head
                // uses the per-head length counter so chains from other
                // heads don't mask this head's emptiness.
                if multi_head {
                    if !multi_queue {
                        self.line(&format!(
                            "_ctrl_{on}_was_empty <= (_length_r[{on}_req_head_idx] == '0);"
                        ));
                    }
                    self.line(&format!("_ctrl_{on}_head_idx  <= {on}_req_head_idx;"));
                } else if !queue_pair {
                    self.line(&format!("_ctrl_{on}_was_empty <= {chain_empty};"));
                }
                self.line(&format!("_ctrl_{on}_busy <= 1'b1;"));
                self.indent -= 1;
                self.line(&format!("end else if (_ctrl_{on}_busy) begin"));
                self.indent += 1;
                if one_count {
                    self.line(&format!(
                        "if (!_ll_ins_first) _next_mem[{tail_r_busy}] <= _ctrl_{on}_resp_handle;"
                    ));
                    self.line(&format!("{tail_r_busy} <= _ctrl_{on}_resp_handle;"));
                } else if track_tail {
                    self.line(&format!("if (!_ctrl_{on}_was_empty) _next_mem[{tail_r_busy}] <= _ctrl_{on}_resp_handle;"));
                    if is_doubly {
                        // new node.prev = old tail
                        self.line(&format!(
                            "_prev_mem[_ctrl_{on}_resp_handle] <= {tail_r_busy};"
                        ));
                    }
                    self.line(&format!("{tail_r_busy} <= _ctrl_{on}_resp_handle;"));
                    self.line(&format!(
                        "if (_ctrl_{on}_was_empty) {head_r_busy} <= _ctrl_{on}_resp_handle;"
                    ));
                } else {
                    unreachable!("a list with `insert_tail` keeps a tail register");
                }
                if multi_head && !multi_queue {
                    self.line(&format!(
                        "_length_r[_ctrl_{on}_head_idx] <= _length_r[_ctrl_{on}_head_idx] + 1'b1;"
                    ));
                }
                if has_resp_valid {
                    self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                }
                self.line(&format!("_ctrl_{on}_busy <= 1'b0;"));
                self.indent -= 1;
                self.line("end");
            }
            "delete_head" => {
                // Latency-2: read head data, advance head, free old head slot
                let pool_gate = if multi_head {
                    format!("(_length_r[{on}_req_head_idx] != '0)")
                } else if list_len {
                    "(_len_r != '0)".to_string()
                } else {
                    "!(_fl_cnt == CNT_W'(DEPTH))".to_string()
                };
                let guard = if serial {
                    format!("_ll_go_{on}")
                } else {
                    format!("!_ctrl_{on}_busy && {on}_req_valid && {pool_gate}")
                };
                self.line(&format!("if ({guard}) begin"));
                self.indent += 1;
                let head_r_accept = if queue_pair || stack_pair {
                    "_ll_head".to_string()
                } else {
                    head_r_accept
                };
                self.line(&format!(
                    "_ctrl_delete_head_resp_data <= _data_mem[{head_r_accept}];"
                ));
                self.line(&format!("_ctrl_delete_head_slot      <= {head_r_accept};"));
                if multi_head {
                    self.line(&format!(
                        "_ctrl_{on}_head_idx          <= {on}_req_head_idx;"
                    ));
                }
                self.line(&format!("_ctrl_{on}_busy <= 1'b1;"));
                self.indent -= 1;
                self.line(&format!("end else if (_ctrl_{on}_busy) begin"));
                self.indent += 1;
                // Free the old head slot
                self.line("_fl_mem[_fl_wrp[HANDLE_W-1:0]] <= _ctrl_delete_head_slot;");
                self.line("_fl_wrp <= _fl_wrp_nxt;");
                if !one_count {
                    self.line("_fl_cnt <= _fl_cnt + 1'b1;");
                }
                // Advance head
                if !multi_queue && !stack_pair {
                    self.line(&format!(
                        "{head_r_busy} <= _next_mem[_ctrl_delete_head_slot];"
                    ));
                }
                if multi_head && !multi_queue {
                    self.line(&format!(
                        "_length_r[_ctrl_{on}_head_idx] <= _length_r[_ctrl_{on}_head_idx] - 1'b1;"
                    ));
                }
                if has_resp_valid {
                    self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                }
                self.line(&format!("_ctrl_{on}_busy <= 1'b0;"));
                self.indent -= 1;
                self.line("end");
            }
            "read_data" => {
                // Latency-1: RAM read (registered output)
                let guard = if has_req_valid {
                    format!("{on}_req_valid")
                } else {
                    "1'b1".into()
                };
                self.line(&format!("if ({guard}) begin"));
                self.indent += 1;
                if has_req_handle {
                    self.line(&format!(
                        "_ctrl_{on}_resp_data <= _data_mem[{on}_req_handle];"
                    ));
                }
                if has_resp_valid {
                    self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                }
                self.indent -= 1;
                self.line("end");
            }
            "write_data" => {
                // Latency-1: RAM write
                let guard = if has_req_valid {
                    format!("{on}_req_valid")
                } else {
                    "1'b1".into()
                };
                self.line(&format!("if ({guard}) begin"));
                self.indent += 1;
                if has_req_handle && has_req_data {
                    self.line(&format!("_data_mem[{on}_req_handle] <= {on}_req_data;"));
                }
                if has_resp_valid {
                    self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                }
                self.indent -= 1;
                self.line("end");
            }
            "next" => {
                // Latency-1: follow next pointer
                let guard = if has_req_valid {
                    format!("{on}_req_valid")
                } else {
                    "1'b1".into()
                };
                self.line(&format!("if ({guard}) begin"));
                self.indent += 1;
                if has_req_handle {
                    self.line(&format!(
                        "_ctrl_{on}_resp_handle <= _next_mem[{on}_req_handle];"
                    ));
                }
                if has_resp_valid {
                    self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                }
                self.indent -= 1;
                self.line("end");
            }
            "prev" => {
                // Latency-1: follow prev pointer (doubly only)
                let guard = if has_req_valid {
                    format!("{on}_req_valid")
                } else {
                    "1'b1".into()
                };
                self.line(&format!("if ({guard}) begin"));
                self.indent += 1;
                if has_req_handle {
                    self.line(&format!(
                        "_ctrl_{on}_resp_handle <= _prev_mem[{on}_req_handle];"
                    ));
                }
                if has_resp_valid {
                    self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                }
                self.indent -= 1;
                self.line("end");
            }
            "insert_after" => {
                // Latency-2: alloc, write data+next link; cycle 2 patches after.next (and prev ptrs)
                let guard = if serial {
                    format!("_ll_go_{on}")
                } else {
                    format!("!_ctrl_{on}_busy && {on}_req_valid && !(_fl_cnt == '0)")
                };
                self.line(&format!("if ({guard}) begin"));
                self.indent += 1;
                let slot = "_fl_mem[_fl_rdp[HANDLE_W-1:0]]";
                self.line(&format!("_ctrl_{on}_resp_handle <= {slot};"));
                if has_req_data {
                    self.line(&format!("_data_mem[{slot}] <= {on}_req_data;"));
                }
                // Latch after_handle so cycle 2 doesn't read live port
                self.line(&format!("_ctrl_{on}_after_handle <= {on}_req_handle;"));
                // new.next = after.next (the successor)
                self.line(&format!("_next_mem[{slot}] <= _next_mem[{on}_req_handle];"));
                self.line("_fl_rdp <= _fl_rdp_nxt;");
                self.line("_fl_cnt <= _fl_cnt - 1'b1;");
                if multi_head {
                    self.line(&format!("_ctrl_{on}_head_idx <= {on}_req_head_idx;"));
                }
                self.line(&format!("_ctrl_{on}_busy <= 1'b1;"));
                self.indent -= 1;
                self.line(&format!("end else if (_ctrl_{on}_busy) begin"));
                self.indent += 1;
                // after.next = new
                self.line(&format!(
                    "_next_mem[_ctrl_{on}_after_handle] <= _ctrl_{on}_resp_handle;"
                ));
                // After the tail there is no successor: the new node is the
                // tail, and its `next`, copied from the old tail, is stale.
                let at_tail = format!("_ctrl_{on}_after_handle == {tail_r_busy}");
                let not_tail = format!("_ctrl_{on}_after_handle != {tail_r_busy}");
                if is_doubly {
                    // new.prev = after
                    self.line(&format!(
                        "_prev_mem[_ctrl_{on}_resp_handle] <= _ctrl_{on}_after_handle;"
                    ));
                    // successor.prev = new  (new.next is already committed from cycle 1)
                    self.line(&format!(
                        "if ({not_tail}) _prev_mem[_next_mem[_ctrl_{on}_resp_handle]] <= _ctrl_{on}_resp_handle;"
                    ));
                }
                if track_tail {
                    self.line(&format!(
                        "if ({at_tail}) {tail_r_busy} <= _ctrl_{on}_resp_handle;"
                    ));
                }
                if multi_head {
                    self.line(&format!(
                        "_length_r[_ctrl_{on}_head_idx] <= _length_r[_ctrl_{on}_head_idx] + 1'b1;"
                    ));
                }
                if has_resp_valid {
                    self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                }
                self.line(&format!("_ctrl_{on}_busy <= 1'b0;"));
                self.indent -= 1;
                self.line("end");
            }
            "delete" => {
                // Unlink the node with the given handle, then free its slot.
                self.line(&format!("if (_ll_go_{on}) begin"));
                self.indent += 1;
                self.line(&format!("_ctrl_{on}_slot <= {on}_req_handle;"));
                if multi_head {
                    self.line(&format!("_ctrl_{on}_head_idx <= {on}_req_head_idx;"));
                }
                if !is_doubly {
                    self.line(&format!("_ctrl_{on}_cur <= {head_r_accept};"));
                }
                self.line(&format!("_ctrl_{on}_busy <= 1'b1;"));
                self.indent -= 1;
                self.line("end else if (_ll_del_hit) begin");
                self.indent += 1;
                let slot = format!("_ctrl_{on}_slot");
                if is_doubly {
                    self.line(&format!(
                        "if (_ll_del_at_head) {head_r_busy} <= _next_mem[{slot}];"
                    ));
                    self.line(&format!(
                        "else _next_mem[_prev_mem[{slot}]] <= _next_mem[{slot}];"
                    ));
                    self.line(&format!(
                        "if (_ll_del_at_tail) {tail_r_busy} <= _prev_mem[{slot}];"
                    ));
                    self.line(&format!(
                        "else _prev_mem[_next_mem[{slot}]] <= _prev_mem[{slot}];"
                    ));
                } else {
                    self.line(&format!(
                        "if (_ll_del_at_head) {head_r_busy} <= _next_mem[{slot}];"
                    ));
                    self.line("else begin");
                    self.indent += 1;
                    self.line(&format!("_next_mem[_ctrl_{on}_cur] <= _next_mem[{slot}];"));
                    self.line(&format!(
                        "if (_ll_del_at_tail) {tail_r_busy} <= _ctrl_{on}_cur;"
                    ));
                    self.indent -= 1;
                    self.line("end");
                }
                self.line(&format!("_fl_mem[_fl_wrp[HANDLE_W-1:0]] <= {slot};"));
                self.line("_fl_wrp <= _fl_wrp_nxt;");
                self.line("_fl_cnt <= _fl_cnt + 1'b1;");
                if multi_head {
                    self.line(&format!(
                        "_length_r[_ctrl_{on}_head_idx] <= _length_r[_ctrl_{on}_head_idx] - 1'b1;"
                    ));
                }
                if has_resp_valid {
                    self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                }
                self.line(&format!("_ctrl_{on}_busy <= 1'b0;"));
                self.indent -= 1;
                if !is_doubly {
                    self.line("end else if (_ll_del_miss) begin");
                    self.indent += 1;
                    if has_resp_valid {
                        self.line(&format!("_ctrl_{on}_resp_v <= 1'b1;"));
                    }
                    self.line(&format!("_ctrl_{on}_busy <= 1'b0;"));
                    self.indent -= 1;
                    self.line(&format!("end else if (_ctrl_{on}_busy) begin"));
                    self.indent += 1;
                    self.line(&format!("_ctrl_{on}_cur <= _next_mem[_ctrl_{on}_cur];"));
                    self.indent -= 1;
                }
                self.line("end");
            }
            other => {
                unreachable!(
                    "unsupported linklist op `{other}` should have been rejected by typecheck"
                );
            }
        }
        self.line("");
    }
}
