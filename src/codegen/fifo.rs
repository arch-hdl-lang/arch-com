//! `emit_fifo` SV emitter (sync / lifo / async bodies) — extracted from `codegen/mod.rs`.
//!
//! Lives in a child module of `codegen` so it can access `Codegen`'s
//! private fields and helpers without bumping their visibility. Mirrors
//! the per-construct submodule layout `sim_codegen/` already uses.

use super::*;

impl<'a> Codegen<'a> {
    pub(crate) fn emit_fifo(&mut self, f: &FifoDecl) {
        use crate::resolve::detect_async_fifo;
        let is_async = detect_async_fifo(&f.ports);

        // Resolve DEPTH and TYPE from params
        let depth_expr = f
            .params
            .iter()
            .find(|p| p.name.name == "DEPTH")
            .and_then(|p| p.default.as_ref())
            .map(|e| self.emit_expr_str(e))
            .unwrap_or_else(|| "16".to_string());

        // Resolve the DEPTH literal value (matching the sim codegen's
        // extraction) to decide which pointer scheme the emitted SV uses.
        //
        // The historical sync / latency-1 bodies wrap pointers at the next
        // power of two and index memory with the low `PTR_W-1` bits, which is
        // correct ONLY when DEPTH is a power of two (arch#1058). When DEPTH is
        // a known power-of-two literal (>= 2) we keep emitting that body
        // verbatim so the output stays byte-identical for the entire (all
        // pow2) corpus. Otherwise — a non-power-of-two literal, DEPTH==1, or a
        // non-literal expression we cannot prove is pow2 — we emit the general
        // modular-pointer body that wraps at `2*DEPTH`, matching arch sim and
        // the construct formal IR for ANY depth.
        let depth_val: Option<u64> = f
            .params
            .iter()
            .find(|p| p.name.name == "DEPTH")
            .and_then(|p| p.default.as_ref())
            .and_then(|e| match &e.kind {
                ExprKind::Literal(LitKind::Dec(v)) => Some(*v),
                _ => None,
            });
        let use_general_depth = !matches!(depth_val, Some(d) if d >= 2 && d.is_power_of_two());

        // Find the type parameter (any name) and compute its bit-width for DATA_WIDTH
        let type_param_name = f
            .params
            .iter()
            .find(|p| matches!(p.kind, crate::ast::ParamKind::Type(_)))
            .map(|p| p.name.name.clone());
        let data_width_str = f
            .params
            .iter()
            .find(|p| matches!(p.kind, crate::ast::ParamKind::Type(_)))
            .and_then(|p| match &p.kind {
                crate::ast::ParamKind::Type(ty) => self.type_expr_data_width(ty),
                _ => None,
            })
            .unwrap_or_else(|| "8".to_string());

        // Check for OVERFLOW param (0 = block when full, 1 = overwrite oldest)
        let overflow_expr = f
            .params
            .iter()
            .find(|p| p.name.name == "OVERFLOW")
            .and_then(|p| p.default.as_ref())
            .map(|e| self.emit_expr_str(e))
            .unwrap_or_else(|| "0".to_string());
        let has_overflow_param = f.params.iter().any(|p| p.name.name == "OVERFLOW");

        // Collect port names to know what's declared
        let port_names: Vec<&str> = f.ports.iter().map(|p| p.name.name.as_str()).collect();

        let n = &f.name.name;

        // ── Module header ────────────────────────────────────────────────────
        self.line(&format!("module {n} #("));
        self.indent += 1;
        self.line(&format!("parameter int  DEPTH      = {depth_expr},"));
        if has_overflow_param {
            self.line(&format!("parameter int  OVERFLOW   = {overflow_expr},"));
        }
        self.line(&format!("parameter int  DATA_WIDTH = {data_width_str}"));
        self.indent -= 1;
        self.line(") (");
        self.indent += 1;

        // Emit declared ports
        for (i, p) in f.ports.iter().enumerate() {
            let dir = match p.direction {
                Direction::In => "input",
                Direction::Out => "output",
            };
            // Type param references → use DATA_WIDTH
            let ty_str = self.emit_fifo_port_type(&p.ty, &type_param_name);
            let comma = if i < f.ports.len() - 1 { "," } else { "" };
            self.line(&format!("{dir} {ty_str} {}{comma}", p.name.name));
        }
        self.indent -= 1;
        self.line(");");
        self.line("");
        self.indent += 1;

        // Emit any functions defined in the same file as local `function
        // automatic` declarations (arch#852) — an `assert`/`cover` on this
        // fifo may call one, and SV has no free functions.
        self.emit_pending_functions();

        if is_async {
            self.emit_fifo_async_body(f, &port_names, has_overflow_param);
        } else if f.kind == FifoKind::Lifo {
            self.emit_fifo_lifo_body(f, &port_names);
        } else {
            self.emit_fifo_sync_body(f, &port_names, has_overflow_param, use_general_depth);
        }

        // Auto-generated safety assertions for FIFO invariants.
        // Suppressed under `--no-auto-asserts` (issue #649) — the
        // user-written `assert`/`cover` block below is unaffected.
        if !self.suppress_auto_sva {
            self.emit_fifo_auto_asserts(f, is_async, has_overflow_param, use_general_depth);
        }

        if !f.asserts.is_empty() {
            let clk = f
                .ports
                .iter()
                .find(|p| matches!(&p.ty, TypeExpr::Clock(_)))
                .map(|p| p.name.name.clone())
                .unwrap_or_else(|| "clk".to_string());
            self.line("");
            let asserts = f.asserts.clone();
            let fname = f.name.name.clone();
            let rst_active = Codegen::rst_active_from_ports(&f.ports);
            self.emit_asserts_for_construct(&asserts, &fname, &clk, rst_active.as_deref());
        }

        self.indent -= 1;
        self.line("");
        self.line("endmodule");
        self.line("");
    }

    /// Auto-generated FIFO assertions.
    ///
    /// They check the pointers, not the handshake outputs. `push_ready` and
    /// `pop_valid` are driven from `full` and `empty`, so "push accepted while
    /// full" and "pop accepted while empty" can never be true and an assertion
    /// on them checks nothing.
    ///
    /// Single-clock FIFOs get the number of stored entries (`_auto_occ`), a
    /// bound on it, and three step checks: it rises by one on a push, falls by
    /// one on a pop, and otherwise holds. A dual-clock FIFO has no single
    /// count, so each domain gets a bound against the other side's
    /// synchronized pointer and step checks on its own pointer.
    ///
    /// Every FIFO also gets two checks on its producer: once `push_valid` is
    /// high with `push_ready` low, `push_valid` and `push_data` hold.
    /// Two covers record whether a run reached a full FIFO and a producer
    /// held off by `push_ready`.
    fn emit_fifo_auto_asserts(
        &mut self,
        f: &FifoDecl,
        is_async: bool,
        has_overflow_param: bool,
        use_general_depth: bool,
    ) {
        let clk_names: Vec<String> = f
            .ports
            .iter()
            .filter(|p| matches!(&p.ty, TypeExpr::Clock(_)))
            .map(|p| p.name.name.clone())
            .collect();
        let n = f.name.name.clone();
        let (rst, _is_async_rst, is_low) = Self::extract_reset_info(&f.ports);
        // Bare, since every use below already wraps it in `disable iff (...)`.
        let rst_cond = if is_low { format!("!{rst}") } else { rst };

        self.line("");
        self.line("// synopsys translate_off");
        if is_async {
            let wr_clk = clk_names.first().map(|s| s.as_str()).unwrap_or("wr_clk");
            let rd_clk = clk_names.get(1).map(|s| s.as_str()).unwrap_or("rd_clk");
            let wr = format!("@(posedge {wr_clk}) disable iff ({rst_cond})");
            let rd = format!("@(posedge {rd_clk}) disable iff ({rst_cond})");
            self.line("// Entries as each domain sees them, from its own pointer and the synchronized other");
            self.line("logic [PTR_W-1:0] _auto_occ_wr, _auto_occ_rd;");
            self.line("logic             _auto_push, _auto_pop;");
            self.line("assign _auto_occ_wr = wr_ptr_bin - rd_ptr_bin_wr;");
            self.line("assign _auto_occ_rd = wr_ptr_bin_rd - rd_ptr_bin;");
            self.line("assign _auto_push   = push_valid && push_ready;");
            self.line("assign _auto_pop    = pop_valid && pop_ready;");
            self.line(&format!(
                "_auto_no_overflow: assert property ({wr} _auto_occ_wr <= DEPTH[PTR_W-1:0])"
            ));
            self.line(&format!(
                "  else $fatal(1, \"FIFO OVERFLOW: {n} write pointer is more than DEPTH ahead\");"
            ));
            self.line(&format!(
                "_auto_no_underflow: assert property ({rd} _auto_occ_rd <= DEPTH[PTR_W-1:0])"
            ));
            self.line(&format!(
                "  else $fatal(1, \"FIFO UNDERFLOW: {n} read pointer passed the write pointer\");"
            ));
            self.line(&format!(
                "_auto_push_step: assert property ({wr} _auto_push |=> wr_ptr_bin == $past(wr_ptr_bin) + 1'b1)"
            ));
            self.line(&format!(
                "  else $fatal(1, \"FIFO PUSH STEP: {n} write pointer did not advance by one\");"
            ));
            self.line(&format!(
                "_auto_push_hold: assert property ({wr} !_auto_push |=> wr_ptr_bin == $past(wr_ptr_bin))"
            ));
            self.line(&format!(
                "  else $fatal(1, \"FIFO PUSH HOLD: {n} write pointer moved without a push\");"
            ));
            self.line(&format!(
                "_auto_pop_step: assert property ({rd} _auto_pop |=> rd_ptr_bin == $past(rd_ptr_bin) + 1'b1)"
            ));
            self.line(&format!(
                "  else $fatal(1, \"FIFO POP STEP: {n} read pointer did not advance by one\");"
            ));
            self.line(&format!(
                "_auto_pop_hold: assert property ({rd} !_auto_pop |=> rd_ptr_bin == $past(rd_ptr_bin))"
            ));
            self.line(&format!(
                "  else $fatal(1, \"FIFO POP HOLD: {n} read pointer moved without a pop\");"
            ));
        } else {
            let clk = clk_names.first().map(|s| s.as_str()).unwrap_or("clk");
            let at = format!("@(posedge {clk}) disable iff ({rst_cond})");
            let is_lifo = f.kind == FifoKind::Lifo;
            // A push that overwrites the oldest entry leaves the count alone.
            let drops = has_overflow_param && !is_lifo;
            // One bit wider than the pointers, so a count that wraps past
            // either end does not land back on a legal value.
            self.line("// Entries stored, from the pointers");
            self.line("logic [PTR_W-1:0] _auto_diff;");
            self.line("logic [PTR_W:0]   _auto_occ;");
            self.line("logic             _auto_push, _auto_pop;");
            if is_lifo {
                self.line("assign _auto_diff = sp;");
            } else if use_general_depth {
                self.line("assign _auto_diff = (wr_ptr >= rd_ptr) ? (wr_ptr - rd_ptr)");
                self.line(
                    "                                       : (wr_ptr - rd_ptr + PTR_LAST + 1'b1);",
                );
            } else {
                self.line("assign _auto_diff = wr_ptr - rd_ptr;");
            }
            self.line("assign _auto_occ  = {1'b0, _auto_diff};");
            self.line("assign _auto_push = push_valid && push_ready;");
            self.line("assign _auto_pop  = pop_valid && pop_ready;");
            let (grow, hold) = if drops {
                self.line("logic             _auto_drop;");
                self.line(
                    "assign _auto_drop = (OVERFLOW != 0) && full && _auto_push && !_auto_pop;",
                );
                (
                    "_auto_push && !_auto_pop && !_auto_drop",
                    "(_auto_push == _auto_pop) || _auto_drop",
                )
            } else {
                ("_auto_push && !_auto_pop", "_auto_push == _auto_pop")
            };
            self.line(&format!(
                "_auto_no_overflow: assert property ({at} _auto_occ <= DEPTH[PTR_W:0])"
            ));
            self.line(&format!(
                "  else $fatal(1, \"FIFO OVERFLOW: {n} holds more than DEPTH entries\");"
            ));
            self.line(&format!(
                "_auto_push_step: assert property ({at} ({grow}) |=> _auto_occ == $past(_auto_occ) + 1'b1)"
            ));
            self.line(&format!(
                "  else $fatal(1, \"FIFO PUSH STEP: {n} count did not rise by one after a push\");"
            ));
            self.line(&format!(
                "_auto_pop_step: assert property ({at} (_auto_pop && !_auto_push) |=> _auto_occ == $past(_auto_occ) - 1'b1)"
            ));
            self.line(&format!(
                "  else $fatal(1, \"FIFO POP STEP: {n} count did not fall by one after a pop\");"
            ));
            self.line(&format!(
                "_auto_hold_step: assert property ({at} ({hold}) |=> _auto_occ == $past(_auto_occ))"
            ));
            self.line(&format!(
                "  else $fatal(1, \"FIFO HOLD STEP: {n} count changed with no net push or pop\");"
            ));
        }
        // The producer's side of the handshake. The FIFO takes a word only in
        // a cycle with `push_valid && push_ready`, so a producer that offers a
        // word and then withdraws or changes it before `push_ready` has lost
        // it. Nothing inside the FIFO can see that; these checks do.
        let push_clk = clk_names.first().map(|s| s.as_str()).unwrap_or("clk");
        let push_at = format!("@(posedge {push_clk}) disable iff ({rst_cond})");
        // In overwrite mode `push_ready` is tied high, so there is no wait to
        // check and the checks would be always true: leave them out.
        if has_overflow_param {
            self.line("if (OVERFLOW == 0) begin : g_auto_push_hold");
            self.indent += 1;
        }
        self.line(&format!(
            "_auto_push_valid_hold: assert property ({push_at} (push_valid && !push_ready) |=> push_valid)"
        ));
        self.line(&format!(
            "  else $fatal(1, \"FIFO PUSH VALID: {n} push_valid dropped before push_ready\");"
        ));
        if f.ports.iter().any(|p| p.name.name == "push_data") {
            self.line(&format!(
                "_auto_push_data_hold: assert property ({push_at} (push_valid && !push_ready) |=> $stable(push_data))"
            ));
            self.line(&format!(
                "  else $fatal(1, \"FIFO PUSH DATA: {n} push_data changed while waiting for push_ready\");"
            ));
        }
        // Back-pressure is legal, so there is nothing to assert about it; a
        // cover shows whether a test ever reached it.
        self.line(&format!(
            "_auto_cover_backpressure: cover property ({push_at} push_valid && !push_ready);"
        ));
        if has_overflow_param {
            self.indent -= 1;
            self.line("end");
        }
        let full_sig = if is_async { "full_r" } else { "full" };
        self.line(&format!(
            "_auto_cover_full: cover property ({push_at} {full_sig});"
        ));
        self.line("// synopsys translate_on");
    }

    fn emit_fifo_port_type(&self, ty: &TypeExpr, type_param_name: &Option<String>) -> String {
        if let Some(tpn) = type_param_name {
            if let TypeExpr::Named(ident) = ty {
                if ident.name == *tpn {
                    return "logic [DATA_WIDTH-1:0]".to_string();
                }
            }
        }
        self.emit_port_type_str(ty)
    }

    fn emit_fifo_sync_body(
        &mut self,
        f: &FifoDecl,
        port_names: &[&str],
        has_overflow_param: bool,
        use_general_depth: bool,
    ) {
        if f.latency == 1 {
            if use_general_depth {
                self.emit_fifo_sync_fwft_body_general(f, port_names, has_overflow_param);
            } else {
                self.emit_fifo_sync_fwft_body(f, port_names, has_overflow_param);
            }
            return;
        }

        if use_general_depth {
            self.emit_fifo_sync_body_general(f, port_names, has_overflow_param);
            return;
        }

        self.line("localparam int PTR_W = $clog2(DEPTH) + 1;");
        self.line("");
        self.line("logic [DATA_WIDTH-1:0] mem [0:DEPTH-1];");
        self.line("logic [PTR_W-1:0]     wr_ptr;");
        self.line("logic [PTR_W-1:0]     rd_ptr;");
        if !port_names.contains(&"full") {
            self.line("logic                 full;");
        }
        if !port_names.contains(&"empty") {
            self.line("logic                 empty;");
        }
        self.line("");
        self.line("// Full when MSBs differ and lower bits match");
        self.line("assign full        = (wr_ptr[PTR_W-1] != rd_ptr[PTR_W-1]) &&");
        self.line("                     (wr_ptr[PTR_W-2:0] == rd_ptr[PTR_W-2:0]);");
        self.line("assign empty       = (wr_ptr == rd_ptr);");
        if has_overflow_param {
            self.line("// OVERFLOW mode: push_ready always high; overwrite oldest when full");
            self.line("assign push_ready  = (OVERFLOW != 0) ? 1'b1 : !full;");
        } else {
            self.line("assign push_ready  = !full;");
        }
        self.line("assign pop_valid   = !empty;");
        self.line("assign pop_data    = mem[rd_ptr[PTR_W-2:0]];");
        self.line("");

        // Determine reset port info
        let (rst, is_async, is_low) = Self::extract_reset_info(&f.ports);
        let clk = f
            .ports
            .iter()
            .find(|p| matches!(&p.ty, TypeExpr::Clock(_)))
            .map(|p| p.name.name.as_str())
            .unwrap_or("clk");
        let ff_sens = Self::ff_sensitivity(clk, &rst, is_async, is_low);
        let rst_cond = Self::rst_condition(&rst, is_low);

        self.line(&format!("always_ff @({ff_sens}) begin"));
        self.indent += 1;
        self.line(&format!("if ({rst_cond}) begin"));
        self.indent += 1;
        self.line("wr_ptr <= '0;");
        self.line("rd_ptr <= '0;");
        self.indent -= 1;
        self.line("end else begin");
        self.indent += 1;
        if has_overflow_param {
            self.line("if (push_valid && push_ready) begin");
            self.indent += 1;
            self.line("mem[wr_ptr[PTR_W-2:0]] <= push_data;");
            self.line("wr_ptr <= wr_ptr + 1;");
            self.line("// In overflow mode, advance rd_ptr when writing to a full FIFO");
            self.line("if ((OVERFLOW != 0) && full && !(pop_ready)) rd_ptr <= rd_ptr + 1;");
            self.indent -= 1;
            self.line("end");
        } else {
            self.line("if (push_valid && push_ready) begin");
            self.indent += 1;
            self.line("mem[wr_ptr[PTR_W-2:0]] <= push_data;");
            self.line("wr_ptr <= wr_ptr + 1;");
            self.indent -= 1;
            self.line("end");
        }
        self.line("if (pop_valid && pop_ready) begin");
        self.indent += 1;
        self.line("rd_ptr <= rd_ptr + 1;");
        self.indent -= 1;
        self.line("end");
        self.indent -= 1;
        self.line("end");
        self.indent -= 1;
        self.line("end");
    }

    /// General (any-DEPTH) latency-0 synchronous FIFO body — arch#1058.
    ///
    /// Pointers range over `[0, 2*DEPTH)` and wrap modulo `2*DEPTH` (an
    /// explicit compare-and-reset, not a bit-width overflow), so DEPTH need
    /// not be a power of two. This mirrors arch sim (`_wr_ptr % depth`, wrap
    /// at `2*depth`) and the construct formal IR (`bvurem … 2*DEPTH`). The
    /// occupancy-based `full`/`empty` and the `ptr mod DEPTH` memory index
    /// collapse to exactly the historical power-of-two body when DEPTH is a
    /// power of two, so this path only ever emits for non-pow2 / DEPTH==1 /
    /// non-literal depths (the pow2 fast path stays byte-identical).
    fn emit_fifo_sync_body_general(
        &mut self,
        f: &FifoDecl,
        port_names: &[&str],
        has_overflow_param: bool,
    ) {
        self.line("// Modular pointers wrap at 2*DEPTH, so DEPTH need not be a power of two");
        self.line("localparam int PTR_W = $clog2(DEPTH) + 1;");
        self.line("localparam logic [PTR_W-1:0] PTR_LAST = (2*DEPTH - 1);");
        self.line("localparam logic [PTR_W-1:0] DEPTH_P  = DEPTH;");
        self.line("");
        self.line("logic [DATA_WIDTH-1:0] mem [0:DEPTH-1];");
        self.line("logic [PTR_W-1:0]     wr_ptr;");
        self.line("logic [PTR_W-1:0]     rd_ptr;");
        self.line("logic [PTR_W-1:0]     wr_idx;");
        self.line("logic [PTR_W-1:0]     rd_idx;");
        if !port_names.contains(&"full") {
            self.line("logic                 full;");
        }
        if !port_names.contains(&"empty") {
            self.line("logic                 empty;");
        }
        self.line("");
        self.line(
            "// ptr mod DEPTH (pointers are < 2*DEPTH, so one conditional subtract suffices)",
        );
        self.line("assign wr_idx      = (wr_ptr >= DEPTH_P) ? (wr_ptr - DEPTH_P) : wr_ptr;");
        self.line("assign rd_idx      = (rd_ptr >= DEPTH_P) ? (rd_ptr - DEPTH_P) : rd_ptr;");
        self.line("// Empty when pointers are equal; full when exactly DEPTH apart");
        self.line("assign empty       = (wr_ptr == rd_ptr);");
        self.line("assign full        = (wr_ptr != rd_ptr) && (wr_idx == rd_idx);");
        if has_overflow_param {
            self.line("// OVERFLOW mode: push_ready always high; overwrite oldest when full");
            self.line("assign push_ready  = (OVERFLOW != 0) ? 1'b1 : !full;");
        } else {
            self.line("assign push_ready  = !full;");
        }
        self.line("assign pop_valid   = !empty;");
        self.line("assign pop_data    = mem[rd_idx];");
        self.line("");

        let (rst, is_async, is_low) = Self::extract_reset_info(&f.ports);
        let clk = f
            .ports
            .iter()
            .find(|p| matches!(&p.ty, TypeExpr::Clock(_)))
            .map(|p| p.name.name.as_str())
            .unwrap_or("clk");
        let ff_sens = Self::ff_sensitivity(clk, &rst, is_async, is_low);
        let rst_cond = Self::rst_condition(&rst, is_low);

        self.line(&format!("always_ff @({ff_sens}) begin"));
        self.indent += 1;
        self.line(&format!("if ({rst_cond}) begin"));
        self.indent += 1;
        self.line("wr_ptr <= '0;");
        self.line("rd_ptr <= '0;");
        self.indent -= 1;
        self.line("end else begin");
        self.indent += 1;
        self.line("if (push_valid && push_ready) begin");
        self.indent += 1;
        self.line("mem[wr_idx] <= push_data;");
        self.line("wr_ptr <= (wr_ptr == PTR_LAST) ? '0 : (wr_ptr + 1'b1);");
        if has_overflow_param {
            self.line("// In overflow mode, advance rd_ptr when writing to a full FIFO");
            self.line(
                "if ((OVERFLOW != 0) && full && !(pop_ready)) rd_ptr <= (rd_ptr == PTR_LAST) ? '0 : (rd_ptr + 1'b1);",
            );
        }
        self.indent -= 1;
        self.line("end");
        self.line("if (pop_valid && pop_ready) begin");
        self.indent += 1;
        self.line("rd_ptr <= (rd_ptr == PTR_LAST) ? '0 : (rd_ptr + 1'b1);");
        self.indent -= 1;
        self.line("end");
        self.indent -= 1;
        self.line("end");
        self.indent -= 1;
        self.line("end");
    }

    /// Registered first-word-fall-through FIFO.
    ///
    /// The payload array has one synchronous write port and one synchronous
    /// read port, which is the portable inference shape for FPGA block RAM.
    /// The inferred RAM owns a dedicated synchronous output register. A small
    /// registered bypass path handles push-to-empty and the one-entry
    /// simultaneous push/pop case so the ready/valid behavior remains the same
    /// as latency 0 without mixing non-memory assignments into the RAM template.
    fn emit_fifo_sync_fwft_body(
        &mut self,
        f: &FifoDecl,
        port_names: &[&str],
        has_overflow_param: bool,
    ) {
        self.line("localparam int PTR_W = $clog2(DEPTH) + 1;");
        self.line("");
        self.line("logic [DATA_WIDTH-1:0] mem [0:DEPTH-1];");
        self.line("logic [DATA_WIDTH-1:0] mem_data_r;");
        self.line("logic [DATA_WIDTH-1:0] bypass_data_r;");
        self.line("logic [PTR_W-1:0]     wr_ptr;");
        self.line("logic [PTR_W-1:0]     rd_ptr;");
        self.line("logic [PTR_W-1:0]     rd_ptr_next;");
        self.line("logic                 do_push, do_pop, drop_oldest, one_entry, rd_mem_en;");
        self.line("logic                 bypass_valid, load_bypass;");
        if !port_names.contains(&"full") {
            self.line("logic                 full;");
        }
        if !port_names.contains(&"empty") {
            self.line("logic                 empty;");
        }
        self.line("");
        self.line("// Full when MSBs differ and lower bits match");
        self.line("assign full        = (wr_ptr[PTR_W-1] != rd_ptr[PTR_W-1]) &&");
        self.line("                     (wr_ptr[PTR_W-2:0] == rd_ptr[PTR_W-2:0]);");
        self.line("assign empty       = (wr_ptr == rd_ptr);");
        if has_overflow_param {
            self.line("// OVERFLOW mode: push_ready always high; overwrite oldest when full");
            self.line("assign push_ready  = (OVERFLOW != 0) ? 1'b1 : !full;");
        } else {
            self.line("assign push_ready  = !full;");
        }
        self.line("assign pop_valid   = !empty;");
        self.line("assign pop_data    = bypass_valid ? bypass_data_r : mem_data_r;");
        self.line("assign do_push     = push_valid && push_ready;");
        self.line("assign do_pop      = pop_valid && pop_ready;");
        self.line("assign rd_ptr_next = rd_ptr + 1'b1;");
        self.line("assign one_entry   = (wr_ptr == rd_ptr_next);");
        if has_overflow_param {
            self.line("assign drop_oldest = (OVERFLOW != 0) && full && do_push && !do_pop;");
        } else {
            self.line("assign drop_oldest = 1'b0;");
        }
        self.line("assign load_bypass = (empty && do_push) ||");
        self.line("                     (one_entry && do_pop && do_push) ||");
        self.line("                     (drop_oldest && (DEPTH == 1));");
        self.line("assign rd_mem_en   = (do_pop && !one_entry) ||");
        self.line("                     (drop_oldest && (DEPTH != 1));");
        self.line("");

        let (rst, is_async, is_low) = Self::extract_reset_info(&f.ports);
        let clk = f
            .ports
            .iter()
            .find(|p| matches!(&p.ty, TypeExpr::Clock(_)))
            .map(|p| p.name.name.as_str())
            .unwrap_or("clk");
        let ff_sens = Self::ff_sensitivity(clk, &rst, is_async, is_low);
        let rst_cond = Self::rst_condition(&rst, is_low);

        self.line("// Reset-free memory process: portable simple-dual-port BRAM inference");
        self.line(&format!("always_ff @(posedge {clk}) begin"));
        self.indent += 1;
        self.line("if (do_push)");
        self.indent += 1;
        self.line("mem[wr_ptr[PTR_W-2:0]] <= push_data;");
        self.indent -= 1;
        self.line("if (rd_mem_en)");
        self.indent += 1;
        self.line("mem_data_r <= mem[rd_ptr_next[PTR_W-2:0]];");
        self.indent -= 1;
        self.indent -= 1;
        self.line("end");
        self.line("");

        self.line("// Registered write-data bypass; ignored unless bypass_valid is set");
        self.line(&format!("always_ff @(posedge {clk}) begin"));
        self.indent += 1;
        self.line("if (load_bypass) bypass_data_r <= push_data;");
        self.indent -= 1;
        self.line("end");
        self.line("");

        self.line(&format!("always_ff @({ff_sens}) begin"));
        self.indent += 1;
        self.line(&format!("if ({rst_cond}) begin"));
        self.indent += 1;
        self.line("wr_ptr <= '0;");
        self.line("rd_ptr <= '0;");
        self.line("bypass_valid <= 1'b0;");
        self.indent -= 1;
        self.line("end else begin");
        self.indent += 1;
        self.line("if (load_bypass) bypass_valid <= 1'b1;");
        self.line("else if (do_pop || drop_oldest) bypass_valid <= 1'b0;");
        self.line("if (do_push) wr_ptr <= wr_ptr + 1'b1;");
        self.line("if (do_pop || drop_oldest) rd_ptr <= rd_ptr + 1'b1;");
        self.indent -= 1;
        self.line("end");
        self.indent -= 1;
        self.line("end");
    }

    /// General (any-DEPTH) registered first-word-fall-through FIFO body —
    /// arch#1058. Same BRAM-inference structure as [`emit_fifo_sync_fwft_body`]
    /// (synchronous write port + synchronous read port with a dedicated output
    /// register and a registered write-data bypass), but with modular pointers
    /// that wrap at `2*DEPTH` and occupancy-based `full`, so the depth need not
    /// be a power of two. Collapses to the historical body when DEPTH is a
    /// power of two, so the pow2 corpus output is unchanged.
    fn emit_fifo_sync_fwft_body_general(
        &mut self,
        f: &FifoDecl,
        port_names: &[&str],
        has_overflow_param: bool,
    ) {
        self.line("// Modular pointers wrap at 2*DEPTH, so DEPTH need not be a power of two");
        self.line("localparam int PTR_W = $clog2(DEPTH) + 1;");
        self.line("localparam logic [PTR_W-1:0] PTR_LAST = (2*DEPTH - 1);");
        self.line("localparam logic [PTR_W-1:0] DEPTH_P  = DEPTH;");
        self.line("");
        self.line("logic [DATA_WIDTH-1:0] mem [0:DEPTH-1];");
        self.line("logic [DATA_WIDTH-1:0] mem_data_r;");
        self.line("logic [DATA_WIDTH-1:0] bypass_data_r;");
        self.line("logic [PTR_W-1:0]     wr_ptr;");
        self.line("logic [PTR_W-1:0]     rd_ptr;");
        self.line("logic [PTR_W-1:0]     rd_ptr_next;");
        self.line("logic [PTR_W-1:0]     wr_idx;");
        self.line("logic [PTR_W-1:0]     rd_idx;");
        self.line("logic [PTR_W-1:0]     rd_idx_next;");
        self.line("logic                 do_push, do_pop, drop_oldest, one_entry, rd_mem_en;");
        self.line("logic                 bypass_valid, load_bypass;");
        if !port_names.contains(&"full") {
            self.line("logic                 full;");
        }
        if !port_names.contains(&"empty") {
            self.line("logic                 empty;");
        }
        self.line("");
        self.line(
            "// ptr mod DEPTH (pointers are < 2*DEPTH, so one conditional subtract suffices)",
        );
        self.line("assign wr_idx      = (wr_ptr >= DEPTH_P) ? (wr_ptr - DEPTH_P) : wr_ptr;");
        self.line("assign rd_idx      = (rd_ptr >= DEPTH_P) ? (rd_ptr - DEPTH_P) : rd_ptr;");
        self.line("// Empty when pointers are equal; full when exactly DEPTH apart");
        self.line("assign empty       = (wr_ptr == rd_ptr);");
        self.line("assign full        = (wr_ptr != rd_ptr) && (wr_idx == rd_idx);");
        if has_overflow_param {
            self.line("// OVERFLOW mode: push_ready always high; overwrite oldest when full");
            self.line("assign push_ready  = (OVERFLOW != 0) ? 1'b1 : !full;");
        } else {
            self.line("assign push_ready  = !full;");
        }
        self.line("assign pop_valid   = !empty;");
        self.line("assign pop_data    = bypass_valid ? bypass_data_r : mem_data_r;");
        self.line("assign do_push     = push_valid && push_ready;");
        self.line("assign do_pop      = pop_valid && pop_ready;");
        self.line("assign rd_ptr_next = (rd_ptr == PTR_LAST) ? '0 : (rd_ptr + 1'b1);");
        self.line("assign rd_idx_next = (rd_ptr_next >= DEPTH_P) ? (rd_ptr_next - DEPTH_P) : rd_ptr_next;");
        self.line("assign one_entry   = (wr_ptr == rd_ptr_next);");
        if has_overflow_param {
            self.line("assign drop_oldest = (OVERFLOW != 0) && full && do_push && !do_pop;");
        } else {
            self.line("assign drop_oldest = 1'b0;");
        }
        self.line("assign load_bypass = (empty && do_push) ||");
        self.line("                     (one_entry && do_pop && do_push) ||");
        self.line("                     (drop_oldest && (DEPTH == 1));");
        self.line("assign rd_mem_en   = (do_pop && !one_entry) ||");
        self.line("                     (drop_oldest && (DEPTH != 1));");
        self.line("");

        let (rst, is_async, is_low) = Self::extract_reset_info(&f.ports);
        let clk = f
            .ports
            .iter()
            .find(|p| matches!(&p.ty, TypeExpr::Clock(_)))
            .map(|p| p.name.name.as_str())
            .unwrap_or("clk");
        let ff_sens = Self::ff_sensitivity(clk, &rst, is_async, is_low);
        let rst_cond = Self::rst_condition(&rst, is_low);

        self.line("// Reset-free memory process: portable simple-dual-port BRAM inference");
        self.line(&format!("always_ff @(posedge {clk}) begin"));
        self.indent += 1;
        self.line("if (do_push)");
        self.indent += 1;
        self.line("mem[wr_idx] <= push_data;");
        self.indent -= 1;
        self.line("if (rd_mem_en)");
        self.indent += 1;
        self.line("mem_data_r <= mem[rd_idx_next];");
        self.indent -= 1;
        self.indent -= 1;
        self.line("end");
        self.line("");

        self.line("// Registered write-data bypass; ignored unless bypass_valid is set");
        self.line(&format!("always_ff @(posedge {clk}) begin"));
        self.indent += 1;
        self.line("if (load_bypass) bypass_data_r <= push_data;");
        self.indent -= 1;
        self.line("end");
        self.line("");

        self.line(&format!("always_ff @({ff_sens}) begin"));
        self.indent += 1;
        self.line(&format!("if ({rst_cond}) begin"));
        self.indent += 1;
        self.line("wr_ptr <= '0;");
        self.line("rd_ptr <= '0;");
        self.line("bypass_valid <= 1'b0;");
        self.indent -= 1;
        self.line("end else begin");
        self.indent += 1;
        self.line("if (load_bypass) bypass_valid <= 1'b1;");
        self.line("else if (do_pop || drop_oldest) bypass_valid <= 1'b0;");
        self.line("if (do_push) wr_ptr <= (wr_ptr == PTR_LAST) ? '0 : (wr_ptr + 1'b1);");
        self.line(
            "if (do_pop || drop_oldest) rd_ptr <= (rd_ptr == PTR_LAST) ? '0 : (rd_ptr + 1'b1);",
        );
        self.indent -= 1;
        self.line("end");
        self.indent -= 1;
        self.line("end");
    }

    fn emit_fifo_lifo_body(&mut self, f: &FifoDecl, port_names: &[&str]) {
        self.line("localparam int PTR_W = $clog2(DEPTH + 1);");
        self.line("");
        self.line("logic [DATA_WIDTH-1:0] mem [0:DEPTH-1];");
        self.line("logic [PTR_W-1:0]     sp;");
        if !port_names.contains(&"full") {
            self.line("logic                 full;");
        }
        if !port_names.contains(&"empty") {
            self.line("logic                 empty;");
        }
        self.line("");
        self.line("assign full        = (sp == DEPTH[PTR_W-1:0]);");
        self.line("assign empty       = (sp == '0);");
        self.line("assign push_ready  = !full;");
        self.line("assign pop_valid   = !empty;");
        self.line("assign pop_data    = mem[sp - 1];");
        self.line("");

        let (rst, is_async, is_low) = Self::extract_reset_info(&f.ports);
        let clk = f
            .ports
            .iter()
            .find(|p| matches!(&p.ty, TypeExpr::Clock(_)))
            .map(|p| p.name.name.as_str())
            .unwrap_or("clk");
        let ff_sens = Self::ff_sensitivity(clk, &rst, is_async, is_low);
        let rst_cond = Self::rst_condition(&rst, is_low);

        self.line(&format!("always_ff @({ff_sens}) begin"));
        self.indent += 1;
        self.line(&format!("if ({rst_cond}) begin"));
        self.indent += 1;
        self.line("sp <= '0;");
        self.indent -= 1;
        self.line("end else begin");
        self.indent += 1;
        self.line("if (push_valid && push_ready && pop_valid && pop_ready) begin");
        self.indent += 1;
        self.line("// Simultaneous push+pop: replace top of stack");
        self.line("mem[sp - 1] <= push_data;");
        self.indent -= 1;
        self.line("end else if (push_valid && push_ready) begin");
        self.indent += 1;
        self.line("mem[sp] <= push_data;");
        self.line("sp <= sp + 1;");
        self.indent -= 1;
        self.line("end else if (pop_valid && pop_ready) begin");
        self.indent += 1;
        self.line("sp <= sp - 1;");
        self.indent -= 1;
        self.line("end");
        self.indent -= 1;
        self.line("end");
        self.indent -= 1;
        self.line("end");
    }

    fn emit_fifo_async_body(
        &mut self,
        f: &FifoDecl,
        port_names: &[&str],
        has_overflow_param: bool,
    ) {
        // Find wr_clk, rd_clk, rst port names
        let clock_ports: Vec<&PortDecl> = f
            .ports
            .iter()
            .filter(|p| matches!(&p.ty, TypeExpr::Clock(_)))
            .collect();
        let wr_clk = clock_ports
            .get(0)
            .map(|p| p.name.name.as_str())
            .unwrap_or("wr_clk");
        let rd_clk = clock_ports
            .get(1)
            .map(|p| p.name.name.as_str())
            .unwrap_or("rd_clk");
        let (rst, _is_async_rst, is_low) = Self::extract_reset_info(&f.ports);
        // Async FIFOs always use async reset (reset in sensitivity list for all FF blocks)
        let rst_cond = Self::rst_condition(&rst, is_low);
        let rst_edge = if is_low { "negedge" } else { "posedge" };

        self.line("localparam int PTR_W = $clog2(DEPTH) + 1;");
        self.line("");
        self.line("// Gray-code helper functions");
        self.line("function automatic logic [PTR_W-1:0] bin2gray(input logic [PTR_W-1:0] b);");
        self.indent += 1;
        self.line("bin2gray = b ^ (b >> 1);");
        self.indent -= 1;
        self.line("endfunction");
        self.line("function automatic logic [PTR_W-1:0] gray2bin(input logic [PTR_W-1:0] g);");
        self.indent += 1;
        self.line("logic [PTR_W-1:0] b;");
        self.line("b[PTR_W-1] = g[PTR_W-1];");
        self.line("for (int i = PTR_W-2; i >= 0; i--) b[i] = b[i+1] ^ g[i];");
        self.line("gray2bin = b;");
        self.indent -= 1;
        self.line("endfunction");
        self.line("");
        self.line("logic [DATA_WIDTH-1:0] mem [0:DEPTH-1];");
        self.line("logic [PTR_W-1:0] wr_ptr_bin, rd_ptr_bin;");
        self.line("logic [PTR_W-1:0] wr_ptr_gray, rd_ptr_gray;");
        self.line("// Two-stage synchronizers");
        self.line("logic [PTR_W-1:0] wr_ptr_gray_s1, wr_ptr_gray_sync; // in rd domain");
        self.line("logic [PTR_W-1:0] rd_ptr_gray_s1, rd_ptr_gray_sync; // in wr domain");
        self.line("");
        self.line("assign wr_ptr_gray = bin2gray(wr_ptr_bin);");
        self.line("assign rd_ptr_gray = bin2gray(rd_ptr_bin);");
        self.line("");
        self.line(&format!("// Sync wr_ptr into rd domain ({rd_clk})"));
        self.line(&format!(
            "always_ff @(posedge {rd_clk} or {rst_edge} {rst}) begin"
        ));
        self.indent += 1;
        self.line(&format!(
            "if ({rst_cond}) begin wr_ptr_gray_s1 <= '0; wr_ptr_gray_sync <= '0; end"
        ));
        self.line(
            "else begin wr_ptr_gray_s1 <= wr_ptr_gray; wr_ptr_gray_sync <= wr_ptr_gray_s1; end",
        );
        self.indent -= 1;
        self.line("end");
        self.line(&format!("// Sync rd_ptr into wr domain ({wr_clk})"));
        self.line(&format!(
            "always_ff @(posedge {wr_clk} or {rst_edge} {rst}) begin"
        ));
        self.indent += 1;
        self.line(&format!(
            "if ({rst_cond}) begin rd_ptr_gray_s1 <= '0; rd_ptr_gray_sync <= '0; end"
        ));
        self.line(
            "else begin rd_ptr_gray_s1 <= rd_ptr_gray; rd_ptr_gray_sync <= rd_ptr_gray_s1; end",
        );
        self.indent -= 1;
        self.line("end");
        self.line("");
        self.line("// Write domain: full detection using synced rd_ptr");
        self.line("logic full_r;");
        self.line("logic [PTR_W-1:0] rd_ptr_bin_wr;");
        self.line("assign rd_ptr_bin_wr = gray2bin(rd_ptr_gray_sync);");
        self.line("assign full_r  = (wr_ptr_bin[PTR_W-1] != rd_ptr_bin_wr[PTR_W-1]) &&");
        self.line("                 (wr_ptr_bin[PTR_W-2:0] == rd_ptr_bin_wr[PTR_W-2:0]);");
        if has_overflow_param {
            self.line("assign push_ready = (OVERFLOW != 0) ? 1'b1 : !full_r;");
        } else {
            self.line("assign push_ready = !full_r;");
        }
        self.line("// Reset-free write port: required for RAM inference");
        self.line(&format!("always_ff @(posedge {wr_clk}) begin"));
        self.indent += 1;
        self.line("if (push_valid && push_ready)");
        self.indent += 1;
        self.line("mem[wr_ptr_bin[PTR_W-2:0]] <= push_data;");
        self.indent -= 1;
        self.indent -= 1;
        self.line("end");
        self.line(&format!(
            "always_ff @(posedge {wr_clk} or {rst_edge} {rst}) begin"
        ));
        self.indent += 1;
        self.line(&format!("if ({rst_cond}) wr_ptr_bin <= '0;"));
        self.line("else if (push_valid && push_ready) wr_ptr_bin <= wr_ptr_bin + 1'b1;");
        self.indent -= 1;
        self.line("end");
        self.line("");
        self.line("// Read domain: empty detection using synced wr_ptr");
        self.line("logic empty_r;");
        self.line("logic [PTR_W-1:0] wr_ptr_bin_rd;");
        self.line("assign wr_ptr_bin_rd = gray2bin(wr_ptr_gray_sync);");
        if f.latency == 1 {
            self.line("logic [DATA_WIDTH-1:0] pop_data_r;");
            self.line("logic [PTR_W-1:0] rd_ptr_next;");
            self.line("logic raw_empty_r, next_empty_r, head_valid;");
            self.line("logic rd_mem_en;");
            self.line("logic [PTR_W-2:0] rd_mem_addr;");
            self.line("assign rd_ptr_next = rd_ptr_bin + 1'b1;");
            self.line("assign raw_empty_r = (rd_ptr_bin == wr_ptr_bin_rd);");
            self.line("assign next_empty_r = (rd_ptr_next == wr_ptr_bin_rd);");
            self.line("assign empty_r = !head_valid;");
            self.line("assign pop_valid = head_valid;");
            self.line("assign pop_data = pop_data_r;");
            self.line(
                "assign rd_mem_en = (!head_valid && !raw_empty_r) || (head_valid && pop_ready && !next_empty_r);",
            );
            self.line(
                "assign rd_mem_addr = head_valid ? rd_ptr_next[PTR_W-2:0] : rd_ptr_bin[PTR_W-2:0];",
            );
        } else {
            self.line("assign empty_r = (rd_ptr_bin == wr_ptr_bin_rd);");
            self.line("assign pop_valid = !empty_r;");
            self.line("assign pop_data  = mem[rd_ptr_bin[PTR_W-2:0]];");
        }
        if port_names.contains(&"full") {
            self.line("assign full  = full_r;");
        }
        if port_names.contains(&"empty") {
            self.line("assign empty = empty_r;");
        }
        if f.latency == 1 {
            self.line("");
            self.line("// Reset-free synchronous read port: dual-clock block-RAM inference");
            self.line(&format!("always_ff @(posedge {rd_clk}) begin"));
            self.indent += 1;
            self.line("if (rd_mem_en) pop_data_r <= mem[rd_mem_addr];");
            self.indent -= 1;
            self.line("end");
        }
        self.line(&format!(
            "always_ff @(posedge {rd_clk} or {rst_edge} {rst}) begin"
        ));
        self.indent += 1;
        if f.latency == 1 {
            self.line(&format!("if ({rst_cond}) begin"));
            self.indent += 1;
            self.line("rd_ptr_bin <= '0;");
            self.line("head_valid <= 1'b0;");
            self.indent -= 1;
            self.line("end else if (!head_valid) begin");
            self.indent += 1;
            self.line("if (!raw_empty_r) head_valid <= 1'b1;");
            self.indent -= 1;
            self.line("end else if (pop_ready) begin");
            self.indent += 1;
            self.line("rd_ptr_bin <= rd_ptr_next;");
            self.line("head_valid <= !next_empty_r;");
            self.indent -= 1;
            self.line("end");
        } else {
            self.line(&format!("if ({rst_cond}) rd_ptr_bin <= '0;"));
            self.line("else if (pop_valid && pop_ready) rd_ptr_bin <= rd_ptr_bin + 1;");
        }
        self.indent -= 1;
        self.line("end");
    }
}
