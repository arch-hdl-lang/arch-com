//! `emit_pipeline` SV emitter (with stage / wait / expr / inst helpers) — extracted from `codegen/mod.rs`.
//!
//! Lives in a child module of `codegen` so it can access `Codegen`'s
//! private fields and helpers without bumping their visibility. Mirrors
//! the per-construct submodule layout `sim_codegen/` already uses.

use super::*;

impl<'a> Codegen<'a> {
    /// arch#808 (pipeline emitters): declared type of a `.reverse()`
    /// receiver signal inside the current pipeline — the hinted stage's
    /// regs/lets first (stage-scoped emitter), then ports. Pipelines
    /// have no `module_scopes` entry (resolve.rs builds those for
    /// modules and fsms only), so this resolves through the pipeline's
    /// own AST instead.
    fn pipeline_ident_type(p: &PipelineDecl, name: &str, stage: Option<usize>) -> Option<TypeExpr> {
        if let Some(si) = stage {
            if let Some(ty) = Self::pipeline_stage_signal_type(p.stages.get(si)?, name) {
                return Some(ty);
            }
        }
        p.ports
            .iter()
            .find(|pt| pt.name.name == name)
            .map(|pt| pt.ty.clone())
    }

    /// Declared type of a reg / typed let inside one pipeline stage.
    fn pipeline_stage_signal_type(stage: &StageDecl, name: &str) -> Option<TypeExpr> {
        stage.body.iter().find_map(|item| match item {
            ModuleBodyItem::RegDecl(r) if r.name.name == name => Some(r.ty.clone()),
            ModuleBodyItem::LetBinding(l) if l.name.name == name => l.ty.clone(),
            _ => None,
        })
    }

    /// The `PipelineDecl` currently being emitted, if any. Pipelines have
    /// no `module_scopes` entry (resolve.rs builds those for modules and
    /// fsms only), so the pipeline emitters resolve names through the AST.
    fn current_pipeline(&self) -> Option<&PipelineDecl> {
        self.source.items.iter().find_map(|item| match item {
            Item::Pipeline(p) if p.name.name == self.current_construct => Some(p),
            _ => None,
        })
    }

    /// arch#845: declared width of a plain signal reference *inside a
    /// pipeline*, as a decimal string — the `signal_width` callback
    /// `hoist_slice_base_in` / `infer_sv_width_str_in` consult before
    /// falling back to `$bits(...)`.
    ///
    /// Resolves the same two shapes `try_emit_pipeline_reverse_chunked`
    /// does (a bare identifier against the hinted stage then the ports, and
    /// an explicit `Stage.signal` cross-stage read), through the pipeline's
    /// own AST. `None` for anything else — the caller then emits
    /// `$bits(<stage-rewritten text>)`, which is correct in the emitted
    /// scope, just less tight.
    fn pipeline_signal_width_str(&self, e: &Expr, stage: Option<usize>) -> Option<String> {
        let p = self.current_pipeline()?;
        let ty = match &e.kind {
            ExprKind::Ident(n) => Self::pipeline_ident_type(p, n, stage)?,
            ExprKind::FieldAccess(base, field) => {
                let ExprKind::Ident(stage_name) = &base.kind else {
                    return None;
                };
                let st = p.stages.iter().find(|s| s.name.name == *stage_name)?;
                Self::pipeline_stage_signal_type(st, &field.name)?
            }
            _ => return None,
        };
        self.type_expr_width_const(&ty, &p.params)
            .map(|w| w.to_string())
    }

    /// arch#808 portable `.reverse()` lowering for the two pipeline
    /// expression emitters — see `emit_reverse_chunks` (mod.rs) for the
    /// equivalence argument. `emitted_base` is the receiver as already
    /// emitted by the calling emitter (stage-name rewriting applied);
    /// only plain signal references (Ident / stage FieldAccess) are
    /// attempted, so it is always a part-selectable identifier. `None`
    /// keeps the streaming-concat form (pre-arch#808 behavior,
    /// Verilator-only).
    fn try_emit_pipeline_reverse_chunked(
        &self,
        base: &Expr,
        chunk: &Expr,
        emitted_base: &str,
        stage: Option<usize>,
    ) -> Option<String> {
        let p = self.current_pipeline()?;
        let params: &[ParamDecl] = &p.params;
        let c = self.eval_const_u32(chunk, params)?;
        let ty = match &base.kind {
            ExprKind::Ident(n) => Self::pipeline_ident_type(p, n, stage)?,
            ExprKind::FieldAccess(sb, field) => {
                let ExprKind::Ident(stage_name) = &sb.kind else {
                    return None;
                };
                let st = p.stages.iter().find(|s| s.name.name == *stage_name)?;
                Self::pipeline_stage_signal_type(st, &field.name)?
            }
            _ => return None,
        };
        let w = self.type_expr_width_const(&ty, params)?;
        if c == 0 || w == 0 || w % c != 0 {
            return None;
        }
        Some(Self::emit_reverse_chunks(emitted_base, w, c))
    }

    fn emit_pipeline_inst(
        &mut self,
        inst: &InstDecl,
        current_prefix: &str,
        current_stage_idx: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) {
        let header = if inst.param_assigns.is_empty() {
            format!("{} {} (", inst.module_name.name, inst.name.name)
        } else {
            let params: Vec<String> = inst
                .param_assigns
                .iter()
                .map(|p| self.emit_param_override(&inst.module_name.name, p))
                .collect();
            format!(
                "{} #({}) {} (",
                inst.module_name.name,
                params.join(", "),
                inst.name.name,
            )
        };

        let connections: Vec<String> = inst
            .connections
            .iter()
            .map(|c| {
                let sig = self.emit_pipeline_stage_expr_str(
                    &c.signal,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                format!(".{}({})", c.port_name.name, sig)
            })
            .collect();

        self.line(&header);
        self.indent += 1;
        for (i, conn) in connections.iter().enumerate() {
            if i < connections.len() - 1 {
                self.line(&format!("{},", conn));
            } else {
                self.line(conn);
            }
        }
        self.indent -= 1;
        self.line(");");
    }

    // ── FSM ───────────────────────────────────────────────────────────────────

    pub(crate) fn emit_pipeline(&mut self, p: &PipelineDecl) {
        self.current_construct = p.name.name.clone();
        let n = &p.name.name;

        // ── Module header ────────────────────────────────────────────────────
        if p.params.is_empty() {
            self.out.push_str(&format!("module {} (\n", n));
        } else {
            self.out.push_str(&format!("module {} #(\n", n));
            self.indent += 1;
            for (i, param) in p.params.iter().enumerate() {
                let comma = if i < p.params.len() - 1 { "," } else { "" };
                self.emit_param_decl(param, comma);
            }
            self.indent -= 1;
            self.line(") (");
        }

        self.indent += 1;
        for (i, port) in p.ports.iter().enumerate() {
            let dir = match port.direction {
                Direction::In => "input",
                Direction::Out => "output",
            };
            let ty_str = self.emit_port_type_str(&port.ty);
            let comma = if i < p.ports.len() - 1 { "," } else { "" };
            self.line(&format!("{} {} {}{}", dir, ty_str, port.name.name, comma));
        }
        self.indent -= 1;
        self.line(");");
        self.line("");

        self.indent += 1;

        // Emit any functions defined in the same file as local `function
        // automatic` declarations (arch#852) — a stage `seq`/`comb`/`let`
        // may call one, and SV has no free functions.
        self.emit_pending_functions();

        // Collect port names for name resolution
        let port_names: std::collections::HashSet<String> =
            p.ports.iter().map(|pt| pt.name.name.clone()).collect();

        // Collect stage names (in order) and signal names per stage
        let stage_names: Vec<&str> = p.stages.iter().map(|s| s.name.name.as_str()).collect();

        // Build map: stage_name -> Vec<(signal_name, type_str, reg_marker)>.
        // Real registers use a non-empty marker; comb wires use an empty one.
        // Declaration init and clocked reset are intentionally kept on the
        // RegDecl instead of being collapsed into this name-resolution map.
        let mut stage_regs: Vec<Vec<(String, String, String)>> = Vec::new();
        for stage in &p.stages {
            let mut regs = Vec::new();
            for item in &stage.body {
                if let ModuleBodyItem::RegDecl(r) = item {
                    let ty_str = self.emit_logic_type_str(&r.ty);
                    regs.push((r.name.name.clone(), ty_str, "reg".to_string()));
                }
                // LetBindings in stages are combinational wires — add to stage_regs
                // so they get declared as `logic` and their names get stage-prefixed.
                if let ModuleBodyItem::LetBinding(l) = item {
                    let ty_str = if let Some(ref te) = l.ty {
                        self.emit_logic_type_str(te)
                    } else {
                        "logic".to_string()
                    };
                    regs.push((l.name.name.clone(), ty_str, String::new())); // empty init = comb wire
                }
            }
            stage_regs.push(regs);
        }

        // ── Stage valid registers ────────────────────────────────────────────
        self.line("// ── Stage valid registers ──");
        for sn in &stage_names {
            self.line(&format!("logic {}_valid_r;", sn.to_lowercase()));
        }
        self.line("");

        // ── Collect comb wire declarations per stage ──────────────────────────
        // Scan comb blocks for assign targets that aren't ports or regs.
        // These need explicit `logic` declarations. Type is resolved from
        // assignment sources (register or cross-stage reference).
        // Comb wires are added to stage_regs with init_str="" so name rewriting
        // automatically prefixes them.
        for (si, stage) in p.stages.iter().enumerate() {
            let mut wires: Vec<(String, String)> = Vec::new();
            for item in &stage.body {
                if let ModuleBodyItem::CombBlock(cb) = item {
                    let targets = Self::collect_comb_targets(&cb.stmts);
                    for target in targets {
                        if port_names.contains(&target) {
                            continue;
                        }
                        if stage_regs[si].iter().any(|(rn, _, _)| rn == &target) {
                            continue;
                        }
                        let ty = Self::resolve_comb_wire_type(
                            &target,
                            &cb.stmts,
                            si,
                            &stage_regs,
                            &stage_names,
                        )
                        // arch#1115: an arithmetic RHS (`w = a +% b`) is not a
                        // bare reg / cross-stage ref, so `resolve_comb_wire_type`
                        // returns `None` and the wire would default to a 1-bit
                        // `logic` — truncating the (now correctly cast) value.
                        // Fall back to the consumer register's width, mirroring
                        // the sim emitter's `consumer_ty`, so native sim and SV
                        // declare this wire at the same width.
                        .or_else(|| self.resolve_comb_wire_type_from_consumer(&target, stage))
                        .unwrap_or_else(|| "logic".to_string());
                        if !wires.iter().any(|(n, _)| n == &target) {
                            wires.push((target, ty));
                        }
                    }
                }
            }
            for (name, ty) in wires {
                stage_regs[si].push((name, ty, String::new())); // empty init = comb wire
            }

            // Collect inst output connection targets as wires.
            // Primary type source: the inst's source module's matching port
            // (from the resolved symbol table), with the inst's
            // param_assigns substituted into the port type so width
            // expressions referring to the source module's params resolve
            // to the instance's param values (or the source's defaults).
            // Falls back to consumer-based inference (a reg that reads
            // this wire in the stage's seq block) when the module isn't
            // resolvable or has unresolved param references.
            for item in &stage.body {
                if let ModuleBodyItem::Inst(inst) = item {
                    let inst_ports: Vec<crate::ast::PortDecl> =
                        match self.symbols.globals.get(&inst.module_name.name) {
                            Some((crate::resolve::Symbol::Module(info), _)) => info.ports.clone(),
                            Some((crate::resolve::Symbol::Pipeline(info), _)) => info.ports.clone(),
                            Some((crate::resolve::Symbol::Fsm(info), _)) => info.ports.clone(),
                            _ => Vec::new(),
                        };
                    // Build param substitution map: source-module param name →
                    // RHS expression in parent scope. Inst-supplied first;
                    // anything missing falls back to the source's default.
                    let inst_params: std::collections::HashMap<String, Expr> = {
                        let mut m: std::collections::HashMap<String, Expr> = inst
                            .param_assigns
                            .iter()
                            .map(|pa| (pa.name.name.clone(), pa.value.clone()))
                            .collect();
                        for src_item in &self.source.items {
                            let pname = match src_item {
                                Item::Module(d) if d.name.name == inst.module_name.name => {
                                    &d.params
                                }
                                Item::Pipeline(d) if d.name.name == inst.module_name.name => {
                                    &d.params
                                }
                                Item::Fsm(d) if d.name.name == inst.module_name.name => &d.params,
                                _ => continue,
                            };
                            for p in pname {
                                if m.contains_key(&p.name.name) {
                                    continue;
                                }
                                if let Some(def) = &p.default {
                                    m.insert(p.name.name.clone(), def.clone());
                                }
                            }
                            break;
                        }
                        m
                    };
                    for conn in &inst.connections {
                        if conn.direction != ConnectDir::Output {
                            continue;
                        }
                        if let ExprKind::Ident(target) = &conn.signal.kind {
                            if port_names.contains(target) {
                                continue;
                            }
                            if stage_regs[si].iter().any(|(rn, _, _)| rn == target) {
                                continue;
                            }
                            let port_ty = inst_ports
                                .iter()
                                .find(|p| p.name.name == conn.port_name.name)
                                .map(|p| {
                                    let substituted =
                                        Self::substitute_params_in_type(&p.ty, &inst_params);
                                    self.emit_logic_type_str(&substituted)
                                });
                            let ty = port_ty.unwrap_or_else(|| {
                                Self::resolve_inst_wire_type_from_consumers(
                                    target,
                                    &stage.body,
                                    &stage_regs[si],
                                )
                                .unwrap_or_else(|| "logic".to_string())
                            });
                            stage_regs[si].push((target.clone(), ty, String::new()));
                        }
                    }
                }
            }
        }

        // ── Stage data registers ─────────────────────────────────────────────
        self.line("// ── Stage data registers ──");
        for (si, stage) in p.stages.iter().enumerate() {
            let prefix = stage.name.name.to_lowercase();
            for (sig_name, ty_str, reg_marker) in &stage_regs[si] {
                if !reg_marker.is_empty() {
                    let init = stage.body.iter().find_map(|item| match item {
                        ModuleBodyItem::RegDecl(r) if r.name.name == *sig_name => r.init.as_ref(),
                        _ => None,
                    });
                    if let Some(init) = init {
                        let init_str = self.emit_expr_str(init);
                        self.line(&format!(
                            "{} {}_{} = {};",
                            ty_str, prefix, sig_name, init_str
                        ));
                    } else {
                        self.line(&format!("{} {}_{};", ty_str, prefix, sig_name));
                    }
                } else {
                    // Comb wire (forwarding mux, etc.)
                    self.line(&format!("{} {}_{};", ty_str, prefix, sig_name));
                }
            }
        }
        self.line("");

        // ── Detect wait-stages (variable-latency with wait until / do..until) ─
        let wait_stage_flags: Vec<bool> =
            p.stages.iter().map(|s| Self::stage_has_wait(s)).collect();
        let has_any_wait_stage = wait_stage_flags.iter().any(|f| *f);

        // Declare FSM state registers for wait-stages
        if has_any_wait_stage {
            self.line("// ── Wait-stage FSM registers ──");
            for (si, stage) in p.stages.iter().enumerate() {
                if !wait_stage_flags[si] {
                    continue;
                }
                let prefix = stage.name.name.to_lowercase();
                let n_states = Self::count_wait_fsm_states(stage);
                let bits = crate::width::index_width(n_states as u64) as usize;
                self.line(&format!("logic [{}:0] {prefix}_fsm_state;", bits - 1));
                self.line(&format!("logic {prefix}_fsm_busy;"));
                // Make the existing wait-state indicator readable in the stage.
                stage_regs[si].push(("fsm_busy".into(), "logic".into(), String::new()));
            }
            self.line("");
        }

        // ── Per-stage stall signals ──────────────────────────────────────────
        // Determine whether any stage or the pipeline has stall conditions.
        let has_per_stage_stall = p.stages.iter().any(|s| s.stall_cond.is_some());
        let has_global_stall = !p.stall_conds.is_empty();
        let has_any_stall = has_per_stage_stall || has_global_stall || has_any_wait_stage;

        if has_any_stall {
            self.line("// ── Stall signals ──");

            // Global stall (top-level `stall when`)
            if has_global_stall {
                let stall_parts: Vec<String> = p
                    .stall_conds
                    .iter()
                    .map(|s| {
                        self.emit_pipeline_expr_str(
                            &s.condition,
                            &stage_names,
                            &stage_regs,
                            &port_names,
                        )
                    })
                    .collect();
                self.line("logic pipeline_stall;");
                self.line(&format!(
                    "assign pipeline_stall = {};",
                    stall_parts.join(" | ")
                ));
            }

            // Per-stage stall wires: stall_N = local_stall_N || stall_{N+1}
            // (backpressure: downstream stall propagates upstream)
            // Last stage only has its local condition (no downstream).
            let n = p.stages.len();
            for si in 0..n {
                let prefix = stage_names[si].to_lowercase();
                self.line(&format!("logic {prefix}_stall;"));
            }

            // Build assigns in reverse order (last stage first)
            for si in (0..n).rev() {
                let prefix = stage_names[si].to_lowercase();
                let mut parts: Vec<String> = Vec::new();

                // Local stall condition from `stage X stall when <expr>`
                if let Some(ref cond) = p.stages[si].stall_cond {
                    parts.push(self.emit_pipeline_expr_str(
                        cond,
                        &stage_names,
                        &stage_regs,
                        &port_names,
                    ));
                }

                // Wait-stage FSM busy signal
                if wait_stage_flags[si] {
                    let pfx = stage_names[si].to_lowercase();
                    parts.push(format!("{pfx}_fsm_busy"));
                }

                // Global stall contributes to every stage
                if has_global_stall {
                    parts.push("pipeline_stall".to_string());
                }

                // Backpressure from downstream stage
                if si + 1 < n {
                    let next_prefix = stage_names[si + 1].to_lowercase();
                    parts.push(format!("{next_prefix}_stall"));
                }

                if parts.is_empty() {
                    self.line(&format!("assign {prefix}_stall = 1'b0;"));
                } else {
                    self.line(&format!("assign {prefix}_stall = {};", parts.join(" || ")));
                }
            }
            self.line("");
        }

        // ── Wait-stage FSM busy assignments ─────────────────────────────────
        if has_any_wait_stage {
            for (si, stage) in p.stages.iter().enumerate() {
                if !wait_stage_flags[si] {
                    continue;
                }
                let prefix = stage.name.name.to_lowercase();
                // FSM is busy when not in idle state (state 0)
                self.line(&format!(
                    "assign {prefix}_fsm_busy = ({prefix}_fsm_state != '0);"
                ));
            }
            self.line("");
        }

        // ── Forward mux wires ────────────────────────────────────────────────
        for fwd in &p.forward_directives {
            let dest_str =
                self.emit_pipeline_expr_str(&fwd.dest, &stage_names, &stage_regs, &port_names);
            let src_str =
                self.emit_pipeline_expr_str(&fwd.source, &stage_names, &stage_regs, &port_names);
            let cond_str =
                self.emit_pipeline_expr_str(&fwd.condition, &stage_names, &stage_regs, &port_names);
            self.line(&format!(
                "// Forward: {} from {} when {}",
                dest_str, src_str, cond_str
            ));
        }
        if !p.forward_directives.is_empty() {
            self.line("");
        }

        // ── Identify clock and reset ─────────────────────────────────────────
        let clk_name = p
            .ports
            .iter()
            .find(|pt| matches!(&pt.ty, TypeExpr::Clock(_)))
            .map(|pt| pt.name.name.as_str())
            .unwrap_or("clk");
        let (rst_name, is_async, is_low) = Self::extract_reset_info(&p.ports);
        let ff_sens = Self::ff_sensitivity(clk_name, &rst_name, is_async, is_low);
        let rst_cond = Self::rst_condition(&rst_name, is_low);

        #[derive(Clone)]
        struct PipelineResetEntry {
            stage_idx: usize,
            name: String,
            value: String,
            signal: String,
            is_async: bool,
            is_low: bool,
        }

        let mut reset_entries: Vec<PipelineResetEntry> = Vec::new();
        let mut sync_data_targets =
            vec![std::collections::BTreeSet::<String>::new(); p.stages.len()];
        for (si, stage) in p.stages.iter().enumerate() {
            for item in &stage.body {
                let ModuleBodyItem::RegDecl(r) = item else {
                    continue;
                };
                if let Some((signal, reg_is_async, reg_is_low)) =
                    Self::resolve_pipeline_reg_reset(&r.reset, &p.ports)
                {
                    let value = Self::reset_value_expr(&r.reset)
                        .map(|v| self.emit_expr_str(v))
                        .expect("resolved pipeline reset must have a value");
                    reset_entries.push(PipelineResetEntry {
                        stage_idx: si,
                        name: r.name.name.clone(),
                        value,
                        signal,
                        is_async: reg_is_async,
                        is_low: reg_is_low,
                    });
                    if !reg_is_async {
                        sync_data_targets[si].insert(r.name.name.clone());
                    }
                } else {
                    // `reset none`: it remains clocked data and must continue
                    // updating even while an unrelated reset is asserted.
                    sync_data_targets[si].insert(r.name.name.clone());
                }
            }
        }

        let mut control_targets = vec![std::collections::BTreeSet::<String>::new(); p.stages.len()];
        for targets in &mut control_targets {
            // A stage may explicitly drive its generated valid bit.
            targets.insert("valid_r".to_string());
        }

        // ── Pipeline control registers ───────────────────────────────────────
        // Generated valid/FSM state belongs to the pipeline control reset.
        // User data registers are emitted separately so their own reset/none
        // declarations remain authoritative.
        // arch#845/#846: slice-base hoist temps produced anywhere in this
        // block are module items. The opener goes through `line()`, so
        // `HoistScope::Procedural` splices them immediately above the process.
        self.line("// ── Pipeline control register updates ──");
        self.line(&format!("always_ff @({ff_sens}) begin"));
        self.indent += 1;
        self.line(&format!("if ({rst_cond}) begin"));
        self.indent += 1;
        for (si, stage) in p.stages.iter().enumerate() {
            let prefix = stage.name.name.to_lowercase();
            self.line(&format!("{}_valid_r <= 1'b0;", prefix));
            if wait_stage_flags[si] {
                self.line(&format!("{prefix}_fsm_state <= '0;"));
            }
        }
        self.indent -= 1;
        self.line("end else begin");
        self.indent += 1;
        self.emit_pipeline_stage_updates(
            p,
            &wait_stage_flags,
            has_any_stall,
            &stage_names,
            &stage_regs,
            &port_names,
            &control_targets,
            true,
            true,
        );
        for flush in &p.flush_directives {
            let target_prefix = flush.target_stage.name.to_lowercase();
            let cond_str = self.emit_pipeline_expr_str(
                &flush.condition,
                &stage_names,
                &stage_regs,
                &port_names,
            );
            self.line(&format!("if ({}) begin", cond_str));
            self.indent += 1;
            self.line(&format!("{}_valid_r <= 1'b0;", target_prefix));
            // Reset FSM state on flush for wait-stages
            let flush_si = stage_names
                .iter()
                .position(|n| n.to_lowercase() == target_prefix);
            if let Some(si) = flush_si {
                if wait_stage_flags[si] {
                    self.line(&format!("{target_prefix}_fsm_state <= '0;"));
                }
            }
            self.indent -= 1;
            self.line("end");
        }

        self.indent -= 1;
        self.line("end");

        self.indent -= 1;
        self.line("end");
        self.out.push('\n');

        // ── Synchronous-reset and reset-free stage data ──────────────────────
        if sync_data_targets.iter().any(|s| !s.is_empty()) {
            self.line("// ── Synchronous/reset-free stage data updates ──");
            self.line(&format!("always_ff @(posedge {clk_name}) begin"));
            self.indent += 1;
            self.emit_pipeline_stage_updates(
                p,
                &wait_stage_flags,
                has_any_stall,
                &stage_names,
                &stage_regs,
                &port_names,
                &sync_data_targets,
                false,
                false,
            );

            // A clear flush resets only registers that actually declare a
            // reset value. `reset none` never acquires an implicit clear value.
            self.emit_pipeline_flush_data_resets(
                p,
                &reset_entries
                    .iter()
                    .filter(|r| !r.is_async)
                    .map(|r| (r.stage_idx, r.name.as_str(), r.value.as_str()))
                    .collect::<Vec<_>>(),
                &stage_names,
                &stage_regs,
                &port_names,
            );

            let mut sync_reset_groups: std::collections::BTreeMap<
                (String, bool),
                Vec<&PipelineResetEntry>,
            > = std::collections::BTreeMap::new();
            for entry in reset_entries.iter().filter(|r| !r.is_async) {
                sync_reset_groups
                    .entry((entry.signal.clone(), entry.is_low))
                    .or_default()
                    .push(entry);
            }
            for ((signal, low), entries) in sync_reset_groups {
                let cond = if low { format!("(!{signal})") } else { signal };
                self.line(&format!("if ({cond}) begin"));
                self.indent += 1;
                for entry in entries {
                    let prefix = p.stages[entry.stage_idx].name.name.to_lowercase();
                    self.line(&format!("{prefix}_{} <= {};", entry.name, entry.value));
                }
                self.indent -= 1;
                self.line("end");
            }
            self.indent -= 1;
            self.line("end");
            self.out.push('\n');
        }

        // ── Asynchronous-reset stage data ────────────────────────────────────
        let mut async_reset_groups: std::collections::BTreeMap<
            (String, bool),
            Vec<&PipelineResetEntry>,
        > = std::collections::BTreeMap::new();
        for entry in reset_entries.iter().filter(|r| r.is_async) {
            async_reset_groups
                .entry((entry.signal.clone(), entry.is_low))
                .or_default()
                .push(entry);
        }
        for ((signal, low), entries) in async_reset_groups {
            let edge = if low { "negedge" } else { "posedge" };
            let cond = if low {
                format!("(!{signal})")
            } else {
                signal.clone()
            };
            let mut targets = vec![std::collections::BTreeSet::<String>::new(); p.stages.len()];
            for entry in &entries {
                targets[entry.stage_idx].insert(entry.name.clone());
            }

            self.line(&format!(
                "// ── Asynchronous stage data reset by {signal} ──"
            ));
            self.line(&format!(
                "always_ff @(posedge {clk_name} or {edge} {signal}) begin"
            ));
            self.indent += 1;
            self.line(&format!("if ({cond}) begin"));
            self.indent += 1;
            for entry in &entries {
                let prefix = p.stages[entry.stage_idx].name.name.to_lowercase();
                self.line(&format!("{prefix}_{} <= {};", entry.name, entry.value));
            }
            self.indent -= 1;
            self.line("end else begin");
            self.indent += 1;
            self.emit_pipeline_stage_updates(
                p,
                &wait_stage_flags,
                has_any_stall,
                &stage_names,
                &stage_regs,
                &port_names,
                &targets,
                false,
                false,
            );
            self.emit_pipeline_flush_data_resets(
                p,
                &entries
                    .iter()
                    .map(|r| (r.stage_idx, r.name.as_str(), r.value.as_str()))
                    .collect::<Vec<_>>(),
                &stage_names,
                &stage_regs,
                &port_names,
            );
            self.indent -= 1;
            self.line("end");
            self.indent -= 1;
            self.line("end");
            self.out.push('\n');
        }

        // ── Combinational outputs ────────────────────────────────────────────
        self.line("// ── Combinational outputs ──");
        for (si, stage) in p.stages.iter().enumerate() {
            let prefix = stage.name.name.to_lowercase();
            for item in &stage.body {
                if let ModuleBodyItem::CombBlock(cb) = item {
                    let all_simple = cb.stmts.iter().all(|s| matches!(s, Stmt::Assign(_)));
                    if all_simple {
                        for stmt in &cb.stmts {
                            if let Stmt::Assign(a) = stmt {
                                let val = self.emit_pipeline_stage_expr_str(
                                    &a.value,
                                    &prefix,
                                    si,
                                    &stage_names,
                                    &stage_regs,
                                    &port_names,
                                );
                                let target =
                                    self.emit_pipeline_lhs_str(&a.target, &prefix, &port_names);
                                self.line(&format!("assign {} = {};", target, val));
                            }
                        }
                    } else {
                        // Use always_comb for blocks with if/else or match
                        // (arch#845/#846: hoist temps produced in here are
                        // spliced to module scope by `HoistScope::Procedural`,
                        // same as the stage-update `always_ff` above).
                        self.line("always_comb begin");
                        self.indent += 1;
                        for stmt in &cb.stmts {
                            self.emit_pipeline_comb_stmt(
                                stmt,
                                &prefix,
                                si,
                                &stage_names,
                                &stage_regs,
                                &port_names,
                            );
                        }
                        self.indent -= 1;
                        self.line("end");
                    }
                }
                if let ModuleBodyItem::LetBinding(l) = item {
                    let val = self.emit_pipeline_stage_expr_str(
                        &l.value,
                        &prefix,
                        si,
                        &stage_names,
                        &stage_regs,
                        &port_names,
                    );
                    self.line(&format!("assign {}_{} = {};", prefix, l.name.name, val));
                }
                if let ModuleBodyItem::Inst(inst) = item {
                    self.emit_pipeline_inst(
                        inst,
                        &prefix,
                        si,
                        &stage_names,
                        &stage_regs,
                        &port_names,
                    );
                }
            }
        }

        // ── Assert / cover SVA ───────────────────────────────────────────────
        if !p.asserts.is_empty() {
            let clk = p
                .ports
                .iter()
                .find(|pt| matches!(&pt.ty, TypeExpr::Clock(_)))
                .map(|pt| pt.name.name.clone())
                .unwrap_or_else(|| "clk".to_string());
            self.line("");
            let asserts = p.asserts.clone();
            let pname = p.name.name.clone();
            let rst_active = Codegen::rst_active_from_ports(&p.ports);
            self.emit_asserts_for_construct(&asserts, &pname, &clk, rst_active.as_deref());
        }

        self.indent -= 1;
        self.line("");
        self.line("endmodule");
        self.line("");
        // Skip comments that fall within the pipeline body — they were already
        // incorporated into the SV output or are not meaningful after codegen.
        while self.comment_idx < self.comments.len()
            && self.comments[self.comment_idx].0.start < p.span.end
        {
            self.comment_idx += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_pipeline_stage_updates(
        &mut self,
        p: &PipelineDecl,
        wait_stage_flags: &[bool],
        has_any_stall: bool,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
        target_sets: &[std::collections::BTreeSet<String>],
        emit_control: bool,
        include_logs: bool,
    ) {
        for (si, stage) in p.stages.iter().enumerate() {
            let prefix = stage.name.name.to_lowercase();
            let targets = &target_sets[si];
            if !emit_control && targets.is_empty() {
                continue;
            }

            if wait_stage_flags[si] {
                self.emit_pipeline_wait_stage_ff(
                    stage,
                    &prefix,
                    si,
                    stage_names,
                    stage_regs,
                    port_names,
                    targets,
                    emit_control,
                    include_logs,
                );
                continue;
            }

            if has_any_stall {
                self.line(&format!("if (!{prefix}_stall) begin"));
                self.indent += 1;
            }

            if emit_control {
                if si == 0 {
                    self.line(&format!("{prefix}_valid_r <= 1'b1;"));
                } else {
                    let prev_prefix = p.stages[si - 1].name.name.to_lowercase();
                    if has_any_stall {
                        self.line(&format!(
                            "{prefix}_valid_r <= {prev_prefix}_stall ? 1'b0 : {prev_prefix}_valid_r;"
                        ));
                    } else {
                        self.line(&format!("{prefix}_valid_r <= {prev_prefix}_valid_r;"));
                    }
                }
            }

            for item in &stage.body {
                if let ModuleBodyItem::RegBlock(rb) = item {
                    for stmt in &rb.stmts {
                        self.emit_pipeline_reg_stmt_for_targets(
                            stmt,
                            &prefix,
                            si,
                            stage_names,
                            stage_regs,
                            port_names,
                            targets,
                            include_logs,
                        );
                    }
                }
            }

            if has_any_stall {
                self.indent -= 1;
                self.line("end");
            }
        }
    }

    fn emit_pipeline_flush_data_resets(
        &mut self,
        p: &PipelineDecl,
        reset_entries: &[(usize, &str, &str)],
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) {
        for flush in &p.flush_directives {
            if !flush.clear {
                continue;
            }
            let target_prefix = flush.target_stage.name.to_lowercase();
            let Some(si) = stage_names
                .iter()
                .position(|name| name.to_lowercase() == target_prefix)
            else {
                continue;
            };
            let matching: Vec<(&str, &str)> = reset_entries
                .iter()
                .filter(|(stage_idx, _, _)| *stage_idx == si)
                .map(|(_, name, value)| (*name, *value))
                .collect();
            if matching.is_empty() {
                continue;
            }
            let cond =
                self.emit_pipeline_expr_str(&flush.condition, stage_names, stage_regs, port_names);
            self.line(&format!("if ({cond}) begin"));
            self.indent += 1;
            for (name, value) in matching {
                self.line(&format!("{target_prefix}_{name} <= {value};"));
            }
            self.indent -= 1;
            self.line("end");
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_pipeline_reg_stmt_for_targets(
        &mut self,
        stmt: &Stmt,
        current_prefix: &str,
        current_stage_idx: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
        target_set: &std::collections::BTreeSet<String>,
        include_logs: bool,
    ) {
        let filtered = if include_logs {
            Self::filter_stmt_by_assigned_set_keeping_logs(stmt, target_set, true)
        } else {
            Self::filter_stmt_by_assigned_set(stmt, target_set, true)
        };
        if let Some(filtered) = filtered {
            self.emit_pipeline_reg_stmt(
                &filtered,
                current_prefix,
                current_stage_idx,
                stage_names,
                stage_regs,
                port_names,
            );
        }
    }

    fn resolve_pipeline_reg_reset(
        reset: &RegReset,
        ports: &[PortDecl],
    ) -> Option<(String, bool, bool)> {
        match reset {
            RegReset::None => None,
            RegReset::Explicit(signal, kind, level, _) => Some((
                signal.name.clone(),
                *kind == ResetKind::Async,
                *level == ResetLevel::Low,
            )),
            RegReset::Inherit(signal, _) => ports
                .iter()
                .find(|p| p.name.name == signal.name)
                .and_then(|p| match &p.ty {
                    TypeExpr::Reset(kind, level) => Some((
                        signal.name.clone(),
                        *kind == ResetKind::Async,
                        *level == ResetLevel::Low,
                    )),
                    _ => None,
                }),
        }
    }

    // ── Pipeline wait-stage helpers ─────────────────────────────────────────

    /// Check if a pipeline stage contains `wait until` or `do..until` in its seq block.
    fn stage_has_wait(stage: &StageDecl) -> bool {
        stage.body.iter().any(|item| {
            if let ModuleBodyItem::RegBlock(rb) = item {
                Self::stmts_contain_wait(&rb.stmts)
            } else {
                false
            }
        })
    }

    fn stmts_contain_wait(stmts: &[Stmt]) -> bool {
        stmts.iter().any(|s| match s {
            Stmt::WaitUntil(_, _) | Stmt::DoUntil { .. } => true,
            Stmt::IfElse(ie) => {
                Self::stmts_contain_wait(&ie.then_stmts) || Self::stmts_contain_wait(&ie.else_stmts)
            }
            Stmt::For(f) => Self::stmts_contain_wait(&f.body),
            _ => false,
        })
    }

    /// Count FSM states needed for a wait-stage.
    /// State 0 = idle. Each `wait until` / `do..until` adds one wait state.
    /// Pre-wait assigns and trailing assigns are merged into adjacent states.
    fn count_wait_fsm_states(stage: &StageDecl) -> usize {
        let mut wait_count = 0;
        for item in &stage.body {
            if let ModuleBodyItem::RegBlock(rb) = item {
                for s in &rb.stmts {
                    match s {
                        Stmt::WaitUntil(_, _) | Stmt::DoUntil { .. } => {
                            wait_count += 1;
                        }
                        _ => {}
                    }
                }
            }
        }
        wait_count + 1 // +1 for idle state 0
    }

    /// Emit the always_ff logic for a wait-stage: FSM transitions + register updates.
    ///
    /// State 0 is idle: checks upstream valid, fast-paths if wait condition already met.
    /// Wait states loop until their condition is satisfied, then advance.
    /// Trailing assigns execute when the last wait condition fires, returning to idle.
    #[allow(clippy::too_many_arguments)]
    fn emit_pipeline_wait_stage_ff(
        &mut self,
        stage: &StageDecl,
        prefix: &str,
        si: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
        target_set: &std::collections::BTreeSet<String>,
        emit_control: bool,
        include_logs: bool,
    ) {
        // Collect seq stmts from the stage's RegBlock
        let mut seq_stmts: &[Stmt] = &[];
        for item in &stage.body {
            if let ModuleBodyItem::RegBlock(rb) = item {
                seq_stmts = &rb.stmts;
                break;
            }
        }

        // Partition into groups: [pre-wait assigns, wait, post-wait assigns, wait, ...]
        // Each wait creates a wait-state. Pre-wait assigns execute on entry.
        // Trailing assigns execute when the last wait completes.
        struct WaitGroup<'a> {
            pre_assigns: Vec<&'a Stmt>,  // assigns before the wait
            cond: &'a Expr,              // wait condition
            hold_assigns: Vec<&'a Stmt>, // do..until body (empty for wait until)
        }

        let mut groups: Vec<WaitGroup> = Vec::new();
        let mut cur_assigns: Vec<&Stmt> = Vec::new();

        for stmt in seq_stmts {
            match stmt {
                Stmt::WaitUntil(cond, _) => {
                    groups.push(WaitGroup {
                        pre_assigns: std::mem::take(&mut cur_assigns),
                        cond,
                        hold_assigns: Vec::new(),
                    });
                }
                Stmt::DoUntil { body, cond, .. } => {
                    groups.push(WaitGroup {
                        pre_assigns: std::mem::take(&mut cur_assigns),
                        cond,
                        hold_assigns: body.iter().collect(),
                    });
                }
                other => {
                    cur_assigns.push(other);
                }
            }
        }
        let trailing = std::mem::take(&mut cur_assigns);

        let upstream_valid = if si > 0 {
            format!("{}_valid_r", stage_names[si - 1].to_lowercase())
        } else {
            "1'b1".to_string()
        };

        // For each wait group, we generate:
        //   - State N (wait): loops checking condition; on true, runs trailing/next pre-assigns
        // State 0 is special: checks upstream valid, fast-paths.
        // Total states = 1 (idle) + number of wait groups
        let n_states = 1 + groups.len();
        let bits = crate::width::index_width(n_states as u64) as usize;

        self.line(&format!("// Wait-stage FSM: {prefix}"));
        // `unique case`: pipeline wait-stage state register is exclusive
        // by construction. Lets yosys-slang emit a parallel mux.
        self.line(&format!("unique case ({prefix}_fsm_state)"));
        self.indent += 1;

        // State 0: idle — check upstream valid, optionally fast-path first wait
        self.line(&format!("{bits}'d0: begin"));
        self.indent += 1;
        if let Some(g) = groups.first() {
            let cond = self.emit_pipeline_stage_expr_str(
                g.cond,
                prefix,
                si,
                stage_names,
                stage_regs,
                port_names,
            );

            // Idle means the local FSM is free, but a previous result may
            // still be blocked downstream. Consume it only on an advance.
            // An upstream wait can also leave a bubble on this edge.
            let transfer = if si == 0 {
                format!("!{prefix}_stall")
            } else {
                let prev = stage_names[si - 1].to_lowercase();
                format!("{upstream_valid} && !{prev}_stall")
            };
            if emit_control {
                self.line(&format!("if (!{prefix}_stall) {prefix}_valid_r <= 1'b0;"));
            }
            self.line(&format!("if ({transfer}) begin"));
            self.indent += 1;
            for a in &g.pre_assigns {
                self.emit_pipeline_reg_stmt_for_targets(
                    a,
                    prefix,
                    si,
                    stage_names,
                    stage_regs,
                    port_names,
                    target_set,
                    include_logs,
                );
            }
            // Fast path: condition already met
            self.line(&format!("if ({cond}) begin"));
            self.indent += 1;
            if groups.len() == 1 {
                // Only one wait group: run trailing assigns and stay idle
                for a in &trailing {
                    self.emit_pipeline_reg_stmt_for_targets(
                        a,
                        prefix,
                        si,
                        stage_names,
                        stage_regs,
                        port_names,
                        target_set,
                        include_logs,
                    );
                }
                // Propagate valid
                if emit_control {
                    self.line(&format!("{prefix}_valid_r <= {upstream_valid};"));
                }
            } else {
                // Multiple wait groups: fast-path from idle straight into the
                // second wait group, so it must run that group's pre-assigns
                // here too (mirrors the state N -> N+1 edge below) — otherwise
                // any inter-wait assignment between the first and second wait
                // is silently dropped whenever the first wait's condition is
                // already true on dispatch (see issue #590).
                let next_g = &groups[1];
                for a in &next_g.pre_assigns {
                    self.emit_pipeline_reg_stmt_for_targets(
                        a,
                        prefix,
                        si,
                        stage_names,
                        stage_regs,
                        port_names,
                        target_set,
                        include_logs,
                    );
                }
                // Advance to next wait state
                if emit_control {
                    self.line(&format!("{prefix}_fsm_state <= {bits}'d2;"));
                }
            }
            self.indent -= 1;
            self.line("end else begin");
            self.indent += 1;
            // Slow path: enter wait state 1
            if emit_control {
                self.line(&format!("{prefix}_fsm_state <= {bits}'d1;"));
            }
            for a in &g.hold_assigns {
                self.emit_pipeline_reg_stmt_for_targets(
                    a,
                    prefix,
                    si,
                    stage_names,
                    stage_regs,
                    port_names,
                    target_set,
                    include_logs,
                );
            }
            self.indent -= 1;
            self.line("end");
            self.indent -= 1;
            self.line("end");
        }
        self.indent -= 1;
        self.line("end");

        // States 1..N: wait states (one per wait group)
        for (gi, g) in groups.iter().enumerate() {
            let state_num = gi + 1;
            self.line(&format!("{bits}'d{state_num}: begin"));
            self.indent += 1;

            let cond = self.emit_pipeline_stage_expr_str(
                g.cond,
                prefix,
                si,
                stage_names,
                stage_regs,
                port_names,
            );

            // Emit hold assigns (for do..until, every cycle)
            for a in &g.hold_assigns {
                self.emit_pipeline_reg_stmt_for_targets(
                    a,
                    prefix,
                    si,
                    stage_names,
                    stage_regs,
                    port_names,
                    target_set,
                    include_logs,
                );
            }

            self.line(&format!("if ({cond}) begin"));
            self.indent += 1;

            let is_last = gi + 1 >= groups.len();
            if is_last {
                // Last wait: run trailing assigns, return to idle
                for a in &trailing {
                    self.emit_pipeline_reg_stmt_for_targets(
                        a,
                        prefix,
                        si,
                        stage_names,
                        stage_regs,
                        port_names,
                        target_set,
                        include_logs,
                    );
                }
                if emit_control {
                    self.line(&format!("{prefix}_fsm_state <= '0;"));
                    self.line(&format!("{prefix}_valid_r <= 1'b1;"));
                }
            } else {
                // Not last: run next group's pre-assigns, advance to next wait state
                let next_g = &groups[gi + 1];
                for a in &next_g.pre_assigns {
                    self.emit_pipeline_reg_stmt_for_targets(
                        a,
                        prefix,
                        si,
                        stage_names,
                        stage_regs,
                        port_names,
                        target_set,
                        include_logs,
                    );
                }
                if emit_control {
                    self.line(&format!("{prefix}_fsm_state <= {bits}'d{};", state_num + 1));
                }
            }

            self.indent -= 1;
            self.line("end");

            self.indent -= 1;
            self.line("end");
        }

        // Default case
        self.line("default: begin");
        self.indent += 1;
        if emit_control {
            self.line(&format!("{prefix}_fsm_state <= '0;"));
        }
        self.indent -= 1;
        self.line("end");

        self.indent -= 1;
        self.line("endcase");
    }

    /// Emit a register statement with pipeline name rewriting.
    fn emit_pipeline_reg_stmt(
        &mut self,
        stmt: &Stmt,
        current_prefix: &str,
        current_stage_idx: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) {
        match stmt {
            Stmt::Assign(a) => {
                let target = self.emit_pipeline_lhs_str(&a.target, current_prefix, port_names);
                let val = self.emit_pipeline_stage_expr_str(
                    &a.value,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                self.line(&format!("{} <= {};", target, val));
            }
            Stmt::IfElse(ie) => {
                self.emit_pipeline_reg_if_else(
                    ie,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                    false,
                );
            }
            Stmt::Match(m) => {
                self.emit_pipeline_reg_match(
                    m,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
            }
            Stmt::Log(l) => {
                self.emit_pipeline_log_stmt(
                    l,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
            }
            Stmt::For(f) => {
                let var = &f.var.name;
                match &f.range {
                    ForRange::Range(rs, re) => {
                        let start = self.emit_expr_str(rs);
                        let end = self.emit_expr_str(re);
                        self.line(&format!(
                            "for (int {var} = {start}; {var} <= {end}; {var}++) begin"
                        ));
                        self.indent += 1;
                        for s in &f.body {
                            self.emit_pipeline_reg_stmt(
                                s,
                                current_prefix,
                                current_stage_idx,
                                stage_names,
                                stage_regs,
                                port_names,
                            );
                        }
                        self.indent -= 1;
                        self.line("end");
                    }
                    ForRange::ValueList(vals) => {
                        for v in vals {
                            let val = self.emit_expr_str(v);
                            self.line(&format!(
                                "for (int {var} = {val}; {var} == {val}; {var}++) begin"
                            ));
                            self.indent += 1;
                            for s in &f.body {
                                self.emit_pipeline_reg_stmt(
                                    s,
                                    current_prefix,
                                    current_stage_idx,
                                    stage_names,
                                    stage_regs,
                                    port_names,
                                );
                            }
                            self.indent -= 1;
                            self.line("end");
                        }
                    }
                }
            }
            Stmt::Init(_) => {
                unreachable!("Stmt::Init should not appear in pipeline reg stmt context")
            }
            Stmt::WaitUntil(_, _) | Stmt::DoUntil { .. } => {
                // Pipeline wait-stages handled separately by pipeline codegen
                unreachable!("WaitUntil/DoUntil handled by pipeline stage codegen, not emit_pipeline_reg_stmt")
            }
        }
    }

    /// Rewrite a LHS expression (assignment target) with pipeline prefixing.
    fn emit_pipeline_lhs_str(
        &self,
        expr: &Expr,
        current_prefix: &str,
        port_names: &std::collections::HashSet<String>,
    ) -> String {
        match &expr.kind {
            ExprKind::Ident(name) => {
                if port_names.contains(name) {
                    name.clone()
                } else {
                    format!("{}_{}", current_prefix, name)
                }
            }
            ExprKind::Index(base, idx) => format!(
                "{}[{}]",
                self.emit_pipeline_lhs_str(base, current_prefix, port_names),
                self.emit_expr_str(idx)
            ),
            ExprKind::BitSlice(base, hi, lo) => {
                let base = self.emit_pipeline_lhs_str(base, current_prefix, port_names);
                if let Some(width) = Self::try_indexed_part_select(hi, lo) {
                    format!("{base}[{} +: {width}]", self.emit_expr_str(lo))
                } else {
                    format!(
                        "{base}[{}:{}]",
                        self.emit_expr_str(hi),
                        self.emit_expr_str(lo)
                    )
                }
            }
            ExprKind::PartSelect(base, start, width, up) => {
                let op = if *up { "+:" } else { "-:" };
                format!(
                    "{}[{} {op} {}]",
                    self.emit_pipeline_lhs_str(base, current_prefix, port_names),
                    self.emit_expr_str(start),
                    self.emit_expr_str(width)
                )
            }
            _ => self.emit_lvalue_str(expr),
        }
    }

    /// Collect all unique comb assign targets from a list of comb statements (recursive).
    fn collect_comb_targets(stmts: &[Stmt]) -> Vec<String> {
        let mut targets = Vec::new();
        for stmt in stmts {
            match stmt {
                Stmt::Assign(a) => {
                    if let ExprKind::Ident(name) = &a.target.kind {
                        if !targets.contains(name) {
                            targets.push(name.clone());
                        }
                    }
                }
                Stmt::IfElse(ie) => {
                    for t in Self::collect_comb_targets(&ie.then_stmts) {
                        if !targets.contains(&t) {
                            targets.push(t);
                        }
                    }
                    for t in Self::collect_comb_targets(&ie.else_stmts) {
                        if !targets.contains(&t) {
                            targets.push(t);
                        }
                    }
                }
                Stmt::Match(m) => {
                    for arm in &m.arms {
                        for t in Self::collect_comb_targets(&arm.body) {
                            if !targets.contains(&t) {
                                targets.push(t);
                            }
                        }
                    }
                }
                Stmt::Log(_) => {}
                Stmt::For(f) => {
                    for s in &f.body {
                        if let Stmt::Assign(a) = s {
                            if let ExprKind::Ident(name) = &a.target.kind {
                                if !targets.contains(name) {
                                    targets.push(name.clone());
                                }
                            }
                        }
                    }
                }
                Stmt::Init(_) | Stmt::WaitUntil(..) | Stmt::DoUntil { .. } => {
                    unreachable!("seq-only Stmt variant inside comb-context walker");
                }
            }
        }
        targets
    }

    /// Resolve the type of an inst output wire by finding which register reads it
    /// in the stage's seq block (e.g. `alu_result <= alu_out` → use alu_result's type).
    /// Substitute `params` into every Ident expression appearing in
    /// width / size sub-expressions of `ty`. Used when copying an inst's
    /// port type onto a parent-scope wire so that param refs scoped to
    /// the inst's source module are rewritten to the parent-scope
    /// expressions supplied at inst time (or the source's defaults).
    fn substitute_params_in_type(
        ty: &TypeExpr,
        params: &std::collections::HashMap<String, Expr>,
    ) -> TypeExpr {
        match ty {
            TypeExpr::UInt(w) => {
                TypeExpr::UInt(Box::new(Self::substitute_params_in_expr(w, params)))
            }
            TypeExpr::SInt(w) => {
                TypeExpr::SInt(Box::new(Self::substitute_params_in_expr(w, params)))
            }
            TypeExpr::Vec(inner, n) => TypeExpr::Vec(
                Box::new(Self::substitute_params_in_type(inner, params)),
                Box::new(Self::substitute_params_in_expr(n, params)),
            ),
            other => other.clone(),
        }
    }

    fn substitute_params_in_expr(
        e: &Expr,
        params: &std::collections::HashMap<String, Expr>,
    ) -> Expr {
        let kind = match &e.kind {
            ExprKind::Ident(name) => {
                if let Some(replacement) = params.get(name) {
                    return replacement.clone();
                }
                ExprKind::Ident(name.clone())
            }
            ExprKind::Binary(op, l, r) => ExprKind::Binary(
                op.clone(),
                Box::new(Self::substitute_params_in_expr(l, params)),
                Box::new(Self::substitute_params_in_expr(r, params)),
            ),
            ExprKind::Unary(op, x) => ExprKind::Unary(
                op.clone(),
                Box::new(Self::substitute_params_in_expr(x, params)),
            ),
            other => other.clone(),
        };
        Expr {
            kind,
            span: e.span,
            parenthesized: e.parenthesized,
        }
    }

    fn resolve_inst_wire_type_from_consumers(
        wire_name: &str,
        body: &[ModuleBodyItem],
        regs: &[(String, String, String)],
    ) -> Option<String> {
        for item in body {
            if let ModuleBodyItem::RegBlock(rb) = item {
                for stmt in &rb.stmts {
                    if let Stmt::Assign(a) = stmt {
                        // Check if RHS references the wire name
                        if let ExprKind::Ident(rhs) = &a.value.kind {
                            if rhs == wire_name {
                                // LHS is the register — find its type
                                if let ExprKind::Ident(lhs) = &a.target.kind {
                                    if let Some(r) = regs.iter().find(|(rn, _, _)| rn == lhs) {
                                        return Some(r.1.clone());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        None
    }

    /// Resolve the type of a comb wire by inspecting assignment sources.
    /// Looks for known registers (local or cross-stage) in assignment RHS.
    /// arch#1115: declared SV `logic` type of an implicit stage comb wire,
    /// inferred from the *consumer* register that reads it in a `seq` block
    /// (`reg_lhs <= target`). Used as a fallback when
    /// `resolve_comb_wire_type` can't type the wire from its RHS (e.g. an
    /// arithmetic RHS). Mirrors the sim emitter's `consumer_ty`
    /// (`src/sim_codegen/pipeline.rs`), so native sim and SV size the wire
    /// identically — the whole point, since the two previously diverged
    /// (sim sized via the consumer, SV fell back to a 1-bit `logic`).
    fn resolve_comb_wire_type_from_consumer(
        &self,
        target: &str,
        stage: &StageDecl,
    ) -> Option<String> {
        for item in &stage.body {
            let ModuleBodyItem::RegBlock(rb) = item else {
                continue;
            };
            for stmt in &rb.stmts {
                let Stmt::Assign(a) = stmt else { continue };
                let ExprKind::Ident(rhs) = &a.value.kind else {
                    continue;
                };
                if rhs != target {
                    continue;
                }
                let ExprKind::Ident(reg_lhs) = &a.target.kind else {
                    continue;
                };
                for item2 in &stage.body {
                    if let ModuleBodyItem::RegDecl(r) = item2 {
                        if r.name.name == *reg_lhs {
                            return Some(self.emit_logic_type_str(&r.ty));
                        }
                    }
                }
            }
        }
        None
    }

    fn resolve_comb_wire_type(
        target: &str,
        stmts: &[Stmt],
        current_stage_idx: usize,
        stage_regs: &[Vec<(String, String, String)>],
        stage_names: &[&str],
    ) -> Option<String> {
        for stmt in stmts {
            match stmt {
                Stmt::Assign(a) if matches!(&a.target.kind, ExprKind::Ident(n) if n == target) => {
                    // Check if RHS is a bare identifier (local register)
                    if let ExprKind::Ident(name) = &a.value.kind {
                        if let Some(r) = stage_regs[current_stage_idx]
                            .iter()
                            .find(|(rn, _, _)| rn == name)
                        {
                            return Some(r.1.clone());
                        }
                    }
                    // Check if RHS is a cross-stage reference: Stage.signal
                    if let ExprKind::FieldAccess(base, field) = &a.value.kind {
                        if let ExprKind::Ident(base_name) = &base.kind {
                            if let Some(si) = stage_names.iter().position(|&sn| sn == base_name) {
                                if let Some(r) =
                                    stage_regs[si].iter().find(|(rn, _, _)| rn == &field.name)
                                {
                                    return Some(r.1.clone());
                                }
                            }
                        }
                    }
                }
                Stmt::IfElse(ie) => {
                    if let Some(ty) = Self::resolve_comb_wire_type(
                        target,
                        &ie.then_stmts,
                        current_stage_idx,
                        stage_regs,
                        stage_names,
                    ) {
                        return Some(ty);
                    }
                    if let Some(ty) = Self::resolve_comb_wire_type(
                        target,
                        &ie.else_stmts,
                        current_stage_idx,
                        stage_regs,
                        stage_names,
                    ) {
                        return Some(ty);
                    }
                }
                Stmt::Match(m) => {
                    for arm in &m.arms {
                        if let Some(ty) = Self::resolve_comb_wire_type(
                            target,
                            &arm.body,
                            current_stage_idx,
                            stage_regs,
                            stage_names,
                        ) {
                            return Some(ty);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Emit a comb statement within a pipeline stage context (inside always_comb).
    /// Handles Assign, IfElse with pipeline name rewriting.
    fn emit_pipeline_comb_stmt(
        &mut self,
        stmt: &Stmt,
        current_prefix: &str,
        current_stage_idx: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) {
        match stmt {
            Stmt::Assign(a) => {
                let val = self.emit_pipeline_stage_expr_str(
                    &a.value,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                let target = self.emit_pipeline_lhs_str(&a.target, current_prefix, port_names);
                self.line(&format!("{} = {};", target, val));
            }
            Stmt::IfElse(ie) => {
                self.emit_pipeline_comb_if_else(
                    ie,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                    false,
                );
            }
            Stmt::Match(m) => {
                self.emit_pipeline_comb_match(
                    m,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
            }
            Stmt::Log(l) => {
                self.emit_pipeline_log_stmt(
                    l,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
            }
            Stmt::For(f) => {
                self.emit_for_loop_sv(f, |s, stmt| {
                    s.emit_pipeline_comb_stmt(
                        stmt,
                        current_prefix,
                        current_stage_idx,
                        stage_names,
                        stage_regs,
                        port_names,
                    );
                });
            }
            Stmt::Init(_) | Stmt::WaitUntil(..) | Stmt::DoUntil { .. } => {
                unreachable!("seq-only Stmt variant inside comb-context walker")
            }
        }
    }

    fn emit_pipeline_comb_match(
        &mut self,
        m: &MatchStmt,
        current_prefix: &str,
        current_stage_idx: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) {
        let scrut = self.emit_pipeline_stage_expr_str(
            &m.scrutinee,
            current_prefix,
            current_stage_idx,
            stage_names,
            stage_regs,
            port_names,
        );
        let u = if m.unique { "unique " } else { "" };
        self.line(&format!("{}case ({})", u, scrut));
        self.indent += 1;
        for arm in &m.arms {
            let pat = self.emit_pattern(&arm.pattern);
            self.line(&format!("{}: begin", pat));
            self.indent += 1;
            for s in &arm.body {
                self.emit_pipeline_comb_stmt(
                    s,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
            }
            self.indent -= 1;
            self.line("end");
        }
        self.indent -= 1;
        self.line("endcase");
    }

    /// Emit a `log(...)` statement inside a pipeline stage `seq`/`comb` block.
    /// Identical in shape to the module-scope `emit_log_stmt`, except every
    /// argument is rendered through `emit_pipeline_stage_expr_str` so a stage
    /// register reference (`acc`) is stage-prefixed (`s0_acc`) rather than left
    /// as a bare module-scope identifier. The generic emitter uses
    /// `emit_expr_str`, which carries no stage context, so a stage-reg arg came
    /// out as an undefined net — `$display(... acc ...)` with no `acc` at module
    /// scope, which Verilator rejects ("Can't find definition of variable
    /// 'acc'"). Both the simple-stage and wait-stage control-process paths route
    /// their logs here. Fixes the SV half of #1131 (the sim half — the log being
    /// dropped entirely by the native pipeline sim — is fixed separately in
    /// `sim_codegen/pipeline.rs`).
    ///
    /// Known remaining gap (#1131): the per-module verbosity/file-descriptor
    /// scaffold (`integer _arch_verbosity`, its `$value$plusargs` seed, and the
    /// `_log_fd_*` open) is emitted by the module backend only
    /// (`codegen/module.rs`). A `pipeline` never emits it, so a non-`Always`
    /// level (`if (_arch_verbosity >= N) …`) or a file `log`
    /// (`$fwrite(_log_fd_*, …)`) here still references an undeclared net. The
    /// argument is now stage-correct for every level; only `log(Always, …)` to
    /// stdout is fully compilable in a pipeline until that scaffold is shared.
    #[allow(clippy::too_many_arguments)]
    fn emit_pipeline_log_stmt(
        &mut self,
        l: &LogStmt,
        current_prefix: &str,
        current_stage_idx: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) {
        let args_str: String = l
            .args
            .iter()
            .map(|a| {
                format!(
                    ", {}",
                    self.emit_pipeline_stage_expr_str(
                        a,
                        current_prefix,
                        current_stage_idx,
                        stage_names,
                        stage_regs,
                        port_names,
                    )
                )
            })
            .collect();
        let stmt = if let Some(ref path) = l.file {
            let fd_name = Self::log_fd_name(path);
            format!(
                "$fwrite({}, \"[%0t][{}][{}] {}\\n\", $time{});",
                fd_name,
                l.level.name(),
                l.tag,
                l.fmt,
                args_str
            )
        } else {
            format!(
                "$display(\"[%0t][{}][{}] {}\", $time{});",
                l.level.name(),
                l.tag,
                l.fmt,
                args_str
            )
        };
        self.line("// synopsys translate_off");
        if l.level == LogLevel::Always {
            self.line(&stmt);
        } else {
            self.line(&format!(
                "if (_arch_verbosity >= {}) {}",
                l.level.value(),
                stmt
            ));
        }
        self.line("// synopsys translate_on");
    }

    /// Emit a `match` statement inside a pipeline stage `seq` block (inside an
    /// `always_ff`). Structurally identical to `emit_pipeline_comb_match`,
    /// except the arm bodies recurse through `emit_pipeline_reg_stmt` so each
    /// assignment uses `<=` (non-blocking) rather than `=`. Mirrors the
    /// `emit_pipeline_comb_if_else` / `emit_pipeline_reg_if_else` split.
    ///
    /// Before #1112 this arm of `emit_pipeline_reg_stmt` was an MVP stub that
    /// silently dropped the match — the stage register stayed stuck at its
    /// reset value and the sim/SV output diverged from intent. The comb/seq
    /// pipeline-stage emitters are near-duplicates; consolidating them is
    /// tracked by #1125.
    fn emit_pipeline_reg_match(
        &mut self,
        m: &MatchStmt,
        current_prefix: &str,
        current_stage_idx: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) {
        let scrut = self.emit_pipeline_stage_expr_str(
            &m.scrutinee,
            current_prefix,
            current_stage_idx,
            stage_names,
            stage_regs,
            port_names,
        );
        let u = if m.unique { "unique " } else { "" };
        self.line(&format!("{}case ({})", u, scrut));
        self.indent += 1;
        for arm in &m.arms {
            let pat = self.emit_pattern(&arm.pattern);
            self.line(&format!("{}: begin", pat));
            self.indent += 1;
            for s in &arm.body {
                self.emit_pipeline_reg_stmt(
                    s,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
            }
            self.indent -= 1;
            self.line("end");
        }
        self.indent -= 1;
        self.line("endcase");
    }

    fn emit_pipeline_reg_if_else(
        &mut self,
        ie: &IfElse,
        current_prefix: &str,
        current_stage_idx: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
        is_chain: bool,
    ) {
        let cond = self.emit_pipeline_stage_expr_str(
            &ie.cond,
            current_prefix,
            current_stage_idx,
            stage_names,
            stage_regs,
            port_names,
        );
        if is_chain {
            self.line(&format!("end else if ({}) begin", cond));
        } else {
            self.line(&format!("if ({}) begin", cond));
        }
        self.indent += 1;
        for s in &ie.then_stmts {
            self.emit_pipeline_reg_stmt(
                s,
                current_prefix,
                current_stage_idx,
                stage_names,
                stage_regs,
                port_names,
            );
        }
        self.indent -= 1;
        if ie.else_stmts.len() == 1 {
            if let Stmt::IfElse(nested) = &ie.else_stmts[0] {
                self.emit_pipeline_reg_if_else(
                    nested,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                    true,
                );
                return;
            }
        }
        if !ie.else_stmts.is_empty() {
            self.line("end else begin");
            self.indent += 1;
            for s in &ie.else_stmts {
                self.emit_pipeline_reg_stmt(
                    s,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
            }
            self.indent -= 1;
        }
        self.line("end");
    }

    fn emit_pipeline_comb_if_else(
        &mut self,
        ie: &IfElse,
        current_prefix: &str,
        current_stage_idx: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
        is_chain: bool,
    ) {
        let cond = self.emit_pipeline_stage_expr_str(
            &ie.cond,
            current_prefix,
            current_stage_idx,
            stage_names,
            stage_regs,
            port_names,
        );
        if is_chain {
            self.line(&format!("end else if ({}) begin", cond));
        } else {
            self.line(&format!("if ({}) begin", cond));
        }
        self.indent += 1;
        for s in &ie.then_stmts {
            self.emit_pipeline_comb_stmt(
                s,
                current_prefix,
                current_stage_idx,
                stage_names,
                stage_regs,
                port_names,
            );
        }
        self.indent -= 1;
        if ie.else_stmts.len() == 1 {
            if let Stmt::IfElse(nested) = &ie.else_stmts[0] {
                self.emit_pipeline_comb_if_else(
                    nested,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                    true,
                );
                return;
            }
        }
        if !ie.else_stmts.is_empty() {
            self.line("end else begin");
            self.indent += 1;
            for s in &ie.else_stmts {
                self.emit_pipeline_comb_stmt(
                    s,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
            }
            self.indent -= 1;
        }
        self.line("end");
    }

    /// arch#845: emit the *base* of a `BitSlice`/`PartSelect` inside a
    /// pipeline stage, hoisting it to an `arch_idx_base_<n>` temp when the
    /// base is one of the kinds no SV frontend accepts a select on
    /// (`Concat`/`Repeat` — arch#807; `FunctionCall`/`MethodCall` —
    /// arch#810). Before this, the pipeline emitters sliced the base bare,
    /// so both of those fixes were inert inside a `pipeline` and
    /// `arch build` emitted e.g. `s0_cap <= 8'(w)[5:2];`, which Verilator
    /// *and* Icarus reject outright.
    ///
    /// The hoist itself is `hoist_slice_base_in` (mod.rs) — shared with the
    /// module/fsm emitters, including the runtime-`for`-loop-variable bail
    /// — parameterized here with this emitter's stage-prefix rewriting so
    /// the temp's RHS and width name signals that exist in the emitted SV.
    /// `None` (a directly selectable base, or the loop-var bail) falls back
    /// to the prior bare emission.
    ///
    /// *Placement* of the temp needs nothing pipeline-specific: `line()`'s
    /// `HoistScope` (arch#846) keys on the SV block being emitted, not on
    /// which emitter queued the temp, so a temp queued from inside the
    /// stage-update `always_ff` or a stage `comb`'s `always_comb` is
    /// spliced out to module scope automatically.
    fn emit_pipeline_slice_base_str(
        &self,
        base: &Expr,
        current_prefix: &str,
        current_stage_idx: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) -> String {
        let emit = |e: &Expr| {
            self.emit_pipeline_stage_expr_str(
                e,
                current_prefix,
                current_stage_idx,
                stage_names,
                stage_regs,
                port_names,
            )
        };
        let signal_width = |e: &Expr| self.pipeline_signal_width_str(e, Some(current_stage_idx));
        self.hoist_slice_base_in(base, &emit, &signal_width)
            .unwrap_or_else(|| emit(base))
    }

    /// arch#845: `emit_pipeline_slice_base_str` for the stage-agnostic
    /// emitter — same hoist, no current-stage hint (ports and explicit
    /// `Stage.field` reads only).
    fn emit_pipeline_top_slice_base_str(
        &self,
        base: &Expr,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) -> String {
        let emit = |e: &Expr| self.emit_pipeline_expr_str(e, stage_names, stage_regs, port_names);
        let signal_width = |e: &Expr| self.pipeline_signal_width_str(e, None);
        self.hoist_slice_base_in(base, &emit, &signal_width)
            .unwrap_or_else(|| emit(base))
    }

    fn emit_pipeline_stage_index_str(
        &self,
        base: &Expr,
        idx: &Expr,
        preserve_signed_element: bool,
        current_prefix: &str,
        current_stage_idx: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) -> String {
        let unwrapped = Self::unwrap_reinterpret_cast(base);
        let emitted_base = if let ExprKind::Index(inner_base, inner_idx) = &unwrapped.kind {
            self.emit_pipeline_stage_index_str(
                inner_base,
                inner_idx,
                false,
                current_prefix,
                current_stage_idx,
                stage_names,
                stage_regs,
                port_names,
            )
        } else {
            self.emit_pipeline_stage_expr_str(
                unwrapped,
                current_prefix,
                current_stage_idx,
                stage_names,
                stage_regs,
                port_names,
            )
        };
        let index = self.emit_pipeline_stage_expr_str(
            idx,
            current_prefix,
            current_stage_idx,
            stage_names,
            stage_regs,
            port_names,
        );
        let selected = format!("{emitted_base}[{index}]");
        if preserve_signed_element
            && self.pipeline_stage_index_result_is_sint(base, current_stage_idx)
        {
            format!("$signed({selected})")
        } else {
            selected
        }
    }

    fn emit_pipeline_index_str(
        &self,
        base: &Expr,
        idx: &Expr,
        preserve_signed_element: bool,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) -> String {
        let unwrapped = Self::unwrap_reinterpret_cast(base);
        let emitted_base = if let ExprKind::Index(inner_base, inner_idx) = &unwrapped.kind {
            self.emit_pipeline_index_str(
                inner_base,
                inner_idx,
                false,
                stage_names,
                stage_regs,
                port_names,
            )
        } else {
            self.emit_pipeline_expr_str(unwrapped, stage_names, stage_regs, port_names)
        };
        let index = self.emit_pipeline_expr_str(idx, stage_names, stage_regs, port_names);
        let selected = format!("{emitted_base}[{index}]");
        if preserve_signed_element && self.index_result_is_sint(base) {
            format!("$signed({selected})")
        } else {
            selected
        }
    }

    /// Emit an expression within a specific stage context (knows which stage it's in,
    /// so bare identifiers that are stage registers get prefixed).
    fn emit_pipeline_stage_expr_str(
        &self,
        expr: &Expr,
        current_prefix: &str,
        current_stage_idx: usize,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) -> String {
        match &expr.kind {
            ExprKind::FieldAccess(base, field) => {
                if let ExprKind::Ident(base_name) = &base.kind {
                    if let Some(si) = stage_names.iter().position(|&sn| sn == base_name) {
                        let prefix = stage_names[si].to_lowercase();
                        return format!("{}_{}", prefix, field.name);
                    }
                }
                let b = self.emit_pipeline_stage_expr_str(
                    base,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                format!("{}.{}", b, field.name)
            }
            ExprKind::Ident(name) => {
                if port_names.contains(name) {
                    return name.clone();
                }
                // Check if it's a register in the current stage
                if let Some(regs) = stage_regs.get(current_stage_idx) {
                    if regs.iter().any(|(rn, _, _)| rn == name) {
                        return format!("{}_{}", current_prefix, name);
                    }
                }
                // Compiler-generated stage signals (valid_r)
                if name == "valid_r" {
                    return format!("{}_valid_r", current_prefix);
                }
                name.clone()
            }
            ExprKind::Binary(op, lhs, rhs) => {
                let l = self.emit_pipeline_stage_expr_str(
                    lhs,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                let r = self.emit_pipeline_stage_expr_str(
                    rhs,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                // Float operands dispatch to the emitted helper functions
                // (mirrors the main emitter's Binary arm; resolution walks
                // pipeline ports / stage regs / cross-stage refs).
                if let Some(fmt) = self
                    .expr_float_fmt(lhs)
                    .or_else(|| self.expr_float_fmt(rhs))
                {
                    let fop = match op {
                        BinOp::Add => Some("add"),
                        BinOp::Sub => Some("sub"),
                        BinOp::Mul => Some("mul"),
                        BinOp::Eq => Some("eq"),
                        BinOp::Neq => Some("ne"),
                        BinOp::Lt => Some("lt"),
                        BinOp::Gt => Some("gt"),
                        BinOp::Lte => Some("le"),
                        BinOp::Gte => Some("ge"),
                        _ => None,
                    };
                    if let Some(fop) = fop {
                        self.fp_helpers_used.set(true);
                        return format!("arch_{fmt}_{fop}({l}, {r})");
                    }
                }
                if *op == BinOp::Implies {
                    return format!("({l} |-> {r})");
                }
                if *op == BinOp::ImpliesNext {
                    return format!("({l} |=> {r})");
                }
                let op_str = match op {
                    BinOp::Add | BinOp::AddWrap => "+",
                    BinOp::Sub | BinOp::SubWrap => "-",
                    BinOp::Mul | BinOp::MulWrap => "*",
                    BinOp::Div => "/",
                    BinOp::Mod => "%",
                    BinOp::Eq => "==",
                    BinOp::Neq => "!=",
                    BinOp::Lt => "<",
                    BinOp::Gt => ">",
                    BinOp::Lte => "<=",
                    BinOp::Gte => ">=",
                    BinOp::And => "&&",
                    BinOp::Or => "||",
                    BinOp::BitAnd => "&",
                    BinOp::BitOr => "|",
                    BinOp::BitXor => "^",
                    BinOp::Shl => "<<",
                    BinOp::Shr
                        if matches!(
                            self.pipeline_stage_expr_decl_type(lhs, current_stage_idx),
                            Some(TypeExpr::SInt(_))
                        ) =>
                    {
                        ">>>"
                    }
                    BinOp::Shr => ">>",
                    BinOp::Implies | BinOp::ImpliesNext => unreachable!(),
                };
                if matches!(op, BinOp::AddWrap | BinOp::SubWrap | BinOp::MulWrap) {
                    // arch#1115: the result-width cast's `$bits(...)` fallback
                    // must render its operands in *this stage's* scope — a bare
                    // `$bits(ra)` names a signal that does not exist (only the
                    // `<stage>_ra` rewrite does), so the emitted SV fails to
                    // elaborate. Route the width operands through the same
                    // stage-prefix-applying emitter the value operands use, and
                    // consult the stage's declared widths first (arch#845).
                    let emit = |e: &Expr| {
                        self.emit_pipeline_stage_expr_str(
                            e,
                            current_prefix,
                            current_stage_idx,
                            stage_names,
                            stage_regs,
                            port_names,
                        )
                    };
                    let signal_width =
                        |e: &Expr| self.pipeline_signal_width_str(e, Some(current_stage_idx));
                    let lw = self.infer_sv_width_str_in(lhs, &emit, &signal_width);
                    let rw = self.infer_sv_width_str_in(rhs, &emit, &signal_width);
                    let w = if lw == rw {
                        lw
                    } else {
                        format!("({lw} > {rw} ? {lw} : {rw})")
                    };
                    let wp = Self::paren_width(&w);
                    format!("{wp}'({l} {op_str} {r})")
                } else if *op == BinOp::Shl && !self.is_const_int_expr(expr) {
                    // `<<` keeps W(a) bits; pin it against SV context
                    // widening (arch#937), as in the module emitter. The
                    // width is resolved in this stage's scope (arch#845).
                    let emit = |e: &Expr| {
                        self.emit_pipeline_stage_expr_str(
                            e,
                            current_prefix,
                            current_stage_idx,
                            stage_names,
                            stage_regs,
                            port_names,
                        )
                    };
                    let signal_width =
                        |e: &Expr| self.pipeline_signal_width_str(e, Some(current_stage_idx));
                    let w = self.infer_sv_width_str_in(lhs, &emit, &signal_width);
                    let wp = Self::paren_width(&w);
                    format!("{wp}'({l} {op_str} {r})")
                } else {
                    format!("({l} {op_str} {r})")
                }
            }
            ExprKind::Unary(op, operand) => {
                let o = self.emit_pipeline_stage_expr_str(
                    operand,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                match op {
                    UnaryOp::Not => format!("(!{o})"),
                    UnaryOp::BitNot => format!("(~{o})"),
                    UnaryOp::Neg => format!("(-{o})"),
                    UnaryOp::RedAnd => format!("(&{o})"),
                    UnaryOp::RedOr => format!("(|{o})"),
                    UnaryOp::RedXor => format!("(^{o})"),
                }
            }
            ExprKind::MethodCall(base, method, args) => self.emit_method_call_str(
                base,
                method,
                args,
                MethodCallHost::Pipeline,
                &|e: &Expr| {
                    self.emit_pipeline_stage_expr_str(
                        e,
                        current_prefix,
                        current_stage_idx,
                        stage_names,
                        stage_regs,
                        port_names,
                    )
                },
                &|e: &Expr| {
                    if let ExprKind::Index(base, idx) = &e.kind {
                        self.emit_pipeline_stage_index_str(
                            base,
                            idx,
                            false,
                            current_prefix,
                            current_stage_idx,
                            stage_names,
                            stage_regs,
                            port_names,
                        )
                    } else {
                        self.emit_pipeline_stage_expr_str(
                            e,
                            current_prefix,
                            current_stage_idx,
                            stage_names,
                            stage_regs,
                            port_names,
                        )
                    }
                },
                &|recv: &Expr, chunk: &Expr, emitted: &str| {
                    self.try_emit_pipeline_reverse_chunked(
                        recv,
                        chunk,
                        emitted,
                        Some(current_stage_idx),
                    )
                },
            ),
            // arch#852: without this arm the call fell through to
            // `emit_expr_str`, which does not know this emitter's stage
            // prefixes — `Ident8(r)` came out referencing the bare source
            // name instead of `<stage>_r`, i.e. a signal that does not
            // exist in the emitted SV. Shows up only once the function
            // itself is emitted; before that the SV failed on the missing
            // declaration first. The other sub-expression-bearing kinds
            // still reaching the `_ =>` fall-through below have the same
            // bug — tracked by arch#854.
            ExprKind::FunctionCall(name, args) => {
                self.emit_function_call_str_in(expr, name, args, &|e: &Expr| {
                    self.emit_pipeline_stage_expr_str(
                        e,
                        current_prefix,
                        current_stage_idx,
                        stage_names,
                        stage_regs,
                        port_names,
                    )
                })
            }
            ExprKind::Index(base, idx) => self.emit_pipeline_stage_index_str(
                base,
                idx,
                true,
                current_prefix,
                current_stage_idx,
                stage_names,
                stage_regs,
                port_names,
            ),
            ExprKind::BitSlice(base, hi, lo) => {
                let b = if let ExprKind::Index(index_base, index) = &base.kind {
                    self.emit_pipeline_stage_index_str(
                        index_base,
                        index,
                        false,
                        current_prefix,
                        current_stage_idx,
                        stage_names,
                        stage_regs,
                        port_names,
                    )
                } else {
                    self.emit_pipeline_slice_base_str(
                        base,
                        current_prefix,
                        current_stage_idx,
                        stage_names,
                        stage_regs,
                        port_names,
                    )
                };
                if let Some(width) = Self::try_indexed_part_select(hi, lo) {
                    let l = self.emit_expr_str(lo);
                    format!("{b}[{l} +: {width}]")
                } else {
                    let h = self.emit_expr_str(hi);
                    let l = self.emit_expr_str(lo);
                    format!("{b}[{h}:{l}]")
                }
            }
            ExprKind::PartSelect(base, start, width, up) => {
                let b = if let ExprKind::Index(index_base, index) = &base.kind {
                    self.emit_pipeline_stage_index_str(
                        index_base,
                        index,
                        false,
                        current_prefix,
                        current_stage_idx,
                        stage_names,
                        stage_regs,
                        port_names,
                    )
                } else {
                    self.emit_pipeline_slice_base_str(
                        base,
                        current_prefix,
                        current_stage_idx,
                        stage_names,
                        stage_regs,
                        port_names,
                    )
                };
                let s = self.emit_expr_str(start);
                let w = self.emit_expr_str(width);
                let op = if *up { "+:" } else { "-:" };
                format!("{b}[{s} {op} {w}]")
            }
            ExprKind::Concat(parts) => {
                let parts_str: Vec<String> = parts
                    .iter()
                    .map(|p| {
                        if let Some(literal) = Self::sized_concat_literal(p) {
                            return literal;
                        }
                        self.emit_pipeline_stage_expr_str(
                            p,
                            current_prefix,
                            current_stage_idx,
                            stage_names,
                            stage_regs,
                            port_names,
                        )
                    })
                    .collect();
                format!("{{{}}}", parts_str.join(", "))
            }
            ExprKind::Cast(inner, ty) => {
                let e = self.emit_pipeline_stage_expr_str(
                    inner,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                match &**ty {
                    TypeExpr::SInt(_) => format!("$signed({e})"),
                    TypeExpr::UInt(w) => {
                        let ws = self.emit_expr_str(w);
                        format!("{ws}'($unsigned({e}))")
                    }
                    _ => {
                        let t = self.emit_type_str(ty);
                        format!("{t}'({e})")
                    }
                }
            }
            ExprKind::Signed(inner) => {
                let e = self.emit_pipeline_stage_expr_str(
                    inner,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                format!("$signed({e})")
            }
            ExprKind::Unsigned(inner) => {
                let e = self.emit_pipeline_stage_expr_str(
                    inner,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                format!("$unsigned({e})")
            }
            ExprKind::Ternary(cond, then_expr, else_expr) => {
                let c = self.emit_pipeline_stage_expr_str(
                    cond,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                let t = self.emit_pipeline_stage_expr_str(
                    then_expr,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                let e = self.emit_pipeline_stage_expr_str(
                    else_expr,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                format!("({c}) ? ({t}) : ({e})")
            }
            ExprKind::Bool(b) => {
                if *b {
                    "1'b1".to_string()
                } else {
                    "1'b0".to_string()
                }
            }
            ExprKind::Clog2(arg) => {
                let a = self.emit_pipeline_stage_expr_str(
                    arg,
                    current_prefix,
                    current_stage_idx,
                    stage_names,
                    stage_regs,
                    port_names,
                );
                format!("$clog2({a})")
            }
            _ => self.emit_expr_str(expr),
        }
    }

    /// Emit an expression with pipeline name rewriting:
    /// - `Stage.signal` → `stage_signal`
    /// - Bare signal in stage context → preserved (caller handles prefix)
    /// - Port names → kept as-is
    fn emit_pipeline_expr_str(
        &self,
        expr: &Expr,
        stage_names: &[&str],
        stage_regs: &[Vec<(String, String, String)>],
        port_names: &std::collections::HashSet<String>,
    ) -> String {
        match &expr.kind {
            ExprKind::FieldAccess(base, field) => {
                // Check if base is a stage name → rewrite to stage_signal
                if let ExprKind::Ident(base_name) = &base.kind {
                    if let Some(si) = stage_names.iter().position(|&sn| sn == base_name) {
                        let prefix = stage_names[si].to_lowercase();
                        return format!("{}_{}", prefix, field.name);
                    }
                }
                // Otherwise use default emission
                let b = self.emit_pipeline_expr_str(base, stage_names, stage_regs, port_names);
                format!("{}.{}", b, field.name)
            }
            ExprKind::Ident(name) => {
                // Port names stay as-is
                if port_names.contains(name) {
                    return name.clone();
                }
                // Check if it's a stage name itself (shouldn't appear bare normally)
                // Otherwise it's a local — keep as-is (the caller adds prefix if needed)
                name.clone()
            }
            ExprKind::Binary(op, lhs, rhs) => {
                let l = self.emit_pipeline_expr_str(lhs, stage_names, stage_regs, port_names);
                let r = self.emit_pipeline_expr_str(rhs, stage_names, stage_regs, port_names);
                // Float operands dispatch to the emitted helper functions —
                // mirrors the main emitter's Binary arm. Resolution covers
                // pipeline ports, stage regs, and cross-stage `Stage.reg`
                // reads (expr_float_fmt falls back to the pipeline AST walk
                // since pipelines have no module_scopes entry).
                if let Some(fmt) = self
                    .expr_float_fmt(lhs)
                    .or_else(|| self.expr_float_fmt(rhs))
                {
                    let fop = match op {
                        BinOp::Add => Some("add"),
                        BinOp::Sub => Some("sub"),
                        BinOp::Mul => Some("mul"),
                        BinOp::Eq => Some("eq"),
                        BinOp::Neq => Some("ne"),
                        BinOp::Lt => Some("lt"),
                        BinOp::Gt => Some("gt"),
                        BinOp::Lte => Some("le"),
                        BinOp::Gte => Some("ge"),
                        _ => None,
                    };
                    if let Some(fop) = fop {
                        self.fp_helpers_used.set(true);
                        return format!("arch_{fmt}_{fop}({l}, {r})");
                    }
                }
                if *op == BinOp::Implies {
                    return format!("({l} |-> {r})");
                }
                if *op == BinOp::ImpliesNext {
                    return format!("({l} |=> {r})");
                }
                let op_str = match op {
                    BinOp::Add | BinOp::AddWrap => "+",
                    BinOp::Sub | BinOp::SubWrap => "-",
                    BinOp::Mul | BinOp::MulWrap => "*",
                    BinOp::Div => "/",
                    BinOp::Mod => "%",
                    BinOp::Eq => "==",
                    BinOp::Neq => "!=",
                    BinOp::Lt => "<",
                    BinOp::Gt => ">",
                    BinOp::Lte => "<=",
                    BinOp::Gte => ">=",
                    BinOp::And => "&&",
                    BinOp::Or => "||",
                    BinOp::BitAnd => "&",
                    BinOp::BitOr => "|",
                    BinOp::BitXor => "^",
                    BinOp::Shl => "<<",
                    BinOp::Shr if self.expr_is_signed(lhs) => ">>>",
                    BinOp::Shr => ">>",
                    BinOp::Implies | BinOp::ImpliesNext => unreachable!(),
                };
                if matches!(op, BinOp::AddWrap | BinOp::SubWrap | BinOp::MulWrap) {
                    // arch#1115: same stage-scope fix as the stage emitter, for
                    // the stage-agnostic path (top-level pipeline exprs). The
                    // `$bits(...)` width fallback must render operands via this
                    // emitter's stage-name rewriting, not the bare source name.
                    let emit = |e: &Expr| {
                        self.emit_pipeline_expr_str(e, stage_names, stage_regs, port_names)
                    };
                    let signal_width = |e: &Expr| self.pipeline_signal_width_str(e, None);
                    let lw = self.infer_sv_width_str_in(lhs, &emit, &signal_width);
                    let rw = self.infer_sv_width_str_in(rhs, &emit, &signal_width);
                    let w = if lw == rw {
                        lw
                    } else {
                        format!("({lw} > {rw} ? {lw} : {rw})")
                    };
                    let wp = Self::paren_width(&w);
                    format!("{wp}'({l} {op_str} {r})")
                } else if *op == BinOp::Shl && !self.is_const_int_expr(expr) {
                    // `<<` keeps W(a) bits; pin it against SV context
                    // widening (arch#937), as in the module emitter. The
                    // width is resolved in the pipeline's scope (arch#845).
                    let emit = |e: &Expr| {
                        self.emit_pipeline_expr_str(e, stage_names, stage_regs, port_names)
                    };
                    let signal_width = |e: &Expr| self.pipeline_signal_width_str(e, None);
                    let w = self.infer_sv_width_str_in(lhs, &emit, &signal_width);
                    let wp = Self::paren_width(&w);
                    format!("{wp}'({l} {op_str} {r})")
                } else {
                    format!("({l} {op_str} {r})")
                }
            }
            ExprKind::Unary(op, operand) => {
                let o = self.emit_pipeline_expr_str(operand, stage_names, stage_regs, port_names);
                match op {
                    UnaryOp::Not => format!("(!{o})"),
                    UnaryOp::BitNot => format!("(~{o})"),
                    UnaryOp::Neg => format!("(-{o})"),
                    UnaryOp::RedAnd => format!("(&{o})"),
                    UnaryOp::RedOr => format!("(|{o})"),
                    UnaryOp::RedXor => format!("(^{o})"),
                }
            }
            ExprKind::MethodCall(base, method, args) => self.emit_method_call_str(
                base,
                method,
                args,
                MethodCallHost::Pipeline,
                &|e: &Expr| self.emit_pipeline_expr_str(e, stage_names, stage_regs, port_names),
                &|e: &Expr| {
                    if let ExprKind::Index(base, idx) = &e.kind {
                        self.emit_pipeline_index_str(
                            base,
                            idx,
                            false,
                            stage_names,
                            stage_regs,
                            port_names,
                        )
                    } else {
                        self.emit_pipeline_expr_str(e, stage_names, stage_regs, port_names)
                    }
                },
                // This emitter has no current stage — ports (and explicit
                // `Stage.field` references) only.
                &|recv: &Expr, chunk: &Expr, emitted: &str| {
                    self.try_emit_pipeline_reverse_chunked(recv, chunk, emitted, None)
                },
            ),
            // arch#852, stage-agnostic mirror: arguments here can be ports
            // or explicit `Stage.field` reads, and the latter needs this
            // emitter's `<stage>_<field>` rewrite.
            ExprKind::FunctionCall(name, args) => {
                self.emit_function_call_str_in(expr, name, args, &|e: &Expr| {
                    self.emit_pipeline_expr_str(e, stage_names, stage_regs, port_names)
                })
            }
            ExprKind::Index(base, idx) => {
                self.emit_pipeline_index_str(base, idx, true, stage_names, stage_regs, port_names)
            }
            ExprKind::BitSlice(base, hi, lo) => {
                let b = if let ExprKind::Index(index_base, index) = &base.kind {
                    self.emit_pipeline_index_str(
                        index_base,
                        index,
                        false,
                        stage_names,
                        stage_regs,
                        port_names,
                    )
                } else {
                    self.emit_pipeline_top_slice_base_str(base, stage_names, stage_regs, port_names)
                };
                if let Some(width) = Self::try_indexed_part_select(hi, lo) {
                    let l = self.emit_expr_str(lo);
                    format!("{b}[{l} +: {width}]")
                } else {
                    let h = self.emit_expr_str(hi);
                    let l = self.emit_expr_str(lo);
                    format!("{b}[{h}:{l}]")
                }
            }
            ExprKind::PartSelect(base, start, width, up) => {
                let b = if let ExprKind::Index(index_base, index) = &base.kind {
                    self.emit_pipeline_index_str(
                        index_base,
                        index,
                        false,
                        stage_names,
                        stage_regs,
                        port_names,
                    )
                } else {
                    self.emit_pipeline_top_slice_base_str(base, stage_names, stage_regs, port_names)
                };
                let s = self.emit_expr_str(start);
                let w = self.emit_expr_str(width);
                let op = if *up { "+:" } else { "-:" };
                format!("{b}[{s} {op} {w}]")
            }
            // For everything else, fall back to regular emit
            _ => self.emit_expr_str(expr),
        }
    }

    // ── FIFO ──────────────────────────────────────────────────────────────────
}
