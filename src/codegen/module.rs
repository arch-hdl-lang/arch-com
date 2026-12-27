//! `emit_module` SV emitter and its body-item helpers — extracted from `codegen/mod.rs`.
//!
//! Lives in a child module of `codegen` so it can access `Codegen`'s
//! private fields and helpers without bumping their visibility. Mirrors
//! the per-construct submodule layout `sim_codegen/` already uses.

use super::*;

/// #1104: per-reg metadata for the per-element reset split of a 1-D Vec reg
/// written per-element across multiple seq blocks. `clk_name`/`clk_edge` are
/// the clock and edge shared by the blocks that write the reg, used for the
/// uncovered-element reset-only `always_ff`.
struct SplitReset {
    // None keeps the declaration bound symbolic for SV parameter overrides.
    size: Option<u32>,
    covered: std::collections::BTreeSet<u32>,
    clk_name: String,
    clk_edge: &'static str,
}

impl<'a> Codegen<'a> {
    pub(crate) fn emit_module(&mut self, m: &ModuleDecl) {
        // Interface stubs loaded from `.archi` files have no body and
        // exist only to expose the port signature to typecheck. The real
        // SV for these modules lives in a separately-built `.sv` file
        // alongside the `.archi` — emitting an empty stub here would
        // produce a duplicate module declaration that clashes with the
        // real SV at Verilator link time.
        if m.is_interface {
            return;
        }
        self.current_construct = m.name.name.clone();

        // Pre-pass: collect `shared function` call sites so the
        // `emit_expr_str` `FunctionCall` arm rewrites them to the
        // shared output wire instead of emitting an inline
        // `FN(args)` body. Per-module reset so per-module rewrite
        // sets don't leak across module emissions.
        self.shared_call_sites.clear();
        let shared_harnesses = self.collect_shared_calls(m);

        // File-scope imports for `use Pkg;`:
        //   - arch `package` Pkg → `import Pkg::*;` (wildcard).
        //     arch packages are first-class arch artifacts; the
        //     user manages their namespace.
        //   - `extern package` Pkg → per-TYPE `import Pkg::T;`
        //     for each declared type. Avoid the `import Pkg::*;`
        //     wildcard for extern packages because the upstream SV
        //     package usually contains many enum items and
        //     parameters (e.g. `IC_NUM_WAYS`, `IbexMuBiOn`,
        //     `WB_INSTR_OTHER`) that would pollute every
        //     compilation-unit-visible scope and conflict with
        //     identically-named locals.
        // Both kinds emit at file scope so module-header parameter
        // types like `parameter rv32m_e RV32M` resolve.
        for package_name in self.active_uses(m.span) {
            let arch_pkg = self
                .source
                .items
                .iter()
                .any(|i| matches!(i, Item::Package(p) if p.name.name == package_name));
            let extern_pkg = self.source.items.iter().find_map(|i| {
                if let Item::ExternPackage(ep) = i {
                    if ep.name.name == package_name {
                        return Some(ep);
                    }
                }
                None
            });
            if arch_pkg {
                self.out.push_str(&format!("import {package_name}::*;\n"));
            } else if let Some(ep) = extern_pkg {
                for ty in &ep.types {
                    self.out
                        .push_str(&format!("import {package_name}::{};\n", ty.name));
                }
            }
        }

        if m.params.is_empty() {
            self.out.push_str(&format!("module {} (\n", m.name.name));
        } else {
            self.out.push_str(&format!("module {} #(\n", m.name.name));
            self.indent += 1;
            for (i, p) in m.params.iter().enumerate() {
                let comma = if i < m.params.len() - 1 { "," } else { "" };
                self.emit_param_decl(p, comma);
            }
            self.indent -= 1;
            self.line(") (");
        }

        // Ports — bus ports are flattened to individual signals
        self.bus_ports.clear();
        self.bus_wires.clear();
        self.vec_of_bus_port_count.clear();
        self.vec_of_bus_wire_count.clear();
        self.current_module_params = m.params.clone();
        for p in m.ports.iter() {
            if let Some(bi) = p.bus_info.as_ref() {
                if let Some(count_expr) = bi.count.as_ref() {
                    if let Some(n) = self.eval_const_u32(count_expr, &m.params) {
                        self.vec_of_bus_port_count.insert(p.name.name.clone(), n);
                    }
                }
            }
        }
        for item in m.body.iter() {
            if let ModuleBodyItem::WireDecl(w) = item {
                if let TypeExpr::Vec(elem, size_expr) = &w.ty {
                    if let TypeExpr::Named(id) = elem.as_ref() {
                        if matches!(
                            self.symbols.globals.get(&id.name),
                            Some((crate::resolve::Symbol::Bus(_), _))
                        ) {
                            if let Some(n) = self.eval_const_u32(size_expr, &m.params) {
                                self.vec_of_bus_wire_count.insert(w.name.name.clone(), n);
                            }
                        }
                    }
                }
            }
        }
        self.reset_ports.clear();
        self.vec_sizes.clear();
        self.pipe_regs.clear();
        self.vec_params.clear();
        for bi in &m.body {
            if let ModuleBodyItem::PipeRegDecl(p) = bi {
                self.pipe_regs
                    .insert(p.name.name.clone(), (p.source.name.clone(), p.stages));
            }
        }
        for p in m.params.iter() {
            if let ParamKind::ConstVec(ty) = &p.kind {
                if let TypeExpr::Vec(elem, _) = ty {
                    self.vec_params
                        .insert(p.name.name.clone(), (**elem).clone());
                }
            }
        }
        for p in m.ports.iter() {
            if let TypeExpr::Reset(kind, level) = &p.ty {
                self.reset_ports
                    .insert(p.name.name.clone(), (*kind, *level));
            }
            if let TypeExpr::Vec(_, size_expr) = &p.ty {
                if let Some(n) = self.eval_const_u32(size_expr, &m.params) {
                    self.vec_sizes.insert(p.name.name.clone(), n);
                }
            }
        }
        // Vec-typed regs, wires, and let bindings are also eligible receivers.
        for item in &m.body {
            match item {
                ModuleBodyItem::RegDecl(r) => {
                    if let TypeExpr::Vec(_, size_expr) = &r.ty {
                        if let Some(n) = self.eval_const_u32(size_expr, &m.params) {
                            self.vec_sizes.insert(r.name.name.clone(), n);
                        }
                    }
                }
                ModuleBodyItem::WireDecl(w) => {
                    if let TypeExpr::Vec(_, size_expr) = &w.ty {
                        if let Some(n) = self.eval_const_u32(size_expr, &m.params) {
                            self.vec_sizes.insert(w.name.name.clone(), n);
                        }
                    }
                }
                ModuleBodyItem::LetBinding(lb) => {
                    if let Some(TypeExpr::Vec(_, size_expr)) = &lb.ty {
                        if let Some(n) = self.eval_const_u32(size_expr, &m.params) {
                            self.vec_sizes.insert(lb.name.name.clone(), n);
                        }
                    }
                }
                _ => {}
            }
        }
        // Collect all flattened port lines first so we can add commas correctly
        let mut port_lines: Vec<String> = Vec::new();
        for p in m.ports.iter() {
            if let Some(ref bi) = p.bus_info {
                let bus_name = &bi.bus_name.name;
                // Bus port emission:
                //   scalar `port chan: ... B`           → one port per bus signal: `chan_<sig>`
                //   `port chans: ... Vec<B,N>` (D2)     → one port per bus signal, with
                //                                          unpacked outer dim: `chans_<sig> [N]`
                // The Vec form gives clean SV genvar-loop indexing (`chans_<sig>[i]`) and
                // Verilator C++ array-style TB access (`dut.chans_<sig>[i]`).
                //
                // Tool note: unpacked-array ports are accepted by Verilator; Yosys's built-in
                // Verilog frontend doesn't accept them — `arch formal` invokes `sv2v` before
                // Yosys to lower the unpacked dim into a packed slice.
                let is_vec_of_bus = bi.count.is_some();
                let vec_n: u32 = if is_vec_of_bus {
                    self.vec_of_bus_port_count
                        .get(&p.name.name)
                        .copied()
                        .unwrap_or(0)
                } else {
                    0
                };
                // Register the bus_name under the parent port name so downstream
                // refs (`port.sig`, `port[i].sig`) can resolve back to the bus def.
                if is_vec_of_bus {
                    // For Vec-of-bus, register per-element flat keys so existing internal
                    // bookkeeping (driver tracking, comb/seq ref substitution) keeps working.
                    // SV emission is the only surface that uses the D2 shape.
                    for i in 0..vec_n {
                        self.bus_ports
                            .insert(format!("{}_{}", p.name.name, i), bus_name.clone());
                    }
                    // Also register the base port name so resolvers that look up by the
                    // declared port name (without index) find the bus.
                    self.bus_ports.insert(p.name.name.clone(), bus_name.clone());
                } else {
                    self.bus_ports.insert(p.name.name.clone(), bus_name.clone());
                }
                if let Some((crate::resolve::Symbol::Bus(info), _)) =
                    self.symbols.globals.get(bus_name)
                {
                    // Build param substitution map: start with bus defaults, override with port params
                    let mut param_map: std::collections::HashMap<String, &Expr> = info
                        .params
                        .iter()
                        .filter_map(|pd| pd.default.as_ref().map(|d| (pd.name.name.clone(), d)))
                        .collect();
                    for pa in &bi.params {
                        param_map.insert(pa.name.name.clone(), &pa.value);
                    }
                    let eff_signals = info.effective_signals(&param_map);
                    for (sname, sdir, sty) in &eff_signals {
                        let actual_dir = match bi.perspective {
                            BusPerspective::Initiator => *sdir,
                            BusPerspective::Target => (*sdir).flip(),
                        };
                        let dir_str = match actual_dir {
                            Direction::In => "input",
                            Direction::Out => "output",
                        };
                        let subst_ty = Self::subst_type_expr(sty, &param_map);
                        let ty_str = self.emit_port_type_str(&subst_ty);
                        if is_vec_of_bus {
                            // Packed Vec-of-bus port: `<dir> [N-1:0] <ty?> <port>_<sig>`.
                            // For scalar signals (Bool / 1-bit), the [N-1:0] is the only
                            // packed dim. For multi-bit signals, the ty_str already
                            // carries an inner packed dim (e.g. "logic [31:0]"), and
                            // we prepend the outer [N-1:0] as a second packed dim.
                            //
                            // The packed shape lets inst connection sites use SV
                            // language features (row slice `wire[i]`, concat
                            // `{a, b, c}` for column gather) instead of needing
                            // synthesized intermediate-wire arrays. Native-sim
                            // C++ emission stays as unpacked array + reference
                            // aliases (see src/sim_codegen) so TB syntax remains
                            // `dut.port_sig[i]`.
                            let outer_dim = format!("[{}:0]", vec_n.saturating_sub(1));
                            // ty_str is `logic` or `logic [W-1:0]`. Insert the
                            // outer packed dim between `logic` and any inner dim.
                            let with_outer = if let Some(rest) = ty_str.strip_prefix("logic ") {
                                format!("logic {} {}", outer_dim, rest)
                            } else if ty_str == "logic" {
                                format!("logic {}", outer_dim)
                            } else {
                                // Other base types (e.g. struct-typed bus signal — rare).
                                format!("{} {}", ty_str, outer_dim)
                            };
                            port_lines.push(format!(
                                "{} {} {}_{}",
                                dir_str, with_outer, p.name.name, sname
                            ));
                        } else {
                            // Scalar bus: `<dir> <ty> <port>_<sig>`
                            port_lines
                                .push(format!("{} {} {}_{}", dir_str, ty_str, p.name.name, sname));
                        }
                    }
                }
            } else {
                let dir = match p.direction {
                    Direction::In => "input",
                    Direction::Out => "output",
                };
                // Vec types: default emission is packed multi-dim
                // (`logic [N-1:0][W-1:0] name`). When `unpacked` is set on
                // the port, switch to SV unpacked array shape
                // (`logic [W-1:0] name [N-1:0]`) for interop with external SV
                // modules whose port shape is fixed unpacked.
                if let TypeExpr::Vec(_, _) = &p.ty {
                    let init_str = p
                        .reg_info
                        .as_ref()
                        .and_then(|ri| ri.init.as_ref())
                        .map(|e| format!(" = {}", self.emit_expr_str(e)))
                        .unwrap_or_default();
                    if p.unpacked {
                        let (base_ty, suffix) =
                            self.emit_type_and_unpacked_suffix_dir(&p.ty, p.unpacked_ascending);
                        port_lines.push(format!(
                            "{} {} {}{}{}",
                            dir, base_ty, p.name.name, suffix, init_str
                        ));
                    } else {
                        let (base_ty, suffix) = self.emit_type_and_array_suffix(&p.ty);
                        port_lines.push(format!(
                            "{} {} {}{}{}",
                            dir, base_ty, p.name.name, suffix, init_str
                        ));
                    }
                } else if let (TypeExpr::ScaledVec(..), true) = (&p.ty, p.split) {
                    // `split` block port: two SV ports instead of one packed
                    // word, flattened `<name>_scale` / `<name>_elems` the way
                    // bus ports already flatten. The scale feeds the exponent
                    // path and the elements feed the mantissa path, so a real
                    // datapath never wants them concatenated (proposal §3.2).
                    let sw = self.scaled_vec_scale_width(&p.ty);
                    let elems_w = self.scaled_vec_elems_width(&p.ty);
                    port_lines.push(format!(
                        "{} logic [{}] {}_scale",
                        dir,
                        Self::fold_width_str(&sw),
                        p.name.name
                    ));
                    port_lines.push(format!(
                        "{} logic [{}] {}_elems",
                        dir,
                        Self::fold_width_str(&elems_w),
                        p.name.name
                    ));
                } else {
                    let ty_str = self.emit_port_type_str(&p.ty);
                    let init_str = p
                        .reg_info
                        .as_ref()
                        .and_then(|ri| ri.init.as_ref())
                        .map(|e| format!(" = {}", self.emit_expr_str(e)))
                        .unwrap_or_default();
                    port_lines.push(format!("{} {} {}{}", dir, ty_str, p.name.name, init_str));
                }
            }
        }
        self.indent += 1;
        for (i, line) in port_lines.iter().enumerate() {
            let comma = if i < port_lines.len() - 1 { "," } else { "" };
            self.line(&format!("{}{}", line, comma));
        }
        self.indent -= 1;
        self.line(");");
        self.line("");

        self.indent += 1;

        // `split` ScaledVec ports are a BOUNDARY shape only: the SV module has
        // `<p>_scale` / `<p>_elems`, but everything inside still refers to the
        // block by its single ARCH name. Bridge the two here so the body is
        // emission-identical to the packed form — otherwise every internal use
        // would reference a name that does not exist in the SV.
        let split_ports: Vec<&crate::ast::PortDecl> = m
            .ports
            .iter()
            .filter(|p| p.split && matches!(p.ty, TypeExpr::ScaledVec(..)))
            .collect();
        if !split_ports.is_empty() {
            self.line("// `split` block ports: SV boundary is {scale, elems}; the body");
            self.line("// sees one packed block value.");
            for p in &split_ports {
                let n = &p.name.name;
                let w = self
                    .type_expr_width(&p.ty)
                    .map(|w| format!("{}:0", w.saturating_sub(1)))
                    .unwrap_or_else(|| {
                        Self::fold_width_str(
                            &self
                                .type_expr_data_width(&p.ty)
                                .unwrap_or_else(|| "0".to_string()),
                        )
                    });
                match p.direction {
                    Direction::In => {
                        self.line(&format!("logic [{w}] {n};"));
                        self.line(&format!("assign {n} = {{{n}_scale, {n}_elems}};"));
                    }
                    Direction::Out => {
                        let elems_w = self.scaled_vec_elems_width(&p.ty);
                        self.line(&format!("logic [{w}] {n};"));
                        self.line(&format!(
                            "assign {n}_elems = {n}[{}];",
                            Self::fold_width_str(&elems_w)
                        ));
                        self.line(&format!(
                            "assign {n}_scale = {n}[{}+:{}];",
                            elems_w,
                            self.scaled_vec_scale_width(&p.ty)
                        ));
                    }
                }
            }
            self.line("");
        }

        // Emit any functions defined in the same file as local `function automatic` declarations.
        self.emit_pending_functions();

        // If any log() statements exist in this module, emit the per-module verbosity variable.
        // Override at simulation: +arch_verbosity=N on the simulator command line.
        if Self::module_has_log(&m.body) {
            self.line("// synopsys translate_off");
            self.line(
                "integer _arch_verbosity = 1; // 0=Always 1=Low 2=Medium 3=High 4=Full 5=Debug",
            );
            self.line("initial void'($value$plusargs(\"arch_verbosity=%0d\", _arch_verbosity));");
            self.line("// synopsys translate_on");
            self.line("");
        }

        // Collect names already declared as ports, regs, or lets so we can
        // auto-declare inst output wires that aren't otherwise declared.
        let mut declared_names: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        for p in &m.ports {
            declared_names.insert(p.name.name.clone());
            // Bus ports flatten to `<port>_<sig>` (or `<port>_<i>_<sig>` for
            // Vec-of-bus) at SV signature emission. Pre-populate those flat
            // names so the inst auto-wire-decl pass doesn't emit a redundant
            // `logic <port>_<sig>;` declaration that would duplicate the
            // signature line. Important for designs whose threads write to
            // bus signals and get an inst-output connection back from the
            // synthesized `_<mod>_threads` sub-module.
            if let Some(bi) = p.bus_info.as_ref() {
                if let Some((Symbol::Bus(info), _)) = self.symbols.globals.get(&bi.bus_name.name) {
                    let mut pm = info.default_param_map();
                    for pa in &bi.params {
                        pm.insert(pa.name.name.clone(), &pa.value);
                    }
                    let prefixes: Vec<String> = match bi.count.as_ref() {
                        None => vec![p.name.name.clone()],
                        Some(count_expr) => match self.eval_const_u32(count_expr, &m.params) {
                            Some(n) => (0..n).map(|i| format!("{}_{}", p.name.name, i)).collect(),
                            None => vec![p.name.name.clone()],
                        },
                    };
                    for prefix in &prefixes {
                        for (sname, _, _) in info.effective_signals(&pm) {
                            declared_names.insert(format!("{prefix}_{sname}"));
                        }
                    }
                    // Vec-of-bus ports also emit at the SV signature with a
                    // packed-array shape and the bare `<port>_<sig>` name
                    // (no per-element suffix). Record those names too so the
                    // inst auto-wire-decl pass treats `m_top -> m` whole-Vec
                    // forwarding as already-declared and doesn't shadow the
                    // SV ports with redundant `logic <port>_<sig>;` decls.
                    if bi.count.is_some() {
                        for (sname, _, _) in info.effective_signals(&pm) {
                            declared_names.insert(format!("{}_{}", p.name.name, sname));
                        }
                    }
                }
            }
        }
        for item in &m.body {
            match item {
                ModuleBodyItem::RegDecl(r) => {
                    declared_names.insert(r.name.name.clone());
                }
                ModuleBodyItem::LetBinding(l) => {
                    declared_names.insert(l.name.name.clone());
                }
                ModuleBodyItem::PipeRegDecl(p) => {
                    declared_names.insert(p.name.name.clone());
                    for i in 0..p.stages.saturating_sub(1) {
                        declared_names.insert(format!("{}_stg{}", p.name.name, i + 1));
                    }
                }
                ModuleBodyItem::WireDecl(w) => {
                    declared_names.insert(w.name.name.clone());
                    // For bus-typed wires, also pre-populate flattened signal
                    // names so that inst auto-wire-decl doesn't duplicate them.
                    // This must record every name the `WireDecl` emission arm
                    // below declares (`<wire>_<sig>` plus the per-cell names
                    // of a `Vec<Bus, N>` / `Vec<Vec<Bus, N>, M>` wire): the
                    // inst output-wire pre-pass runs before that arm does.
                    let (bus_id, dims): (Option<&Ident>, Vec<Option<u32>>) = match &w.ty {
                        TypeExpr::Named(id) => (Some(id), Vec::new()),
                        TypeExpr::Vec(elem, size) => match elem.as_ref() {
                            TypeExpr::Named(id) => {
                                (Some(id), vec![self.eval_const_u32(size, &m.params)])
                            }
                            TypeExpr::Vec(inner_elem, inner_size) => match inner_elem.as_ref() {
                                TypeExpr::Named(id) => (
                                    Some(id),
                                    vec![
                                        self.eval_const_u32(size, &m.params),
                                        self.eval_const_u32(inner_size, &m.params),
                                    ],
                                ),
                                _ => (None, Vec::new()),
                            },
                            _ => (None, Vec::new()),
                        },
                        _ => (None, Vec::new()),
                    };
                    let bus_info = bus_id.and_then(|id| match self.symbols.globals.get(&id.name) {
                        Some((Symbol::Bus(info), _)) => Some(info),
                        _ => None,
                    });
                    // An unevaluable Vec size is not flattened by the
                    // emission arm either (it falls back to a plain wire).
                    if let (Some(info), true) = (bus_info, dims.iter().all(Option::is_some)) {
                        let mut cells: Vec<String> = vec![w.name.name.clone()];
                        match dims.as_slice() {
                            [Some(n)] => {
                                cells.extend((0..*n).map(|i| format!("{}_{}", w.name.name, i)));
                            }
                            [Some(m_n), Some(n_n)] => {
                                for i in 0..*m_n {
                                    for j in 0..*n_n {
                                        cells.push(format!("{}_{}_{}", w.name.name, i, j));
                                    }
                                }
                            }
                            _ => {}
                        }
                        let mut param_map = info.default_param_map();
                        for pa in &w.bus_params {
                            param_map.insert(pa.name.name.clone(), &pa.value);
                        }
                        for (sname, _sdir, _sty) in info.effective_signals(&param_map) {
                            for cell in &cells {
                                declared_names.insert(format!("{cell}_{sname}"));
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        // Two-bucket preorder: declarations + let-bindings first, then
        // the rest (CombBlock, RegBlock, LatchBlock, Inst, Generate,
        // Function, Assert) in source order.
        //
        // Why: SystemVerilog LRM permits forward references for net
        // declarations within a module, but yosys-slang and other
        // strict frontends enforce decl-before-use. Source-order
        // emission would put a `let foo: T = ...` after an `inst u_x`
        // that connects `foo` to a port — and the strict frontend
        // rejects that as identifier-used-before-declaration. Hoisting
        // all RegDecl/WireDecl/PipeRegDecl/LetBinding ahead of insts
        // and behavior blocks fixes this without changing semantics
        // (continuous assigns and always blocks evaluate based on
        // signal values regardless of textual order).
        //
        // Verilator accepts either ordering; Icarus Verilog 13 is strict
        // too ("Unable to bind wire/reg/memory ... Check for declaration
        // after use").
        //
        // Comments interleaved with body items are emitted at their
        // original byte positions (`emit_comments_before`), which now
        // means a comment may land just before the bucket boundary
        // rather than next to its original target item. The comments
        // are still all present and in source order; only their
        // proximity to specific items shifts when buckets reorder.
        let m_clone = m.clone();

        // Stage 1: emit module-scope `function` items FIRST. Functions
        // come before any `let`/`wire`/`reg` declaration so that a
        // function's input parameter (e.g. `spimm`) doesn't VARHIDDEN-
        // shadow a module-scope identifier of the same name. (Once the
        // outer `logic spimm;` exists, the function param shadows it
        // and verilator lints out.)
        for it in m.body.iter() {
            if let ModuleBodyItem::Function(f) = it {
                self.emit_function(f);
            }
        }

        // Stage 2: bucket-sorted main body — decls, then everything
        // else. Functions are excluded (already emitted in stage 1).
        // `decls_count` is the boundary between the decls bucket and
        // the rest bucket; the shared-function harness is emitted at
        // that boundary so it sees all reg/wire/pipe-reg/let decls
        // (e.g. `_t0_state`) but precedes every comb/reg block that
        // references `__shared_FN_out`.
        //
        // `ghost` items follow the same two buckets after every design
        // item, from `ghost_start` on, so one `translate_off` region
        // holds them all. No design item may read a ghost signal, so the
        // move cannot put a use before its declaration.
        let (body_items, decls_count, ghost_start): (Vec<ModuleBodyItem>, usize, usize) = {
            let mut decls: Vec<ModuleBodyItem> = Vec::new();
            let mut rest: Vec<ModuleBodyItem> = Vec::new();
            let mut ghost_decls: Vec<ModuleBodyItem> = Vec::new();
            let mut ghost_rest: Vec<ModuleBodyItem> = Vec::new();
            for it in m.body.iter() {
                if it.ghost().is_some() {
                    match it {
                        ModuleBodyItem::RegDecl(_)
                        | ModuleBodyItem::WireDecl(_)
                        | ModuleBodyItem::LetBinding(_) => ghost_decls.push(it.clone()),
                        _ => ghost_rest.push(it.clone()),
                    }
                    continue;
                }
                match it {
                    ModuleBodyItem::Function(_) => {} // already emitted in stage 1
                    ModuleBodyItem::RegDecl(_)
                    | ModuleBodyItem::WireDecl(_)
                    | ModuleBodyItem::PipeRegDecl(_)
                    | ModuleBodyItem::LetBinding(_) => decls.push(it.clone()),
                    _ => rest.push(it.clone()),
                }
            }
            let n = decls.len();
            let design = n + rest.len();
            (
                decls
                    .into_iter()
                    .chain(rest)
                    .chain(ghost_decls)
                    .chain(ghost_rest)
                    .collect(),
                n,
                design,
            )
        };

        // Stage 3: LetBinding decl pre-emit. Simple typed `let foo: T = expr;`
        // bindings get split — the `T foo;` declaration is hoisted here
        // (above all `assign` and `inst` lines), and the `assign foo =
        // expr;` stays in the main-loop emission below. This makes the
        // decl visible before any other LetBinding's RHS or any inst
        // port connection that references `foo`.
        //
        // Destructure (`let {a, b} = ...`) and large match-expr lets
        // are NOT split here — their decl + body emission is too
        // intertwined to safely separate without a deeper refactor.
        // Those names continue to use source-order emission and may
        // still trip strict frontends if forward-referenced; in
        // practice the current arch-ibex codebase doesn't hit that
        // case.
        let mut pre_emitted_let_names: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        for item in &body_items {
            if let ModuleBodyItem::LetBinding(l) = item {
                if l.ty.is_none() || l.ghost.is_some() {
                    // A ghost let is declared with its assignment, inside
                    // the ghost region.
                    continue;
                }
                if !l.destructure_fields.is_empty() {
                    continue;
                }
                if let ExprKind::ExprMatch(_, arms) = &l.value.kind {
                    if arms.len() >= 3 {
                        continue;
                    }
                }
                if let Some(ty) = &l.ty {
                    let (ty_str, arr_suffix) = self.emit_type_and_array_suffix(ty);
                    self.line(&format!("{} {}{};", ty_str, l.name.name, arr_suffix));
                    pre_emitted_let_names.insert(l.name.name.clone());
                }
            }
        }

        // Stage 4: inst output-wire decl pre-emit. An `inst` output connected
        // to a name that is not otherwise declared gets an auto-declared
        // `logic` wire. Declaring it at the inst (the `rest` bucket) put it
        // after every reader in the decls bucket — `let out = w;` emits
        // `assign out = w;` above `logic w;` — and after any `comb`/`seq`
        // block written above the inst. Strict frontends (yosys-slang,
        // Icarus Verilog 13) reject that as use before declaration, so all
        // of these wires are declared here, in inst source order, ahead of
        // every `assign`, block and instance. The wire types only reference
        // parameters, so nothing they need is declared later.
        for item in &body_items {
            let ModuleBodyItem::Inst(inst) = item else {
                continue;
            };
            // Auto-declare output wires that aren't already declared.
            // Track newly-emitted names so a later inst that connects
            // to the same parent-side bus wire skips re-declaration.
            let mut just_added: Vec<String> = Vec::new();
            self.emit_inst_output_wire_decls(inst, &declared_names);
            // Collect names we added so subsequent insts know.
            if let Some((Symbol::Module(info), _)) =
                self.symbols.globals.get(&inst.module_name.name)
            {
                let module_ports = info.ports.clone();
                for conn in &inst.connections {
                    let Some(port) = module_ports
                        .iter()
                        .find(|p| p.name.name == conn.port_name.name)
                    else {
                        continue;
                    };
                    let Some(bi) = &port.bus_info else {
                        continue;
                    };
                    let ExprKind::Ident(parent_name) = &conn.signal.kind else {
                        continue;
                    };
                    let Some((Symbol::Bus(bus_info), _)) =
                        self.symbols.globals.get(&bi.bus_name.name)
                    else {
                        continue;
                    };
                    let mut pm = bus_info.default_param_map();
                    for pa in &bi.params {
                        pm.insert(pa.name.name.clone(), &pa.value);
                    }
                    for (sname, _sdir, _ty) in bus_info.effective_signals(&pm) {
                        just_added.push(format!("{parent_name}_{sname}"));
                    }
                    // Also mark the whole-bus parent name as "claimed"
                    // so later code doesn't re-emit a scalar for it.
                    just_added.push(parent_name.clone());
                }
            }
            for n in just_added {
                declared_names.insert(n);
            }
        }

        // Edge case: a module with no `rest`-bucket items (decls only)
        // still needs the harness emitted (defensively — should not
        // happen for the multdiv case, but keep the invariant that
        // collected harnesses are always emitted).
        if decls_count == body_items.len() {
            self.emit_shared_harnesses(&shared_harnesses);
            self.emit_staged_sites(&m_clone);
        }
        for (i, item) in body_items.iter().enumerate() {
            // Boundary between the decls bucket and the rest bucket:
            // emit shared-function harnesses here. All reg/wire/let
            // decls have been emitted (so `_tN_state` references in
            // the per-state mux always_comb resolve), and the rest
            // bucket (CombBlocks, RegBlocks, Insts) is about to emit
            // — those will have their `FN(args)` rewritten to
            // `__shared_FN_out`, so the wire decls must precede them.
            if i == decls_count {
                self.emit_shared_harnesses(&shared_harnesses);
                self.emit_staged_sites(&m_clone);
            }
            if i == ghost_start {
                self.line("// synopsys translate_off");
                self.line(crate::ghost::REGION);
                // Declare every ghost `let` first: one may read a later one.
                for later in &body_items[i..] {
                    let ModuleBodyItem::LetBinding(l) = later else {
                        continue;
                    };
                    let Some(ty) = &l.ty else { continue };
                    if !l.destructure_fields.is_empty() {
                        continue;
                    }
                    // Same exception as the design `let` pass above.
                    if matches!(&l.value.kind, ExprKind::ExprMatch(_, arms) if arms.len() >= 3) {
                        continue;
                    }
                    let (ty_str, arr_suffix) = self.emit_type_and_array_suffix(ty);
                    self.line(&format!("{} {}{};", ty_str, l.name.name, arr_suffix));
                    pre_emitted_let_names.insert(l.name.name.clone());
                }
            }
            self.emit_comments_before(item.span().start);
            match item {
                ModuleBodyItem::RegDecl(r) => {
                    let (ty_str, arr_suffix) = self.emit_type_and_array_suffix(&r.ty);
                    if let Some(ref init_expr) = r.init {
                        let init_str = self.emit_expr_str(init_expr);
                        if arr_suffix.is_empty() {
                            self.line(&format!("{} {} = {};", ty_str, r.name.name, init_str));
                        } else {
                            // Skip declaration initializer for unpacked arrays (icarus doesn't support '{default:})
                            self.line(&format!("{} {}{};", ty_str, r.name.name, arr_suffix));
                        }
                    } else {
                        self.line(&format!("{} {}{};", ty_str, r.name.name, arr_suffix));
                    }
                }
                ModuleBodyItem::LetBinding(l) => {
                    // Destructuring: `let {a, b} = expr;` — emit one
                    // wire + assignment per bound field, using struct-field
                    // access on the original RHS. The RHS is re-emitted
                    // per binding; structurally-identical expressions are
                    // fine at this stage (synth CSE handles it).
                    if !l.destructure_fields.is_empty() {
                        // Special case: RHS is `vec.find_first(pred)`.
                        // Emit the raw OR + priority encoder directly so we
                        // don't pay for the bulky struct-literal-then-field
                        // access shape. Widths come from the synthesized
                        // __ArchFindResult_<W> name.
                        if let ExprKind::MethodCall(recv, mname, margs) = &l.value.kind {
                            if mname.name == "find_first" {
                                let recv_str = self.emit_expr_str(recv);
                                let n = match &recv.kind {
                                    ExprKind::Ident(nm) => self.vec_sizes.get(nm).copied(),
                                    // `(uint_expr as Vec<T, N>).find_first(...)`
                                    // — extract N from the cast's target type.
                                    ExprKind::Cast(_, ty) => match &**ty {
                                        TypeExpr::Vec(_, size) => match &size.kind {
                                            ExprKind::Literal(LitKind::Dec(n))
                                            | ExprKind::Literal(LitKind::Hex(n))
                                            | ExprKind::Literal(LitKind::Bin(n))
                                            | ExprKind::Literal(LitKind::Sized(_, n)) => {
                                                Some(*n as u32)
                                            }
                                            ExprKind::Ident(name) => {
                                                self.symbols.globals.get(name)
                                                    .and_then(|(s, _)| match s {
                                                        crate::resolve::Symbol::Param(_) => None,
                                                        _ => None,
                                                    })
                                                    .or_else(|| {
                                                        // Fall back to the param's default if it's a const literal.
                                                        for it in &self.source.items {
                                                            if let Item::Module(m) = it {
                                                                if m.name.name == self.current_construct {
                                                                    for p in &m.params {
                                                                        if p.name.name == *name {
                                                                            if let Some(d) = &p.default {
                                                                                if let ExprKind::Literal(LitKind::Dec(n)) = &d.kind {
                                                                                    return Some(*n as u32);
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                        None
                                                    })
                                            }
                                            _ => None,
                                        },
                                        _ => None,
                                    },
                                    _ => None,
                                };
                                if let Some(n) = n {
                                    let idx_w = crate::width::index_width(n as u64);
                                    // Record width so the typedef still emits
                                    // (field access paths may still reference
                                    // the struct type).
                                    self.find_first_widths.borrow_mut().insert(idx_w);
                                    // Emit per-iteration predicate strings.
                                    let emit_at_i = |cg: &Codegen, i: u32| -> String {
                                        let this = cg as *const Codegen as *mut Codegen;
                                        unsafe {
                                            (*this).ident_subst.insert(
                                                "item".to_string(),
                                                format!("{recv_str}[{i}]"),
                                            );
                                            (*this).ident_subst.insert(
                                                "index".to_string(),
                                                format!("{idx_w}'d{i}"),
                                            );
                                        }
                                        let s = cg.emit_expr_str(&margs[0]);
                                        unsafe {
                                            (*this).ident_subst.remove("item");
                                            (*this).ident_subst.remove("index");
                                        }
                                        s
                                    };
                                    let hits: Vec<String> =
                                        (0..n).map(|i| emit_at_i(self, i)).collect();
                                    let found_expr = hits.join(" || ");
                                    let mut idx_expr = format!("{idx_w}'d0");
                                    for i in (0..n).rev() {
                                        let hit = &hits[i as usize];
                                        idx_expr = format!("({hit}) ? {idx_w}'d{i} : {idx_expr}");
                                    }
                                    for bind in &l.destructure_fields {
                                        match bind.name.as_str() {
                                            "found" => {
                                                self.line("logic found;");
                                                self.line(&format!("assign found = {found_expr};"));
                                            }
                                            "index" => {
                                                self.line(&format!(
                                                    "logic [{}:0] index;",
                                                    idx_w.saturating_sub(1)
                                                ));
                                                self.line(&format!("assign index = {idx_expr};"));
                                            }
                                            _ => {}
                                        }
                                    }
                                    continue;
                                }
                            }
                        }
                        let rhs_ty = self.infer_expr_struct_name(&l.value);
                        let val_str = self.emit_expr_str(&l.value);
                        for bind in &l.destructure_fields {
                            if let Some(field_ty) = rhs_ty
                                .as_ref()
                                .and_then(|sname| self.struct_field_type(sname, &bind.name))
                            {
                                let (ty_str, arr_suffix) =
                                    self.emit_type_and_array_suffix(&field_ty);
                                self.line(&format!("{} {}{};", ty_str, bind.name, arr_suffix));
                                self.line(&format!(
                                    "assign {} = {}.{};",
                                    bind.name, val_str, bind.name
                                ));
                            } else {
                                // Fallback: struct type unknown at codegen — emit as logic.
                                self.line(&format!("logic {};", bind.name));
                                self.line(&format!(
                                    "assign {} = {}.{};",
                                    bind.name, val_str, bind.name
                                ));
                            }
                        }
                        continue;
                    }
                    // Special case: `let x: T = match scrut ... end match;` emits as
                    // `always_comb` with `case` instead of a deeply-nested ternary.
                    // Threshold: 3+ arms makes the ternary chain unreadable.
                    if let ExprKind::ExprMatch(scrut, arms) = &l.value.kind {
                        if arms.len() >= 3 {
                            if let Some(ty) = &l.ty {
                                let (ty_str, arr_suffix) = self.emit_type_and_array_suffix(ty);
                                self.line(&format!("{} {}{};", ty_str, l.name.name, arr_suffix));
                            }
                            let scrut_str = self.emit_expr_str(scrut);
                            self.line("always_comb begin");
                            self.indent += 1;
                            // Default to '0 (covers the unmatched-pattern case explicitly)
                            self.line(&format!("{} = '0;", l.name.name));
                            self.line(&format!("case ({})", scrut_str));
                            self.indent += 1;
                            for arm in arms {
                                let pat = self.emit_pattern(&arm.pattern);
                                let val_str = self.emit_expr_str(&arm.value);
                                self.line(&format!("{}: {} = {};", pat, l.name.name, val_str));
                            }
                            self.indent -= 1;
                            self.line("endcase");
                            self.indent -= 1;
                            self.line("end");
                            continue;
                        }
                    }
                    let val_str = self.emit_expr_str(&l.value);
                    if let Some(ty) = &l.ty {
                        // Skip the decl line if it was hoisted in the
                        // pre-emit pass above — but still emit the
                        // `assign` here in source position.
                        if !pre_emitted_let_names.contains(&l.name.name) {
                            let (ty_str, arr_suffix) = self.emit_type_and_array_suffix(ty);
                            self.line(&format!("{} {}{};", ty_str, l.name.name, arr_suffix));
                        }
                        let _ = ty;
                        self.line(&format!("assign {} = {};", l.name.name, val_str));
                    } else {
                        // ty=None: assignment to existing port or wire — no logic declaration
                        self.line(&format!("assign {} = {};", l.name.name, val_str));
                    }
                }
                ModuleBodyItem::CombBlock(cb) => self.emit_comb_block(cb),
                ModuleBodyItem::RegBlock(rb) => self.emit_reg_block(rb, &m_clone),
                ModuleBodyItem::LatchBlock(lb) => self.emit_latch_block(lb),
                // Output wires were declared by the pre-pass above.
                ModuleBodyItem::Inst(inst) => self.emit_inst(inst),
                ModuleBodyItem::PipeRegDecl(p) => {
                    self.emit_pipe_reg(p, &m_clone);
                }
                ModuleBodyItem::WireDecl(w) => {
                    // Bus-typed wires: flatten into individual SV signals
                    // `<wire>_<field>`. No SV interface/struct is generated
                    // for the bus; the bus exists purely as a compile-time
                    // abstraction. Record the wire in `bus_wires` so field
                    // access rewrites (see emit_expr_str) produce the flat
                    // name.
                    //
                    // `wire w: Vec<BusName, N>;` declares N bus copies with
                    // indexed names `w_0`, ..., `w_{N-1}`, accessed via
                    // `w[i].sig`. Each copy contributes its full signal set.
                    let bus_wire_info = match &w.ty {
                        TypeExpr::Named(id) => {
                            self.symbols.globals.get(&id.name).and_then(|(s, _)| {
                                if let crate::resolve::Symbol::Bus(info) = s {
                                    Some((info, id.name.clone(), None))
                                } else {
                                    None
                                }
                            })
                        }
                        TypeExpr::Vec(elem, size_expr) => match elem.as_ref() {
                            TypeExpr::Named(id) => {
                                if let Some(n) = self.eval_const_u32(size_expr, &m_clone.params) {
                                    self.symbols.globals.get(&id.name).and_then(|(s, _)| {
                                        if let crate::resolve::Symbol::Bus(info) = s {
                                            Some((info, id.name.clone(), Some((n, None))))
                                        } else {
                                            None
                                        }
                                    })
                                } else {
                                    None
                                }
                            }
                            // 2D bus wire: `wire edges: Vec<Vec<B, N>, M>;` →
                            // emit M*N*per_signal flat wires named
                            // `edges_<m>_<n>_<sig>`.
                            TypeExpr::Vec(inner_elem, inner_size) => {
                                if let TypeExpr::Named(id) = inner_elem.as_ref() {
                                    if let (Some(m_n), Some(n_n)) = (
                                        self.eval_const_u32(size_expr, &m_clone.params),
                                        self.eval_const_u32(inner_size, &m_clone.params),
                                    ) {
                                        self.symbols.globals.get(&id.name).and_then(|(s, _)| {
                                            if let crate::resolve::Symbol::Bus(info) = s {
                                                Some((
                                                    info,
                                                    id.name.clone(),
                                                    Some((m_n, Some(n_n))),
                                                ))
                                            } else {
                                                None
                                            }
                                        })
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                }
                            }
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some((info, bus_name, count)) = bus_wire_info {
                        // Register every flat per-cell name in `self.bus_wires`
                        // so downstream lookups (e.g. emit_expr_str's bus-wire
                        // detection) still work — internal name tracking stays
                        // per-cell even though the emitted SV is packed-array.
                        let cell_names: Vec<String> = match count {
                            None => vec![w.name.name.clone()],
                            Some((m_n, None)) => {
                                (0..m_n).map(|i| format!("{}_{}", w.name.name, i)).collect()
                            }
                            Some((m_n, Some(n_n))) => {
                                let mut v = Vec::with_capacity((m_n * n_n) as usize);
                                for i in 0..m_n {
                                    for j in 0..n_n {
                                        v.push(format!("{}_{}_{}", w.name.name, i, j));
                                    }
                                }
                                v
                            }
                        };
                        for nm in &cell_names {
                            self.bus_wires.insert(nm.clone(), bus_name.clone());
                        }
                        // Start with the bus's declared defaults then layer
                        // any per-wire overrides from `wire w: Vec<B<PARAM=val>, N>;`.
                        let mut param_map: std::collections::HashMap<String, &Expr> = info
                            .params
                            .iter()
                            .filter_map(|pd| pd.default.as_ref().map(|d| (pd.name.name.clone(), d)))
                            .collect();
                        for pa in &w.bus_params {
                            param_map.insert(pa.name.name.clone(), &pa.value);
                        }
                        // Build the packed outer dim string for Vec / Vec<Vec>.
                        // None  → scalar wire, no outer dim
                        // (M, None) → 1D Vec: `[M-1:0]`
                        // (M, Some(N)) → 2D Vec: `[M-1:0][N-1:0]`
                        let outer_dim: String = match count {
                            None => String::new(),
                            Some((m_n, None)) => format!("[{}:0]", m_n.saturating_sub(1)),
                            Some((m_n, Some(n_n))) => format!(
                                "[{}:0][{}:0]",
                                m_n.saturating_sub(1),
                                n_n.saturating_sub(1)
                            ),
                        };
                        for (sname, _sdir, sty) in info.effective_signals(&param_map) {
                            let subst_ty = Self::subst_type_expr(&sty, &param_map);
                            let (ty_str, arr_suffix) = self.emit_type_and_array_suffix(&subst_ty);
                            // Insert the outer packed dim between `logic` and
                            // any inner packed dim (same pattern as port emit).
                            let with_outer = if outer_dim.is_empty() {
                                ty_str.clone()
                            } else if let Some(rest) = ty_str.strip_prefix("logic ") {
                                format!("logic {} {}", outer_dim, rest)
                            } else if ty_str == "logic" {
                                format!("logic {}", outer_dim)
                            } else {
                                format!("{} {}", ty_str, outer_dim)
                            };
                            self.line(&format!(
                                "{} {}_{}{};",
                                with_outer, w.name.name, sname, arr_suffix
                            ));
                            declared_names.insert(format!("{}_{}", w.name.name, sname));
                            // Also register per-cell names so legacy lookups
                            // (e.g. driver-tracking elsewhere) find them.
                            for nm in &cell_names {
                                if nm != &w.name.name {
                                    declared_names.insert(format!("{}_{}", nm, sname));
                                }
                            }
                        }
                        declared_names.insert(w.name.name.clone());
                        continue;
                    }
                    if w.unpacked {
                        // SV unpacked-array shape (mirror of unpacked port modifier).
                        // Lets this wire mate with an `unpacked Vec<T,N>` port across
                        // an `inst` connection without Verilator rejecting the
                        // packed/unpacked shape mismatch.
                        let (base_ty, suffix) =
                            self.emit_type_and_unpacked_suffix_dir(&w.ty, w.unpacked_ascending);
                        self.line(&format!("{} {}{};", base_ty, w.name.name, suffix));
                    } else {
                        let (ty_str, arr_suffix) = self.emit_type_and_array_suffix(&w.ty);
                        self.line(&format!("{} {}{};", ty_str, w.name.name, arr_suffix));
                    }
                    declared_names.insert(w.name.name.clone());
                }
                ModuleBodyItem::Generate(ref gen) => {
                    self.emit_generate(gen);
                }
                ModuleBodyItem::Thread(_)
                | ModuleBodyItem::Resource(_)
                | ModuleBodyItem::TlmConnect(_) => {
                    // Threads and resources are lowered before codegen
                    unreachable!("thread/resource should have been lowered before codegen");
                }
                ModuleBodyItem::Assert(_) => {
                    // Collected and emitted as a group below (with translate_off/on)
                }
                ModuleBodyItem::Function(f) => {
                    self.emit_function(f);
                }
                ModuleBodyItem::TypeAlias(_) => {
                    // Type aliases are inlined by `type_alias::resolve_type_aliases`
                    // before elaboration; they should never reach codegen.
                    unreachable!("type alias should have been resolved before codegen");
                }
            }
        }

        if ghost_start < body_items.len() {
            self.line("// synopsys translate_on");
        }

        // Emit module-level assert/cover declarations (grouped with translate_off/on)
        {
            let module_asserts: Vec<&AssertDecl> = body_items
                .iter()
                .filter_map(|i| {
                    if let ModuleBodyItem::Assert(a) = i {
                        Some(a)
                    } else {
                        None
                    }
                })
                .collect();
            if !module_asserts.is_empty() {
                let clk_name = m_clone
                    .ports
                    .iter()
                    .find(|p| matches!(&p.ty, TypeExpr::Clock(_)))
                    .map(|p| p.name.name.clone())
                    .unwrap_or_else(|| "clk".to_string());
                let owned: Vec<AssertDecl> = module_asserts.into_iter().cloned().collect();
                let rst_active = Codegen::rst_active_from_ports(&m_clone.ports);
                self.emit_asserts_for_construct(
                    &owned,
                    &m_clone.name.name,
                    &clk_name,
                    rst_active.as_deref(),
                );
            }
        }

        // Emit reset-only always_ff for any reg whose decl has a
        // `reset` clause but which is never assigned in any seq block.
        // Without this, a `reg X: T reset rst => V;` paired with no
        // seq-block update vanishes from the emitted SV — the decl is
        // kept but the reset never drives the flop, leaving it at X.
        // That shape is common for spec-constant CSR fields
        // (xdebugver, mhpmevent*, vendor/arch/impl IDs, etc.).
        self.emit_orphan_reset_regs(&m_clone);

        // #1104: reset the elements of per-element-split Vec regs that no seq
        // block writes, so every element is reset in exactly one process.
        self.emit_split_uncovered_resets(&m_clone);

        // Emit guard-contract SVA: for each `reg ... guard <sig>`, prove that
        // whenever `<sig>` is high, the reg has been written at least once.
        // Uses a shadow `_<reg>_written` set on any seq-block commit (over-approx).
        //
        // Guarded by `--no-auto-asserts` (issue #649) — all of the
        // following emit only compiler-generated SVA, never user RTL, so
        // they are safe to skip wholesale.
        if !self.suppress_auto_sva {
            self.emit_guard_contracts(&m_clone);

            // Emit bounds-check SVA for runtime-indexed Vec / bit-select /
            // part-select accesses in seq/latch blocks. Mirrors arch sim's
            // _ARCH_BCHK so iverilog/Verilator/formal tools see the invariant.
            self.emit_bound_asserts(&m_clone);

            // Emit per-variant handshake protocol SVA for each bus port whose
            // bus definition contains one or more `handshake` channels.
            self.emit_handshake_asserts(&m_clone);
        }

        // Emit the synthesized credit counter + can_send wire for each
        // `send`-role credit_channel bus port on the module (PR #3b-ii).
        // Not gated — this is functional RTL (a real counter register),
        // not an assertion.
        self.emit_credit_channel_state(&m_clone);

        // Emit the target-side FIFO for each credit_channel bus port on
        // the module where this side is the receiver (PR #3b-iii). Also
        // functional RTL, not gated.
        self.emit_credit_channel_receiver_state(&m_clone);

        if !self.suppress_auto_sva {
            // Emit the Tier-2 credit_channel protocol assertions (PR #4).
            self.emit_credit_channel_asserts(&m_clone);

            // Emit TLM method request/response stability assertions.
            self.emit_tlm_method_asserts(&m_clone);
        }

        // Emit log file descriptors: initial $fopen / final $fclose
        let log_files = Self::collect_log_files(&m_clone.body);
        if !log_files.is_empty() {
            self.line("");
            self.line("// synopsys translate_off");
            for path in &log_files {
                let fd = Self::log_fd_name(path);
                self.line(&format!("integer {fd};"));
            }
            self.line("initial begin");
            self.indent += 1;
            for path in &log_files {
                let fd = Self::log_fd_name(path);
                self.line(&format!("{fd} = $fopen(\"{path}\", \"w\");"));
            }
            self.indent -= 1;
            self.line("end");
            self.line("final begin");
            self.indent += 1;
            for path in &log_files {
                let fd = Self::log_fd_name(path);
                self.line(&format!("$fclose({fd});"));
            }
            self.indent -= 1;
            self.line("end");
            self.line("// synopsys translate_on");
        }

        self.indent -= 1;
        self.line("");
        self.line("endmodule");
        self.line("");
    }

    /// Collect all unique log file paths from module body items.
    fn collect_log_files(body: &[ModuleBodyItem]) -> Vec<String> {
        let mut files = Vec::new();
        let mut seen = std::collections::HashSet::new();
        fn collect_from_comb(
            stmts: &[Stmt],
            files: &mut Vec<String>,
            seen: &mut std::collections::HashSet<String>,
        ) {
            for stmt in stmts {
                match stmt {
                    Stmt::Log(l) => {
                        if let Some(ref path) = l.file {
                            if seen.insert(path.clone()) {
                                files.push(path.clone());
                            }
                        }
                    }
                    Stmt::IfElse(ie) => {
                        collect_from_comb(&ie.then_stmts, files, seen);
                        collect_from_comb(&ie.else_stmts, files, seen);
                    }
                    Stmt::Match(m) => {
                        for arm in &m.arms {
                            collect_from_comb(&arm.body, files, seen);
                        }
                    }
                    Stmt::For(f) => {
                        collect_from_comb(&f.body, files, seen);
                    }
                    _ => {}
                }
            }
        }
        fn collect_from_seq(
            stmts: &[Stmt],
            files: &mut Vec<String>,
            seen: &mut std::collections::HashSet<String>,
        ) {
            for stmt in stmts {
                match stmt {
                    Stmt::Log(l) => {
                        if let Some(ref path) = l.file {
                            if seen.insert(path.clone()) {
                                files.push(path.clone());
                            }
                        }
                    }
                    Stmt::IfElse(ie) => {
                        collect_from_seq(&ie.then_stmts, files, seen);
                        collect_from_seq(&ie.else_stmts, files, seen);
                    }
                    Stmt::Match(m) => {
                        for arm in &m.arms {
                            collect_from_seq(&arm.body, files, seen);
                        }
                    }
                    _ => {}
                }
            }
        }
        for item in body {
            match item {
                ModuleBodyItem::CombBlock(cb) => {
                    collect_from_comb(&cb.stmts, &mut files, &mut seen)
                }
                ModuleBodyItem::RegBlock(rb) => collect_from_seq(&rb.stmts, &mut files, &mut seen),
                _ => {}
            }
        }
        files
    }

    /// Find the SV type string for a signal by looking up ports, regs, and let bindings.
    fn find_signal_sv_type(&self, name: &str, m: &ModuleDecl) -> String {
        // Check ports
        for p in &m.ports {
            if p.name.name == name {
                return self.emit_type_str(&p.ty);
            }
        }
        // Check reg decls
        for item in &m.body {
            match item {
                ModuleBodyItem::RegDecl(r) if r.name.name == name => {
                    return self.emit_type_str(&r.ty);
                }
                ModuleBodyItem::LetBinding(l) if l.name.name == name => {
                    if let Some(ty) = &l.ty {
                        return self.emit_type_str(ty);
                    }
                }
                ModuleBodyItem::PipeRegDecl(p) if p.name.name == name => {
                    // Recursively resolve from source
                    return self.find_signal_sv_type(&p.source.name, m);
                }
                ModuleBodyItem::WireDecl(w) if w.name.name == name => {
                    return self.emit_type_str(&w.ty);
                }
                _ => {}
            }
        }
        "logic".to_string() // fallback
    }

    fn emit_pipe_reg(&mut self, p: &PipeRegDecl, m: &ModuleDecl) {
        let ty_str = self.find_signal_sv_type(&p.source.name, m);

        // Build chain of names: stg1, stg2, ..., final name
        let mut chain: Vec<String> = Vec::new();
        for i in 0..p.stages {
            if i == p.stages - 1 {
                chain.push(p.name.name.clone());
            } else {
                chain.push(format!("{}_stg{}", p.name.name, i + 1));
            }
        }

        // Declare all as regs
        for name in &chain {
            self.line(&format!("{} {};", ty_str, name));
        }

        // Find clock and reset from module ports
        let clk_name = m
            .ports
            .iter()
            .find(|port| matches!(&port.ty, TypeExpr::Clock(_)))
            .map(|port| port.name.name.clone())
            .unwrap_or_else(|| "clk".to_string());

        // Reset kind AND polarity must match the module's `Reset<Kind, Level>`
        // port. Emitting a hard-coded synchronous `if (rst)` here was wrong
        // twice over: on the common active-low port it *inverted* the reset
        // (the chain held '0 during normal operation and only shifted while
        // reset was asserted), and on an async port it flopped the reset net
        // both synchronously and asynchronously within one design — which is
        // what Verilator's SYNCASYNCNET reports. arch sim already honored
        // both (`sim_codegen/mod.rs`), so the two backends disagreed.
        let rst_info = m
            .ports
            .iter()
            .find(|port| matches!(&port.ty, TypeExpr::Reset(..)))
            .map(|port| {
                let (is_async, is_low) = match &port.ty {
                    TypeExpr::Reset(kind, level) => {
                        (*kind == ResetKind::Async, *level == ResetLevel::Low)
                    }
                    _ => unreachable!(),
                };
                (port.name.name.clone(), is_async, is_low)
            });

        match &rst_info {
            Some((rst, true, is_low)) => {
                let rst_edge = if *is_low { "negedge" } else { "posedge" };
                self.line(&format!(
                    "always_ff @(posedge {} or {} {}) begin",
                    clk_name, rst_edge, rst
                ));
            }
            _ => self.line(&format!("always_ff @(posedge {}) begin", clk_name)),
        }
        self.indent += 1;

        if let Some((ref rst, _, is_low)) = rst_info {
            let rst_cond = if is_low {
                format!("(!{})", rst)
            } else {
                rst.clone()
            };
            self.line(&format!("if ({}) begin", rst_cond));
            self.indent += 1;
            for name in &chain {
                self.line(&format!("{} <= '0;", name));
            }
            self.indent -= 1;
            self.line("end else begin");
            self.indent += 1;
        }

        let mut prev = p.source.name.clone();
        for name in &chain {
            self.line(&format!("{} <= {};", name, prev));
            prev = name.clone();
        }

        if rst_info.is_some() {
            self.indent -= 1;
            self.line("end");
        }

        self.indent -= 1;
        self.line("end");
    }

    fn emit_comb_block(&mut self, cb: &CombBlock) {
        // Simple assign form only when every statement is a plain assign with
        // no match-expression RHS (those need always_comb for the case block).
        let all_simple = cb.stmts.iter().all(|s| match s {
            Stmt::Assign(a) => !matches!(a.value.kind, ExprKind::ExprMatch(..)),
            _ => false,
        });
        if all_simple {
            for stmt in &cb.stmts {
                if let Stmt::Assign(a) = stmt {
                    let val = self.emit_expr_str(&a.value);
                    let tgt = self.emit_lvalue_str(&a.target);
                    self.line(&format!("assign {} = {};", tgt, val));
                }
            }
        } else {
            self.line("always_comb begin");
            self.indent += 1;
            for stmt in &cb.stmts {
                self.emit_comb_stmt(stmt);
            }
            self.emit_comments_before(cb.span.end);
            self.indent -= 1;
            self.line("end");
        }
    }

    /// Return true if any log() statement exists anywhere in the module body.
    fn module_has_log(body: &[ModuleBodyItem]) -> bool {
        body.iter().any(|item| match item {
            ModuleBodyItem::RegBlock(rb) => rb.stmts.iter().any(Self::stmt_has_log),
            ModuleBodyItem::CombBlock(cb) => cb.stmts.iter().any(Self::stmt_has_log),
            _ => false,
        })
    }

    fn stmt_has_log(s: &Stmt) -> bool {
        match s {
            Stmt::Log(_) => true,
            Stmt::IfElse(ie) => {
                ie.then_stmts.iter().any(Self::stmt_has_log)
                    || ie.else_stmts.iter().any(Self::stmt_has_log)
            }
            Stmt::Match(m) => m.arms.iter().any(|a| a.body.iter().any(Self::stmt_has_log)),
            Stmt::Assign(_) => false,
            Stmt::For(f) => f.body.iter().any(Self::stmt_has_log),
            Stmt::Init(ib) => ib.body.iter().any(Self::stmt_has_log),
            Stmt::WaitUntil(_, _) => false,
            Stmt::DoUntil { body, .. } => body.iter().any(Self::stmt_has_log),
        }
    }

    /// Emit a for-loop (Range or ValueList) as SV.
    /// Emit the staged pipelined-operator instances bound in this module
    /// (`arch build --staged-ops`, proposal phase 3.5): one result wire +
    /// one instance of the staged datapath module per site. Emitted at the
    /// decls/rest boundary so the wire decl precedes its uses (strict
    /// decl-before-use frontends) and the connections may reference any
    /// module-scope decl.
    fn emit_staged_sites(&mut self, m: &ModuleDecl) {
        let sites: Vec<crate::pipelined_ops::StagedSite> = self
            .staged_sites
            .iter()
            .filter(|s| s.module_name == m.name.name)
            .cloned()
            .collect();
        for site in sites {
            self.staged_emitted.set(true);
            // A site with an empty instance name contributes only its module
            // text (a shared dependency such as the staged multiplier, emitted
            // once via the deduped-by-sv_module prefix) — no instance line.
            if site.instance.is_empty() {
                continue;
            }
            let w = if site.width == 1 {
                String::new()
            } else {
                format!("[{}:0] ", site.width - 1)
            };
            self.line(&format!("logic {}{};", w, site.wire));
            let mut conns = vec![format!(".clk({})", site.clk)];
            for (port, arg) in site.ports.iter().zip(site.args.iter()) {
                conns.push(format!(".{}({})", port, self.emit_expr_str(arg)));
            }
            conns.push(format!(".y({})", site.wire));
            self.line(&format!(
                "{} {} ({});",
                site.sv_module,
                site.instance,
                conns.join(", ")
            ));
        }
    }

    fn emit_reg_block(&mut self, rb: &RegBlock, m: &ModuleDecl) {
        let clk_edge = match rb.clock_edge {
            ClockEdge::Rising => "posedge",
            ClockEdge::Falling => "negedge",
        };

        // Collect all assigned register names in this block
        let mut assigned = std::collections::BTreeSet::new();
        Self::collect_assigned_roots(&rb.stmts, &mut assigned);

        // #1104: reset-bearing Vec regs written per-element at constant indices
        // across multiple seq blocks are reset per-element (see
        // split_reset_vec_regs); all other regs keep whole-vector reset.
        let split_reset_regs = self.split_reset_vec_regs(m);

        // Look up reset info for each assigned register from its RegDecl
        let reg_decls: Vec<&RegDecl> = m
            .body
            .iter()
            .filter_map(|i| {
                if let ModuleBodyItem::RegDecl(r) = i {
                    Some(r)
                } else {
                    None
                }
            })
            .collect();

        // Resolve reset info: (rst_name, is_async, is_low) for registers that have reset
        struct ResolvedReset {
            signal: String,
            is_async: bool,
            is_low: bool,
        }
        let mut reset_info: Option<ResolvedReset> = Option::None;
        let mut resets: Vec<(String, String)> = Vec::new(); // (reg_name, init_str)
        for name in &assigned {
            if name.is_empty() {
                continue;
            }
            // Look up reset info from RegDecl or port reg
            let reset_ref: Option<&RegReset> = reg_decls
                .iter()
                .find(|r| r.name.name == *name)
                .map(|r| &r.reset)
                .or_else(|| {
                    m.ports
                        .iter()
                        .find(|p| p.name.name == *name && p.reg_info.is_some())
                        .and_then(|p| p.reg_info.as_ref().map(|ri| &ri.reset))
                });
            if let Some(reg_reset) = reset_ref {
                let resolved = self.resolve_reg_reset(reg_reset, m);
                if let Some((rst_sig, is_async, is_low)) = resolved {
                    if reset_info.is_none() {
                        reset_info = Some(ResolvedReset {
                            signal: rst_sig.clone(),
                            is_async,
                            is_low,
                        });
                    }
                    let reset_val = Self::reset_value_expr(reg_reset).unwrap();
                    let init = self.emit_expr_str(reset_val);
                    resets.push((name.clone(), init));
                }
            }
        }

        if let Some(ref ri) = reset_info {
            // Build set of register names that have reset
            let reset_reg_names: std::collections::BTreeSet<String> =
                resets.iter().map(|(n, _)| n.clone()).collect();

            // Partition top-level statements by which kind of register they
            // assign to. A statement may write BOTH reset-bearing regs and
            // reset-none regs (e.g. `if cond then phase_q <= ...; addr_q <= ...; end if`
            // where phase_q has reset and addr_q is `reset none`). In that
            // case, emit the statement into BOTH the guarded (reset-edge
            // sensitivity) and unguarded (clock-only) always_ff blocks,
            // filtering each copy to keep only the assignments to its target
            // reg-kind. Otherwise yosys-slang sees an async-reset always_ff
            // with assignments to addr_q but no reset value for it, infers
            // "asynchronous load value missing", treats addr_q as having
            // undefined async-reset behavior, and constant-propagates it →
            // downstream DCE cascades and entire fanout chains disappear.
            // (Manifested in arch-ibex SoC synth: 4 prim_ram_1p banks
            // eliminated because addr_q's "undefined" status propagated
            // through the icache hit path.)
            let mut guarded_stmts: Vec<Stmt> = Vec::new();
            let mut unguarded_stmts: Vec<Stmt> = Vec::new();
            for stmt in &rb.stmts {
                let mut stmt_roots = std::collections::BTreeSet::new();
                Self::collect_assigned_roots(std::slice::from_ref(stmt), &mut stmt_roots);
                let touches_reset = stmt_roots.iter().any(|n| reset_reg_names.contains(n));
                let touches_nonreset = stmt_roots.iter().any(|n| !reset_reg_names.contains(n));
                // A `log` statement assigns no register, so it `touches` neither
                // reg-kind and the two gates below would skip it entirely — the
                // SV silently loses it while `arch sim` prints it (issue #1130,
                // an instance of the #1113 fall-through class). Route every log
                // into the guarded (reset-sensitive) always_ff, whose non-reset
                // `else` branch is the one block guaranteed to exist here and
                // the branch that matches arch sim's `!rst` gating. The
                // keeping-logs filter preserves bare and nested logs in that
                // copy; the unguarded copy keeps dropping them (ordinary
                // assignment filter) so a statement that writes both reg kinds
                // emits its log exactly once. For log-free statements the two
                // filters are identical, so partitioning is byte-unchanged.
                let has_log = Self::stmt_has_log(stmt);
                if touches_reset || has_log {
                    if let Some(filtered) =
                        Self::filter_stmt_by_assigned_set_keeping_logs(stmt, &reset_reg_names, true)
                    {
                        guarded_stmts.push(filtered);
                    }
                }
                if touches_nonreset {
                    if let Some(filtered) =
                        Self::filter_stmt_by_assigned_set(stmt, &reset_reg_names, false)
                    {
                        unguarded_stmts.push(filtered);
                    }
                }
            }

            let rst_cond_str = if ri.is_low {
                format!("(!{})", ri.signal)
            } else {
                ri.signal.clone()
            };

            // Emit always_ff with reset sensitivity for resetable registers
            if ri.is_async {
                let rst_edge = if ri.is_low { "negedge" } else { "posedge" };
                self.line(&format!(
                    "always_ff @({clk_edge} {} or {rst_edge} {}) begin",
                    rb.clock.name, ri.signal
                ));
            } else {
                self.line(&format!("always_ff @({clk_edge} {}) begin", rb.clock.name));
            }
            self.indent += 1;
            self.line(&format!("if ({rst_cond_str}) begin"));
            self.indent += 1;
            for (name, init) in &resets {
                // Look up Vec depth from reg decls OR port-reg declarations
                let reg_ty = reg_decls
                    .iter()
                    .find(|r| r.name.name == *name)
                    .map(|r| &r.ty)
                    .or_else(|| {
                        m.ports
                            .iter()
                            .find(|p| p.name.name == *name && p.reg_info.is_some())
                            .map(|p| &p.ty)
                    });
                let vec_depth = reg_ty
                    .map(|ty| {
                        let mut depth = 0u32;
                        let mut t = ty;
                        while let TypeExpr::Vec(inner, _) = t {
                            depth += 1;
                            t = inner;
                        }
                        depth
                    })
                    .unwrap_or(0);
                if split_reset_regs.contains_key(name) {
                    // #1104: this reg is reset-per-element across multiple seq
                    // blocks. Reset ONLY the constant indices THIS block writes,
                    // so each element's reset sits in the same always_ff as its
                    // data write (single driver, synthesizable). Uncovered
                    // elements are handled by emit_split_uncovered_resets.
                    let mut idxs = self
                        .const_index_writes_to(&rb.stmts, name)
                        .unwrap_or_default();
                    idxs.sort_unstable();
                    idxs.dedup();
                    for i in idxs {
                        self.line(&format!("{name}[{i}] <= {init};"));
                    }
                } else if vec_depth > 0 {
                    // Emit for-loop reset for unpacked arrays (icarus-compatible)
                    if let Some(ty) = reg_ty {
                        // Collect Vec dimensions
                        let mut dims = Vec::new();
                        let mut t = ty;
                        while let TypeExpr::Vec(inner, size) = t {
                            dims.push(self.emit_expr_str(size));
                            t = inner;
                        }
                        // Generate nested for-loops
                        let idx_vars: Vec<String> =
                            (0..dims.len()).map(|d| format!("__ri{d}")).collect();
                        for (d, dim_size) in dims.iter().enumerate() {
                            self.line(&format!(
                                "for (int {} = 0; {} < {}; {}++) begin",
                                idx_vars[d], idx_vars[d], dim_size, idx_vars[d]
                            ));
                            self.indent += 1;
                        }
                        let idx_str: String = idx_vars.iter().map(|v| format!("[{v}]")).collect();
                        self.line(&format!("{name}{idx_str} <= {init};"));
                        for _ in 0..dims.len() {
                            self.indent -= 1;
                            self.line("end");
                        }
                    }
                } else {
                    self.line(&format!("{name} <= {init};"));
                }
            }
            self.indent -= 1;
            self.line("end else begin");
            self.indent += 1;
            for stmt in &guarded_stmts {
                if let Stmt::Init(ib) = stmt {
                    let port = m.ports.iter().find(|p| p.name.name == ib.reset_signal.name);
                    let is_low = port.map_or(false, |p| {
                        matches!(&p.ty, TypeExpr::Reset(_, ResetLevel::Low))
                    });
                    let cond = if is_low {
                        format!("(!{})", ib.reset_signal.name)
                    } else {
                        ib.reset_signal.name.clone()
                    };
                    self.line(&format!("if ({cond}) begin"));
                    self.indent += 1;
                    for s in &ib.body {
                        self.emit_reg_stmt(s);
                    }
                    self.indent -= 1;
                    self.line("end");
                } else {
                    self.emit_reg_stmt(stmt);
                }
            }
            self.emit_comments_before(rb.span.end);
            self.indent -= 1;
            self.line("end");
            self.indent -= 1;
            self.line("end");

            // Emit separate always_ff WITHOUT reset sensitivity for non-reset registers.
            // Mixing resetable and non-resetable regs in one always_ff with async reset
            // in the sensitivity list causes synthesis tools to infer unintended clock
            // gating on the reset path for the non-reset registers.
            if !unguarded_stmts.is_empty() {
                self.line(&format!("always_ff @({clk_edge} {}) begin", rb.clock.name));
                self.indent += 1;
                for stmt in &unguarded_stmts {
                    if let Stmt::Init(ib) = stmt {
                        let port = m.ports.iter().find(|p| p.name.name == ib.reset_signal.name);
                        let is_low = port.map_or(false, |p| {
                            matches!(&p.ty, TypeExpr::Reset(_, ResetLevel::Low))
                        });
                        let cond = if is_low {
                            format!("(!{})", ib.reset_signal.name)
                        } else {
                            ib.reset_signal.name.clone()
                        };
                        self.line(&format!("if ({cond}) begin"));
                        self.indent += 1;
                        for s in &ib.body {
                            self.emit_reg_stmt(s);
                        }
                        self.indent -= 1;
                        self.line("end");
                    } else {
                        self.emit_reg_stmt(stmt);
                    }
                }
                self.emit_comments_before(rb.span.end);
                self.indent -= 1;
                self.line("end");
            }
        } else {
            // No registers with declared reset.
            // Check for explicit `init on rst.asserted` blocks — these drive async sensitivity.
            let init_block = rb.stmts.iter().find_map(|s| {
                if let Stmt::Init(ib) = s {
                    Some(ib)
                } else {
                    None
                }
            });
            let async_asserted = if let Some(ib) = init_block {
                // Determine async/sync and polarity from the referenced reset port
                m.ports
                    .iter()
                    .find(|p| p.name.name == ib.reset_signal.name)
                    .and_then(|p| {
                        if let TypeExpr::Reset(ResetKind::Async, level) = &p.ty {
                            Some((ib.reset_signal.name.clone(), *level == ResetLevel::Low))
                        } else {
                            None
                        }
                    })
            } else {
                // Still check for `rst.asserted` expressions in the body — if any reference an
                // async reset port, we must add the async edge to the sensitivity list.
                Self::find_asserted_async_reset(&rb.stmts, &m.ports)
            };
            let sens = if let Some((ref rst_sig, is_low)) = async_asserted {
                let rst_edge = if is_low { "negedge" } else { "posedge" };
                format!(
                    "always_ff @({clk_edge} {} or {rst_edge} {rst_sig}) begin",
                    rb.clock.name
                )
            } else {
                format!("always_ff @({clk_edge} {}) begin", rb.clock.name)
            };
            self.line(&sens);
            self.indent += 1;
            for stmt in &rb.stmts {
                if let Stmt::Init(ib) = stmt {
                    // Emit as an explicit `if (rst_cond) begin ... end` block
                    let port = m.ports.iter().find(|p| p.name.name == ib.reset_signal.name);
                    let is_low = port.map_or(false, |p| {
                        matches!(&p.ty, TypeExpr::Reset(_, ResetLevel::Low))
                    });
                    let cond = if is_low {
                        format!("(!{})", ib.reset_signal.name)
                    } else {
                        ib.reset_signal.name.clone()
                    };
                    self.line(&format!("if ({cond}) begin"));
                    self.indent += 1;
                    for s in &ib.body {
                        self.emit_reg_stmt(s);
                    }
                    self.indent -= 1;
                    self.line("end");
                } else {
                    self.emit_reg_stmt(stmt);
                }
            }
            self.emit_comments_before(rb.span.end);
            self.indent -= 1;
            self.line("end");
        }
    }

    /// Scan statements for `name.asserted` where `name` is an async Reset port.
    /// Returns `Some((signal_name, is_low))` for the first one found.
    fn find_asserted_async_reset(stmts: &[Stmt], ports: &[PortDecl]) -> Option<(String, bool)> {
        fn scan_expr(expr: &Expr, ports: &[PortDecl]) -> Option<(String, bool)> {
            if let ExprKind::FieldAccess(base, field) = &expr.kind {
                if field.name == "asserted" {
                    if let ExprKind::Ident(name) = &base.kind {
                        if let Some(port) = ports.iter().find(|p| p.name.name == *name) {
                            if let TypeExpr::Reset(ResetKind::Async, level) = &port.ty {
                                return Some((name.clone(), *level == ResetLevel::Low));
                            }
                        }
                    }
                }
            }
            // Recurse into sub-expressions
            match &expr.kind {
                ExprKind::Binary(_, l, r) => scan_expr(l, ports).or_else(|| scan_expr(r, ports)),
                ExprKind::Unary(_, inner) | ExprKind::FieldAccess(inner, _) => {
                    scan_expr(inner, ports)
                }
                ExprKind::Ternary(c, t, e) => scan_expr(c, ports)
                    .or_else(|| scan_expr(t, ports))
                    .or_else(|| scan_expr(e, ports)),
                ExprKind::MethodCall(base, _, args) => {
                    scan_expr(base, ports).or_else(|| args.iter().find_map(|a| scan_expr(a, ports)))
                }
                ExprKind::Index(base, idx) => {
                    scan_expr(base, ports).or_else(|| scan_expr(idx, ports))
                }
                ExprKind::Cast(inner, _) => scan_expr(inner, ports),
                _ => None,
            }
        }
        fn scan_stmt(stmt: &Stmt, ports: &[PortDecl]) -> Option<(String, bool)> {
            match stmt {
                Stmt::Assign(a) => scan_expr(&a.value, ports),
                Stmt::IfElse(ie) => scan_expr(&ie.cond, ports)
                    .or_else(|| ie.then_stmts.iter().find_map(|s| scan_stmt(s, ports)))
                    .or_else(|| ie.else_stmts.iter().find_map(|s| scan_stmt(s, ports))),
                Stmt::For(f) => f.body.iter().find_map(|s| scan_stmt(s, ports)),
                Stmt::Match(m) => m
                    .arms
                    .iter()
                    .find_map(|arm| arm.body.iter().find_map(|s| scan_stmt(s, ports))),
                _ => None,
            }
        }
        stmts.iter().find_map(|s| scan_stmt(s, ports))
    }

    fn emit_latch_block(&mut self, lb: &LatchBlock) {
        self.line(&format!("always_latch begin"));
        self.indent += 1;
        self.line(&format!("if ({}) begin", lb.enable.name));
        self.indent += 1;
        for stmt in &lb.stmts {
            self.emit_stmt(stmt, AssignCtx::Blocking);
        }
        self.indent -= 1;
        self.line("end");
        self.indent -= 1;
        self.line("end");
    }

    /// Resolve a register's reset info: returns Some((signal_name, is_async, is_low))
    /// or None if the register has no reset.
    /// Extract the reset value expression from a RegReset variant.
    /// Emit `always_ff` reset assignments for registers that have a
    /// `reset` clause on their decl but are never assigned in any seq
    /// block. Without this, the reset clause is silently dropped and
    /// the flop sits at X after reset (Verilator lints as UNDRIVEN).
    ///
    /// Clock source: we prefer a clock that's already the `seq on
    /// <clk>` for some RegBlock in this module (preserves clock-domain
    /// grouping with the rest of the flops). If the module has no
    /// RegBlocks at all, fall back to the first `Clock`-typed input
    /// Walk `stmts` and collect the constant element indices written to the
    /// 1-D Vec reg `name`. Returns `Some(indices)` iff **every** assignment
    /// whose LHS root is `name` targets exactly `name[<const>]` (a 1-D
    /// constant-index path); returns `None` the moment any write to `name` is
    /// a whole-reg write, a dynamic / loop-iterator index, a field access, or
    /// a multi-dimensional index — in which case the reg must keep its
    /// whole-vector reset emission (byte-identical to pre-#1104).
    fn const_index_writes_to(&self, stmts: &[Stmt], name: &str) -> Option<Vec<u32>> {
        let mut out = Vec::new();
        if Self::walk_const_index_writes(stmts, name, &mut out) {
            Some(out)
        } else {
            None
        }
    }

    /// Only literals can be enumerated without freezing an SV parameter.
    fn literal_u32(e: &Expr) -> Option<u32> {
        match &e.kind {
            ExprKind::Literal(LitKind::Dec(v))
            | ExprKind::Literal(LitKind::Hex(v))
            | ExprKind::Literal(LitKind::Bin(v)) => u32::try_from(*v).ok(),
            ExprKind::Literal(LitKind::Sized(_, v)) => u32::try_from(*v).ok(),
            _ => None,
        }
    }

    fn walk_const_index_writes(stmts: &[Stmt], name: &str, out: &mut Vec<u32>) -> bool {
        for stmt in stmts {
            match stmt {
                Stmt::Assign(a) => {
                    if Self::expr_root_name(&a.target) == name {
                        match &a.target.kind {
                            ExprKind::Index(base, idx) if matches!(&base.kind, ExprKind::Ident(n) if n == name) =>
                            {
                                match Self::literal_u32(idx) {
                                    Some(k) => out.push(k),
                                    // Dynamic / loop-iterator / param-dependent
                                    // index: not splittable.
                                    None => return false,
                                }
                            }
                            // Whole-reg write, struct field, or nested/multi-dim
                            // index — keep whole-vector reset.
                            _ => return false,
                        }
                    }
                }
                Stmt::IfElse(ie) => {
                    if !Self::walk_const_index_writes(&ie.then_stmts, name, out) {
                        return false;
                    }
                    if !Self::walk_const_index_writes(&ie.else_stmts, name, out) {
                        return false;
                    }
                }
                Stmt::Match(mm) => {
                    for arm in &mm.arms {
                        if !Self::walk_const_index_writes(&arm.body, name, out) {
                            return false;
                        }
                    }
                }
                Stmt::For(f) => {
                    // A `for` body that writes `name` almost certainly does so
                    // at a loop-iterator (dynamic) index; bail conservatively if
                    // it touches `name` at all so the whole-vector reset stands.
                    let mut touched = std::collections::BTreeSet::new();
                    Self::collect_assigned_roots(&f.body, &mut touched);
                    if touched.contains(name) {
                        return false;
                    }
                }
                Stmt::Init(ib) => {
                    if !Self::walk_const_index_writes(&ib.body, name, out) {
                        return false;
                    }
                }
                Stmt::DoUntil { body, .. } => {
                    if !Self::walk_const_index_writes(body, name, out) {
                        return false;
                    }
                }
                Stmt::Log(_) | Stmt::WaitUntil(_, _) => {}
            }
        }
        true
    }

    /// #1104: identify reset-bearing 1-D `Vec` regs that are
    /// written **per-element at constant indices across two or more `seq`
    /// blocks**. For those, emitting the whole-vector reset in every block's
    /// `always_ff` multiply-drives the reg under reset — `arch check` accepts
    /// it and Verilator tolerates it (every path writes the same value) but
    /// real synthesis (yosys) rejects every bit as having conflicting drivers.
    ///
    /// Returns, per eligible reg name, the size, the covered element indices
    /// (union written by any block), and the clock name + edge to use for the
    /// uncovered-element reset block. Only regs that pass the full fence appear;
    /// every other reg keeps byte-identical whole-vector reset emission. A reg
    /// is excluded when: it is multidimensional;
    /// any write is not a clean literal-index path; it is written in a single
    /// block; or the blocks writing it disagree on clock or edge.
    fn split_reset_vec_regs(
        &self,
        m: &ModuleDecl,
    ) -> std::collections::BTreeMap<String, SplitReset> {
        use std::collections::{BTreeMap, BTreeSet};
        // Candidate reset-bearing, 1-D Vec regs.
        let mut size_of: BTreeMap<String, Option<u32>> = BTreeMap::new();
        for item in &m.body {
            if let ModuleBodyItem::RegDecl(r) = item {
                if matches!(r.reset, RegReset::None) {
                    continue;
                }
                if let TypeExpr::Vec(elem, size_expr) = &r.ty {
                    if matches!(**elem, TypeExpr::Vec(..)) {
                        continue; // 1-D only in v1
                    }
                    let size = Self::literal_u32(size_expr);
                    if size != Some(0) {
                        size_of.insert(r.name.name.clone(), size);
                    }
                }
            }
        }
        let mut result: BTreeMap<String, SplitReset> = BTreeMap::new();
        if size_of.is_empty() {
            return result;
        }
        for (name, size) in &size_of {
            let mut blocks_writing = 0u32;
            let mut covered: BTreeSet<u32> = BTreeSet::new();
            let mut eligible = true;
            // Clock/edge agreement across the blocks that write this reg — the
            // uncovered-reset block must use that exact clock + edge, and a reg
            // split across disagreeing clocks is not a safe split at all.
            let mut clk: Option<(String, &'static str)> = None;
            for item in &m.body {
                let ModuleBodyItem::RegBlock(rb) = item else {
                    continue;
                };
                match self.const_index_writes_to(&rb.stmts, name) {
                    Some(idxs) => {
                        if !idxs.is_empty() {
                            blocks_writing += 1;
                            covered.extend(idxs);
                            let edge = match rb.clock_edge {
                                ClockEdge::Rising => "posedge",
                                ClockEdge::Falling => "negedge",
                            };
                            match &clk {
                                None => clk = Some((rb.clock.name.clone(), edge)),
                                Some((c, e)) if *c == rb.clock.name && *e == edge => {}
                                Some(_) => {
                                    eligible = false;
                                    break;
                                }
                            }
                        }
                    }
                    None => {
                        eligible = false;
                        break;
                    }
                }
            }
            if eligible && blocks_writing >= 2 {
                if let Some((clk_name, clk_edge)) = clk {
                    result.insert(
                        name.clone(),
                        SplitReset {
                            size: *size,
                            covered,
                            clk_name,
                            clk_edge,
                        },
                    );
                }
            }
        }
        result
    }

    /// #1104 companion: for each split-reset reg whose element coverage is
    /// partial (some indices written by no `seq` block), emit a
    /// reset-only `always_ff` that resets exactly those uncovered elements —
    /// so every element is reset in exactly one process (single driver),
    /// mirroring `emit_orphan_reset_regs`. Symbolic bounds use a generate-if so
    /// overrides can add lanes without adding drivers to the written lanes.
    fn emit_split_uncovered_resets(&mut self, m: &ModuleDecl) {
        use std::collections::BTreeMap;
        let split = self.split_reset_vec_regs(m);
        if split.is_empty() {
            return;
        }
        struct Uncov {
            name: String,
            idx: u32,
            init: String,
        }
        // Group by (clk_name, clk_edge, reset_signal, is_async, is_low) → one
        // always_ff per group. The clock + edge come from the blocks that write
        // the reg (carried in SplitReset), NOT a module-wide guess — a
        // falling-edge or multi-clock module must reset the uncovered elements
        // on the same edge the covered ones use.
        let mut groups: BTreeMap<(String, &'static str, String, bool, bool), Vec<Uncov>> =
            BTreeMap::new();
        for item in &m.body {
            let ModuleBodyItem::RegDecl(r) = item else {
                continue;
            };
            let Some(info) = split.get(&r.name.name) else {
                continue;
            };
            let Some((signal, is_async, is_low)) = self.resolve_reg_reset(&r.reset, m) else {
                continue;
            };
            let init =
                self.emit_expr_str(Self::reset_value_expr(&r.reset).expect("non-None reset"));
            let Some(size) = info.size else {
                let TypeExpr::Vec(_, bound) = &r.ty else {
                    unreachable!("only Vec regs have split resets")
                };
                let name = &r.name.name;
                let bound = self.emit_expr_str(bound);
                let unused = info
                    .covered
                    .iter()
                    .map(|idx| format!("__ri0 != {idx}"))
                    .collect::<Vec<_>>()
                    .join(" && ");
                // A genvar gives each remaining lane a static lvalue. Do not
                // evaluate the bound using the module's default parameters.
                self.line(&format!("for (genvar __ri0 = 0; __ri0 < {bound}; __ri0++) begin : __reset_unwritten_{name}"));
                self.indent += 1;
                self.line(&format!("if ({unused}) begin : unused_lane"));
                self.indent += 1;
                let mut sensitivity = format!("{} {}", info.clk_edge, info.clk_name);
                if is_async {
                    let edge = if is_low { "negedge" } else { "posedge" };
                    sensitivity.push_str(&format!(" or {edge} {signal}"));
                }
                let neg = if is_low { "!" } else { "" };
                self.line(&format!("always_ff @({sensitivity}) begin"));
                self.indent += 1;
                self.line(&format!("if ({neg}{signal}) {name}[__ri0] <= {init};"));
                for _ in 0..3 {
                    self.indent -= 1;
                    self.line("end");
                }
                continue;
            };
            for idx in (0..size).filter(|i| !info.covered.contains(i)) {
                groups
                    .entry((
                        info.clk_name.clone(),
                        info.clk_edge,
                        signal.clone(),
                        is_async,
                        is_low,
                    ))
                    .or_default()
                    .push(Uncov {
                        name: r.name.name.clone(),
                        idx,
                        init: init.clone(),
                    });
            }
        }
        if groups.is_empty() {
            return;
        }
        for ((clk_name, clk_edge, signal, is_async, is_low), items) in &groups {
            let rst_cond = if *is_low {
                format!("(!{})", signal)
            } else {
                signal.clone()
            };
            if *is_async {
                let rst_edge = if *is_low { "negedge" } else { "posedge" };
                self.line(&format!(
                    "always_ff @({} {} or {} {}) begin",
                    clk_edge, clk_name, rst_edge, signal
                ));
            } else {
                self.line(&format!("always_ff @({} {}) begin", clk_edge, clk_name));
            }
            self.indent += 1;
            self.line(&format!("if ({}) begin", rst_cond));
            self.indent += 1;
            for u in items {
                self.line(&format!("{}[{}] <= {};", u.name, u.idx, u.init));
            }
            self.indent -= 1;
            self.line("end");
            self.indent -= 1;
            self.line("end");
        }
    }

    /// port — by construction that's the only clock the orphan reg can
    /// belong to in a well-formed module.
    ///
    /// Orphans are grouped by (clock, reset_signal, is_async, is_low)
    /// so each group becomes exactly one `always_ff`.
    fn emit_orphan_reset_regs(&mut self, m: &ModuleDecl) {
        // 1. Collect names assigned in any RegBlock.
        let mut assigned_in_any_block = std::collections::BTreeSet::new();
        for item in &m.body {
            if let ModuleBodyItem::RegBlock(rb) = item {
                Self::collect_assigned_roots(&rb.stmts, &mut assigned_in_any_block);
            }
        }

        // 2. Find orphans: RegDecls with reset != None and not assigned.
        #[derive(Debug)]
        struct Orphan<'a> {
            name: String,
            init: String,
            reset_signal: String,
            is_async: bool,
            is_low: bool,
            ty: &'a TypeExpr,
        }

        let mut orphans: Vec<Orphan> = Vec::new();
        for item in &m.body {
            let ModuleBodyItem::RegDecl(r) = item else {
                continue;
            };
            if matches!(r.reset, RegReset::None) {
                continue;
            }
            if assigned_in_any_block.contains(&r.name.name) {
                continue;
            }
            let Some((signal, is_async, is_low)) = self.resolve_reg_reset(&r.reset, m) else {
                // Reset resolution failed (malformed decl after typecheck —
                // shouldn't happen, but guard anyway).
                continue;
            };
            let val_expr = Self::reset_value_expr(&r.reset).expect("non-None reset has value");
            let init = self.emit_expr_str(val_expr);
            orphans.push(Orphan {
                name: r.name.name.clone(),
                init,
                reset_signal: signal,
                is_async,
                is_low,
                ty: &r.ty,
            });
        }

        if orphans.is_empty() {
            return;
        }

        // 3. Pick a clock. Prefer one used by an existing RegBlock so
        // the orphans land in the same clock domain as the other
        // flops. Fall back to the first Clock-typed input port.
        let rb_clock: Option<&Ident> = m.body.iter().find_map(|i| {
            if let ModuleBodyItem::RegBlock(rb) = i {
                Some(&rb.clock)
            } else {
                None
            }
        });
        let port_clock = m
            .ports
            .iter()
            .find(|p| matches!(&p.ty, TypeExpr::Clock(_)))
            .map(|p| &p.name);
        let Some(clock_ident) = rb_clock.or(port_clock) else {
            // No clock available — can't emit a clocked reset. Leave
            // the reg as-is; Verilator will still warn, but that's
            // a more fundamental design issue the user needs to fix.
            return;
        };
        let clk_name = &clock_ident.name;

        // 4. Group by (reset_signal, is_async, is_low). We collapse
        // orphans into one always_ff per group.
        let mut groups: std::collections::BTreeMap<(String, bool, bool), Vec<&Orphan>> =
            std::collections::BTreeMap::new();
        for o in &orphans {
            groups
                .entry((o.reset_signal.clone(), o.is_async, o.is_low))
                .or_default()
                .push(o);
        }

        // 5. Emit one always_ff per group.
        for ((reset_signal, is_async, is_low), group) in &groups {
            let rst_cond = if *is_low {
                format!("(!{})", reset_signal)
            } else {
                reset_signal.clone()
            };
            if *is_async {
                let rst_edge = if *is_low { "negedge" } else { "posedge" };
                self.line(&format!(
                    "always_ff @(posedge {} or {} {}) begin",
                    clk_name, rst_edge, reset_signal
                ));
            } else {
                self.line(&format!("always_ff @(posedge {}) begin", clk_name));
            }
            self.indent += 1;
            self.line(&format!("if ({}) begin", rst_cond));
            self.indent += 1;
            for o in group {
                self.emit_reset_only_assignment(o.name.as_str(), o.ty, o.init.as_str());
            }
            self.indent -= 1;
            self.line("end");
            self.indent -= 1;
            self.line("end");
        }
    }

    /// Emit a single `<name> <= <init>;` with for-loop unpacking if the
    /// reg is a Vec (unpacked array). Mirrors the per-name emission in
    /// `emit_reg_block`'s reset branch, just factored out for reuse.
    fn emit_reset_only_assignment(&mut self, name: &str, ty: &TypeExpr, init: &str) {
        // Collect Vec dimensions (outermost first — same order as the
        // SV unpacked-array suffix).
        let mut dims: Vec<String> = Vec::new();
        let mut t = ty;
        while let TypeExpr::Vec(inner, size) = t {
            dims.push(self.emit_expr_str(size));
            t = inner;
        }
        if dims.is_empty() {
            self.line(&format!("{name} <= {init};"));
            return;
        }
        let idx_vars: Vec<String> = (0..dims.len()).map(|d| format!("__ri{d}")).collect();
        for (d, dim_size) in dims.iter().enumerate() {
            self.line(&format!(
                "for (int {} = 0; {} < {}; {}++) begin",
                idx_vars[d], idx_vars[d], dim_size, idx_vars[d]
            ));
            self.indent += 1;
        }
        let idx_str: String = idx_vars.iter().map(|v| format!("[{v}]")).collect();
        self.line(&format!("{name}{idx_str} <= {init};"));
        for _ in 0..dims.len() {
            self.indent -= 1;
            self.line("end");
        }
    }
}
