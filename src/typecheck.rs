use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::ast::*;
use crate::diagnostics::{span_to_source_span, CompileError, CompileWarning};
use crate::lexer::Span;
use crate::resolve::{Symbol, SymbolTable};

/// Resolved type information
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ty {
    UInt(u32),
    SInt(u32),
    Bool,
    /// IEEE-754 binary32 (1+8+23 = 32 bits). Stored/carried as 32 bits.
    FP32,
    /// bfloat16 (1+8+7 = 16 bits). Stored/carried as 16 bits.
    BF16,
    /// OCP OFP8 E4M3 (1+4+3 = 8 bits): no infinities, sole NaN S.1111.111.
    FP8E4M3,
    /// FP8 E5M2 (1+5+2 = 8 bits): IEEE-style (5,3) with infinities.
    FP8E5M2,
    FP4E2M1,
    FP6E2M3,
    FP6E3M2,
    /// The MX block scale type. Deliberately NOT a float: see `is_float`.
    E8M0,
    /// The NVFP4 block scale type. Like `E8M0` it is a SCALE, not a float —
    /// but unlike E8M0 it has a mantissa (so its value is not a power of two)
    /// and it has a zero. Numerically it is `FP8E4M3` restricted to sign 0.
    UE4M3,
    Clock(String),                // domain name
    Reset(ResetKind, ResetLevel), // always concrete (Param resolved during elaboration)
    Vec(Box<Ty>, u32),
    /// `ScaledVec<Elem, N, Scale>` — element type, block size, scale type.
    ///
    /// NOT an aggregate: this is one packed word of `scale_w + N*elem_w` bits
    /// (proposal §3.2). It carries no arithmetic, no comparison, and no
    /// indexing — OCP MX defines exactly one operation on blocks, so anything
    /// else would be invented semantics.
    ScaledVec(Box<Ty>, u32, Box<Ty>),
    Struct(String),
    Enum(String, u32), // name, bit width
    Bus(String),       // bus type name
    Todo,
    Error,
}

impl Ty {
    /// True for the floating-point types (FP32, BF16).
    /// Is this a floating-point *carrier*? True for every float format,
    /// including (in future) storage-only ones. Gates conversions, width
    /// rules and assignability — everything that works on the bit pattern
    /// regardless of whether operators exist.
    pub fn is_float(&self) -> bool {
        matches!(
            self,
            Ty::FP32
                | Ty::BF16
                | Ty::FP8E4M3
                | Ty::FP8E5M2
                | Ty::FP4E2M1
                | Ty::FP6E2M3
                | Ty::FP6E3M2
        )
    }

    /// Does this float carry an arithmetic surface (`+ - *`, `fma`,
    /// compares)?
    ///
    /// Split out from [`Ty::is_float`] because the two are about to diverge:
    /// the sub-8-bit OCP formats (E2M1/E2M3/E3M2) are storage-only — no
    /// shipping ISA exposes scalar arithmetic on them, and E2M1 has no NaN
    /// encoding at all. They must be *carriers* (conversions, literals) while
    /// rejecting `a + b` at the type checker with a clean span, rather than
    /// interpolating an `arch_e2m1_add` that no backend defines and failing
    /// late in Verilator / z3 / g++.
    ///
    /// Every format shipped today is arithmetic-capable, so this is
    /// currently equivalent to `is_float()` — deliberately inert until the
    /// first storage-only format lands.
    pub fn is_float_arith(&self) -> bool {
        match self {
            Ty::FP32 => crate::fp_format::by_id(crate::fp_format::FpFormatId::Fp32).arith,
            Ty::BF16 => crate::fp_format::by_id(crate::fp_format::FpFormatId::Bf16).arith,
            Ty::FP8E4M3 => crate::fp_format::by_id(crate::fp_format::FpFormatId::E4m3).arith,
            Ty::FP8E5M2 => crate::fp_format::by_id(crate::fp_format::FpFormatId::E5m2).arith,
            Ty::FP4E2M1 => crate::fp_format::by_id(crate::fp_format::FpFormatId::E2m1).arith,
            Ty::FP6E2M3 => crate::fp_format::by_id(crate::fp_format::FpFormatId::E2m3).arith,
            Ty::FP6E3M2 => crate::fp_format::by_id(crate::fp_format::FpFormatId::E3m2).arith,
            _ => false,
        }
    }
}

#[derive(Clone)]
pub(crate) enum HandshakePayloadGuard {
    Field(String),
    ReqAck2PhasePending {
        req_field: String,
        ack_field: String,
    },
}

impl HandshakePayloadGuard {
    fn display(&self, port: &str) -> String {
        match self {
            HandshakePayloadGuard::Field(field) => format!("{port}.{field}"),
            HandshakePayloadGuard::ReqAck2PhasePending {
                req_field,
                ack_field,
            } => {
                format!("({port}.{req_field} != {port}.{ack_field})")
            }
        }
    }
}

impl Ty {
    pub fn width(&self) -> Option<u32> {
        match self {
            Ty::UInt(w) | Ty::SInt(w) => Some(*w),
            Ty::Bool => Some(1),
            Ty::FP32 => Some(32),
            Ty::BF16 => Some(16),
            Ty::FP8E4M3 | Ty::FP8E5M2 => Some(8),
            Ty::FP4E2M1 => Some(4),
            Ty::FP6E2M3 | Ty::FP6E3M2 => Some(6),
            Ty::E8M0 | Ty::UE4M3 => Some(8),
            Ty::Enum(_, w) => Some(*w),
            Ty::Vec(inner, count) => inner.width().map(|w| w * count),
            // Packed block: scale in the high bits, N elements below.
            Ty::ScaledVec(elem, n, scale) => {
                Some(n.checked_mul(elem.width()?)?.checked_add(scale.width()?)?)
            }
            Ty::Struct(_) | Ty::Bus(_) => None,
            Ty::Clock(_) | Ty::Reset(_, _) => Some(1),
            Ty::Todo | Ty::Error => None,
        }
    }

    pub fn display(&self) -> String {
        match self {
            Ty::UInt(w) => format!("UInt<{w}>"),
            Ty::SInt(w) => format!("SInt<{w}>"),
            Ty::Bool => "Bool".to_string(),
            Ty::FP32 => "FP32".to_string(),
            Ty::BF16 => "BF16".to_string(),
            Ty::FP8E4M3 => "FP8E4M3".to_string(),
            Ty::FP8E5M2 => "FP8E5M2".to_string(),
            Ty::FP4E2M1 => "FP4E2M1".to_string(),
            Ty::FP6E2M3 => "FP6E2M3".to_string(),
            Ty::FP6E3M2 => "FP6E3M2".to_string(),
            Ty::E8M0 => "E8M0".to_string(),
            Ty::UE4M3 => "UE4M3".to_string(),
            Ty::Clock(d) => format!("Clock<{d}>"),
            Ty::Reset(k, l) => format!(
                "Reset<{}, {}>",
                match k {
                    ResetKind::Sync => "Sync",
                    ResetKind::Async => "Async",
                },
                match l {
                    ResetLevel::High => "High",
                    ResetLevel::Low => "Low",
                },
            ),
            Ty::Vec(inner, n) => format!("Vec<{}, {n}>", inner.display()),
            Ty::ScaledVec(elem, n, scale) => {
                format!("ScaledVec<{}, {n}, {}>", elem.display(), scale.display())
            }
            Ty::Struct(name) => name.clone(),
            Ty::Enum(name, _) => name.clone(),
            Ty::Bus(name) => format!("bus {name}"),
            Ty::Todo => "todo!".to_string(),
            Ty::Error => "<error>".to_string(),
        }
    }
}

pub struct TypeChecker<'a> {
    pub symbols: &'a SymbolTable,
    pub source: &'a SourceFile,
    pub errors: Vec<CompileError>,
    pub warnings: Vec<CompileWarning>,
    /// Maps call-site span.start → overload index within Symbol::Function vec.
    /// Only populated for calls to overloaded functions (vec.len() > 1).
    pub overload_map: HashMap<usize, usize>,
    /// True while resolving an `assert`/`cover` body. Multi-cycle SVA
    /// constructs (`past(x, N)`, `a |=> b`) are only legal inside this
    /// scope; flagged as compile errors elsewhere.
    pub in_sva_context: bool,
    /// Inside an `assert<bound_err>` property expression — the only place
    /// the spec builtins `exact()`, `abs()`, `ulp()` are legal.
    pub in_bound_err: bool,
    /// Per-module map of Vec-of-bus port names → element count. Populated
    /// at the start of check_module so check_stmt can expand indexed
    /// driver-tracking writes (`chans[i].sig = ...`) over all N copies
    /// when the index isn't a compile-time literal (e.g. inside a `for`
    /// loop). Cleared between modules.
    pub vec_of_bus_ports: HashMap<String, u32>,
    /// Span of each `<<` already reported by `check_shift_demand`, so a
    /// shift reachable from two width boundaries is reported once.
    shift_demand_reported: HashSet<(usize, usize)>,
    /// Left-operand width of each shift, keyed by the shift's span, recorded
    /// as it is resolved. `check_shift_demand` reads it instead of
    /// re-resolving the operand (which would repeat diagnostics and cost
    /// exponential time on nested shifts). Both are cleared per item.
    shift_lhs_width: HashMap<(usize, usize), Ty>,
    /// Iterators of the `for` loops enclosing the statement being checked:
    /// compile-time values, like params (see `is_const_int_expr`).
    for_iters: Vec<String>,
    /// Parameter scope for the construct currently being typechecked.
    ///
    /// Constant-width expressions must resolve `local param` names within the
    /// current construct first. Falling back directly to the whole source file
    /// lets unrelated modules with the same local-param name collide.
    active_params: Vec<ParamDecl>,
    /// Byte ranges of the original files concatenated into `source`.
    /// Empty for single in-memory sources.
    file_scopes: Vec<std::ops::Range<usize>>,
    /// Package imports visible to the item currently being checked.
    active_uses: HashSet<String>,
    /// Signal names implicitly declared by an `inst` output connection
    /// (`clk_out -> clk_ifu_w;`) in the construct currently being checked.
    ///
    /// These never appear as a `wire` / `let` / `reg` declaration but are
    /// real nets — SV codegen emits a `logic` for each. Undefined-name
    /// checking (#748) has to treat them as declared.
    active_inst_output_nets: HashSet<String>,
}

impl<'a> TypeChecker<'a> {
    pub fn new(symbols: &'a SymbolTable, source: &'a SourceFile) -> Self {
        Self {
            symbols,
            source,
            errors: Vec::new(),
            warnings: Vec::new(),
            overload_map: HashMap::new(),
            in_sva_context: false,
            in_bound_err: false,
            vec_of_bus_ports: HashMap::new(),
            shift_demand_reported: HashSet::new(),
            shift_lhs_width: HashMap::new(),
            for_iters: Vec::new(),
            active_inst_output_nets: HashSet::new(),
            active_params: Vec::new(),
            file_scopes: Vec::new(),
            active_uses: HashSet::new(),
        }
    }

    pub fn with_file_scopes(mut self, scopes: Vec<std::ops::Range<usize>>) -> Self {
        self.file_scopes = scopes;
        self
    }

    fn uses_for_span(&self, span: Span) -> HashSet<String> {
        let scope = if self.file_scopes.is_empty() {
            None
        } else {
            self.file_scopes
                .iter()
                .find(|range| range.contains(&span.start))
        };
        self.source
            .items
            .iter()
            .filter_map(|item| {
                let in_scope = scope
                    .map(|range| range.contains(&item.span().start))
                    .unwrap_or(self.file_scopes.is_empty());
                // A package is visible in the file that declares it as well as
                // in files that `use` it (spec §3.12, §29.2) — the same rule
                // `type_alias::packages_for_span` applies to package aliases.
                match item {
                    Item::Use(u) if in_scope => Some(u.name.name.clone()),
                    Item::Package(p) if in_scope => Some(p.name.name.clone()),
                    Item::ExternPackage(p) if in_scope => Some(p.name.name.clone()),
                    _ => None,
                }
            })
            .collect()
    }

    /// Look up a global while honoring the file-scoped package imports for
    /// the item currently being checked.
    fn global_symbol(&self, name: &str) -> Option<&(Symbol, Span)> {
        if self.package_member_hidden(name) {
            return None;
        }
        self.symbols.globals.get(name)
    }

    fn package_member_hidden(&self, name: &str) -> bool {
        !self.active_params.iter().any(|p| p.name.name == name)
            && self
                .symbols
                .package_members
                .get(name)
                .is_some_and(|packages| packages.is_disjoint(&self.active_uses))
    }

    /// Can a bare value identifier that is absent from `local_types` still
    /// resolve to something legal? (#748)
    ///
    /// The `ExprKind::Ident` fallback used to treat *every* such name as an
    /// untyped-but-legal reference, which silently accepted undeclared nets.
    /// Resolution now has to succeed against one of the non-local scopes below
    /// before the name is allowed through.
    fn ident_resolvable_nonlocal(&self, name: &str, module_name: &str) -> bool {
        // The `__`-prefixed namespace is reserved for compiler-synthesized
        // names (`__chwire_*` lifted credit-channel state, `__prop_*`,
        // `__staged_*`, `__main_*`). A user `assert` may reference one before
        // the pass that materializes it has run — `arch check` sees a plain
        // `Ident` that only `arch formal` / thread lowering can resolve — so
        // this namespace is out of scope for undefined-name checking.
        if name.starts_with("__") {
            return true;
        }
        // `param` in the construct currently being checked — width is generic.
        if self.active_params.iter().any(|p| p.name.name == name) {
            return true;
        }
        // Names declared in this construct's own symbol scope (ports, regs,
        // lets, wires, instances) that never made it into `local_types`.
        if self
            .symbols
            .module_scopes
            .get(module_name)
            .is_some_and(|scope| scope.contains_key(name))
        {
            return true;
        }
        // File/package-level globals visible here: enum and struct type names,
        // functions, other constructs.
        if self.symbols.globals.contains_key(name) {
            return true;
        }
        // A net implicitly declared by an `inst` output connection.
        if self.active_inst_output_nets.contains(name) {
            return true;
        }
        // A bare enum variant (`c = Red;`) is legal and is not registered as a
        // global in its own right — it lives inside its enum's variant list.
        self.symbols.globals.values().any(|(sym, _)| match sym {
            Symbol::Enum(info) => info.variants.iter().any(|v| v == name),
            _ => false,
        })
    }

    /// Reject package-only names (domains, structs/enums/buses, aliases, and
    /// params in width expressions) that `typ` mentions but the current file
    /// cannot see (spec §29.2). `check_module` gets this through
    /// `resolve_type_expr`; the other constructs never resolve their port
    /// types, so [`Self::check_item_port_visibility`] runs this instead.
    fn check_hidden_package_type(&mut self, typ: &TypeExpr) {
        match typ {
            TypeExpr::Clock(ident) | TypeExpr::Named(ident) => {
                if self.package_member_hidden(&ident.name) {
                    self.errors
                        .push(CompileError::undefined(&ident.name, ident.span));
                }
            }
            TypeExpr::UInt(e) | TypeExpr::SInt(e) => self.check_hidden_package_expr(e),
            TypeExpr::Vec(elem, size) => {
                self.check_hidden_package_type(elem);
                self.check_hidden_package_expr(size);
            }
            TypeExpr::ScaledVec(elem, size, scale) => {
                self.check_hidden_package_type(elem);
                self.check_hidden_package_expr(size);
                self.check_hidden_package_type(scale);
            }
            _ => {}
        }
    }

    /// Package visibility for the port boundary of a non-`module` construct:
    /// `port` declarations, `ram` port-group signals, `ports[N]` arrays, and
    /// `type` param defaults.
    fn check_item_port_visibility(&mut self, item: &Item) {
        if matches!(item, Item::Module(_)) {
            return; // resolve_type_expr already enforces it for modules
        }
        let mut types: Vec<&TypeExpr> = item.ports().iter().map(|p| &p.ty).collect();
        if let Item::Ram(r) = item {
            types.extend(
                r.port_groups
                    .iter()
                    .flat_map(|g| g.signals.iter().map(|p| &p.ty)),
            );
        }
        types.extend(
            item.port_arrays()
                .into_iter()
                .flat_map(|a| a.signals.iter().map(|p| &p.ty)),
        );
        for p in Self::item_params(item) {
            if let ParamKind::Type(ty) = &p.kind {
                self.check_hidden_package_type(ty);
            }
        }
        for ty in types {
            self.check_hidden_package_type(ty);
        }
    }

    fn check_hidden_package_expr(&mut self, expr: &Expr) {
        let mut names = HashSet::new();
        crate::comb_graph::collect_expr_idents(expr, &mut names);
        for name in names {
            if self.package_member_hidden(&name) {
                self.errors.push(CompileError::undefined(&name, expr.span));
            }
        }
    }

    pub fn check(
        mut self,
    ) -> Result<(Vec<CompileWarning>, HashMap<usize, usize>), Vec<CompileError>> {
        // Global pre-pass: scan every compile-time expression for divide-by-zero
        // whose divisor is a reducible constant. Catches bad param defaults, etc.
        // Runs before per-item checks so reported errors sort naturally.
        self.check_const_div_zero();
        self.check_shared_when_conditions();
        for item in self.source.items.clone().iter() {
            self.active_uses = self.uses_for_span(item.span());
            // A package's own declarations can refer to sibling members
            // without importing the package that encloses them.
            if let Item::Package(package) = item {
                self.active_uses.insert(package.name.name.clone());
            }
            let saved_params = std::mem::replace(&mut self.active_params, Self::item_params(item));
            let saved_nets = std::mem::replace(
                &mut self.active_inst_output_nets,
                Self::item_inst_output_nets(item),
            );
            self.check_item_port_visibility(item);
            self.shift_demand_reported.clear();
            self.shift_lhs_width.clear();
            item.as_construct().typecheck(&mut self);
            self.active_params = saved_params;
            self.active_inst_output_nets = saved_nets;
        }
        // Cross-item check: every `inst foo: SomeRegfile` whose target
        // regfile has `kind: latch` must drive its write-port `addr` /
        // `data` connections from a flop-like source (reg / port reg /
        // pipe_reg / input port / inst output). Combinational sources
        // (let / wire / arithmetic expr) are rejected — see
        // `doc/plan_regfile_latch.md` for the timing assumption.
        for item in &self.source.items {
            if let Item::Module(m) = item {
                self.active_uses = self.uses_for_span(item.span());
                self.check_latch_regfile_writes(m);
            }
        }
        // Whole-design comb-loop analysis (issue #246). Walks the full
        // instance hierarchy starting from top-level modules and runs
        // Tarjan's SCC over a unified `(inst_path, signal)` graph. The
        // existing per-module analyzer (`comb_graph::analyze_module`)
        // only catches sibling-instance cycles within one parent and
        // silently absorbs them as settle_depth=2; this surfaces them
        // as warnings and also catches cycles that span hierarchy.
        self.check_whole_design_comb_loops();
        if self.errors.is_empty() {
            self.errors = crate::ghost::check(self.source, &self.file_scopes);
        }
        if self.errors.is_empty() {
            Ok((self.warnings, self.overload_map))
        } else {
            Err(self.errors)
        }
    }

    /// Collect every signal name bound by an `inst` **output** connection
    /// (`port -> signal;`) anywhere in the construct, including inside
    /// `generate` blocks and inst-body `for` loops. See
    /// [`Self::active_inst_output_nets`].
    fn item_inst_output_nets(item: &Item) -> HashSet<String> {
        fn from_inst(inst: &crate::ast::InstDecl, out: &mut HashSet<String>) {
            for c in &inst.connections {
                if c.direction == crate::ast::ConnectDir::Output {
                    let root = TypeChecker::expr_root_name_tc(&c.signal);
                    if !root.is_empty() {
                        out.insert(root);
                    }
                }
            }
            fn from_inst_for(fl: &crate::ast::InstForLoop, out: &mut HashSet<String>) {
                for item in &fl.body {
                    match item {
                        crate::ast::InstBodyItem::Connection(c) => {
                            if c.direction == crate::ast::ConnectDir::Output {
                                let root = TypeChecker::expr_root_name_tc(&c.signal);
                                if !root.is_empty() {
                                    out.insert(root);
                                }
                            }
                        }
                        crate::ast::InstBodyItem::For(inner) => from_inst_for(inner, out),
                    }
                }
            }
            for fl in &inst.for_loops {
                from_inst_for(fl, out);
            }
        }
        fn from_body(body: &[ModuleBodyItem], out: &mut HashSet<String>) {
            for it in body {
                match it {
                    ModuleBodyItem::Inst(inst) => from_inst(inst, out),
                    ModuleBodyItem::Generate(g) => match g {
                        crate::ast::GenerateDecl::For(gf) => from_gen(&gf.items, out),
                        crate::ast::GenerateDecl::If(gi) => {
                            from_gen(&gi.then_items, out);
                            from_gen(&gi.else_items, out);
                        }
                    },
                    _ => {}
                }
            }
        }
        fn from_gen(items: &[crate::ast::GenItem], out: &mut HashSet<String>) {
            for gi in items {
                match gi {
                    crate::ast::GenItem::Inst(inst) => from_inst(inst, out),
                    _ => {}
                }
            }
        }
        let mut out = HashSet::new();
        match item {
            Item::Module(m) => from_body(&m.body, &mut out),
            Item::Pipeline(p) => {
                for st in &p.stages {
                    from_body(&st.body, &mut out);
                }
            }
            _ => {}
        }
        out
    }

    fn item_params(item: &Item) -> Vec<ParamDecl> {
        match item {
            Item::Module(m) => m.params.clone(),
            Item::Fsm(f) => f.params.clone(),
            Item::Fifo(f) => f.params.clone(),
            Item::Ram(r) => r.params.clone(),
            Item::Cam(c) => c.params.clone(),
            Item::Counter(c) => c.params.clone(),
            Item::Arbiter(a) => a.params.clone(),
            Item::Regfile(r) => r.params.clone(),
            Item::Pipeline(p) => p.params.clone(),
            Item::Linklist(l) => l.params.clone(),
            Item::Bus(b) => b.params.clone(),
            Item::Synchronizer(s) => s.params.clone(),
            Item::Clkgate(c) => c.params.clone(),
            Item::Template(t) => t.params.clone(),
            Item::Package(p) => p.params.clone(),
            _ => Vec::new(),
        }
    }

    /// Issue #246 MVP promoted to a hard error (2026-08): every unblessed
    /// comb-feedback SCC found in the whole-design instance-flat graph is
    /// now a `CompileError`, so `arch check`/`build`/`sim`/`formal` fail
    /// with a nonzero exit. Blessed-by-pragma SCCs (`pragma
    /// comb_loops_allowed;` on an owning module) remain the documented
    /// escape hatch for intentional cycles and stay non-fatal — they are
    /// silently suppressed here exactly as before (see
    /// `comb_graph::analyze_whole_design`, which never adds a suppressed
    /// SCC to `analysis.sccs` in the first place).
    fn check_whole_design_comb_loops(&mut self) {
        let analysis = crate::comb_graph::analyze_whole_design(self.source, self.symbols);
        if analysis.sccs.is_empty() && analysis.total_sccs == 0 {
            return;
        }
        for scc in &analysis.sccs {
            // Pick a span for the error: the span of the first owning
            // module in the SCC (top-level module if vec![]). Fall back
            // to the first item's span.
            let span: Span = scc
                .owning_modules
                .iter()
                .filter_map(|mn| {
                    self.source.items.iter().find_map(|it| {
                        if let Item::Module(m) = it {
                            if &m.name.name == mn {
                                return Some(m.span);
                            }
                        }
                        None
                    })
                })
                .next()
                .unwrap_or_else(|| {
                    self.source
                        .items
                        .first()
                        .map(|it| it.span())
                        .unwrap_or(Span { start: 0, end: 0 })
                });

            let path_str: Vec<String> = scc.nodes.iter().map(|n| n.display()).collect();
            let module_list: Vec<String> = {
                let mut v: Vec<String> = scc.owning_modules.iter().cloned().collect();
                v.sort();
                v
            };
            let msg = format!(
                "whole-design combinational feedback cycle ({} nodes) involving modules [{}]; cycle: {}{}",
                scc.nodes.len(),
                module_list.join(", "),
                path_str.join(" -> "),
                if path_str.is_empty() { String::new() } else { format!(" -> {}", path_str[0]) },
            );
            self.errors.push(CompileError::general(&msg, span));
        }
        // Summary line: still non-fatal (a plain warning) when every SCC
        // found was suppressed by the pragma — that's the "blessed, stay
        // quiet" path. Once at least one SCC is unblessed the compile is
        // already failing (per-SCC errors above), so the summary is
        // pushed alongside them as an error too; note `TypeChecker::check`
        // returns `Err(self.errors)` and drops `self.warnings` entirely in
        // that branch, and only the *first* error in the Vec is surfaced
        // by the CLI (arch#750, batch diagnostics), so this summary
        // typically won't be the line printed to the user — it's kept for
        // callers that inspect the full error list.
        if analysis.total_sccs > 0 {
            let span = self
                .source
                .items
                .first()
                .map(|it| it.span())
                .unwrap_or(Span { start: 0, end: 0 });
            let summary = format!(
                "arch check: {} comb SCC(s) found; {} suppressed by pragma; {} unblessed ({})",
                analysis.total_sccs,
                analysis.suppressed,
                analysis.sccs.len(),
                if analysis.sccs.is_empty() {
                    "warnings"
                } else {
                    "errors"
                },
            );
            if analysis.sccs.is_empty() {
                self.warnings.push(CompileWarning {
                    message: summary,
                    span,
                });
            } else {
                self.errors.push(CompileError::general(&summary, span));
            }
        }
    }

    /// Static dataflow check for `kind: latch` regfile instances:
    /// the `addr` and `data` write-port connections must each be a
    /// bare identifier (or `port.signal` field access on a bus port)
    /// resolving to a register-typed source in the parent module —
    /// `reg`, `port reg`, `pipe_reg`, an input port, or another
    /// inst's output. Combinational sources are rejected because
    /// transparent latches require their addr/data inputs to be
    /// stable for the duration of `we`.
    pub(crate) fn check_latch_regfile_writes(&mut self, m: &ModuleDecl) {
        // Build a per-module signal-kind map: name → "reg" / "port_reg"
        // / "pipe_reg" / "input_port" / "inst_output" / "wire" / "let".
        let mut kind_of: std::collections::HashMap<String, &'static str> =
            std::collections::HashMap::new();
        for p in &m.ports {
            let k = if p.reg_info.is_some() {
                "port_reg"
            } else if p.direction == Direction::In {
                "input_port"
            } else {
                "comb_port"
            };
            kind_of.insert(p.name.name.clone(), k);
        }
        for item in &m.body {
            match item {
                ModuleBodyItem::RegDecl(r) => {
                    kind_of.insert(r.name.name.clone(), "reg");
                }
                ModuleBodyItem::PipeRegDecl(p) => {
                    kind_of.insert(p.name.name.clone(), "pipe_reg");
                }
                ModuleBodyItem::WireDecl(w) => {
                    kind_of.insert(w.name.name.clone(), "wire");
                }
                ModuleBodyItem::LetBinding(l) => {
                    kind_of.insert(l.name.name.clone(), "let");
                }
                ModuleBodyItem::Inst(i) => {
                    kind_of.insert(i.name.name.clone(), "inst_name");
                }
                _ => {}
            }
        }

        for item in &m.body {
            let inst = match item {
                ModuleBodyItem::Inst(i) => i,
                _ => continue,
            };
            // Resolve the target — only regfile constructs matter.
            let target = self.source.items.iter().find_map(|it| match it {
                Item::Regfile(rf) if rf.name.name == inst.module_name.name => {
                    Some((rf.kind, rf.flops))
                }
                _ => None,
            });
            let Some((crate::ast::RegfileKind::Latch, flops)) = target else {
                continue;
            };
            // `flops: internal` means the regfile auto-emits its own wdata_q /
            // waddr_q sample flops + per-row ICG, so the caller is allowed to
            // drive write pins combinationally — skip the static flop-source
            // check entirely. (`flops: external` is the default; caller must
            // pre-flop, which is the property this check enforces.)
            if matches!(flops, crate::ast::RegfileFlops::Internal) {
                continue;
            }

            for c in &inst.connections {
                // Latch-RF write-port pins follow the "<pfx>_addr" / "<pfx>_addr"
                // shape (or "<pfx>{i}_addr" for multi-port). We only care about
                // pins that end with `_addr` or `_data` and live on a write port
                // (input direction at the inst's module side).
                let pname = &c.port_name.name;
                let is_addr = pname.ends_with("_addr") || pname.ends_with("_waddr");
                let is_data = pname.ends_with("_data") || pname.ends_with("_wdata");
                if !(is_addr || is_data) {
                    continue;
                }
                if c.direction != ConnectDir::Input {
                    continue;
                }

                // Walk the signal expression: accept Ident, Member, Index by
                // const ident; reject anything else (Binary / Unary / arbitrary
                // arithmetic).
                let root = root_ident_for_latch_check(&c.signal);
                let what = match &root {
                    Some(name) => kind_of.get(name.as_str()).copied(),
                    None => None,
                };
                let pin_label = if is_addr { "addr" } else { "data" };
                match what {
                    Some("reg") | Some("port_reg") | Some("pipe_reg") | Some("input_port")
                    | Some("inst_name") | Some("inst_output") => {
                        // OK — register-typed source (or boundary trust).
                    }
                    Some("wire") | Some("let") => {
                        self.errors.push(CompileError::general(
                            &format!(
                                "kind: latch regfile `{}` requires `{pin_label}` to be driven directly from a flop (a `reg` / `port reg` / `pipe_reg` / input port / inst output) — not a `wire` or `let` binding. Latches need addr/data stable while `we` is high; combinational sources can glitch. Move the value into a `reg` first.",
                                inst.module_name.name
                            ),
                            c.span,
                        ));
                    }
                    Some("comb_port") => {
                        self.errors.push(CompileError::general(
                            &format!(
                                "kind: latch regfile `{}` requires `{pin_label}` to be driven from a flop, but the source is a combinational output port. Move the value into a `reg` (or use `port reg`) before connecting.",
                                inst.module_name.name
                            ),
                            c.span,
                        ));
                    }
                    None => {
                        self.errors.push(CompileError::general(
                            &format!(
                                "kind: latch regfile `{}` requires `{pin_label}` to be a bare identifier resolving to a flop-typed source (no arithmetic, slicing, or concat). The current expression cannot be statically verified as glitch-free; move the value into a `reg` first.",
                                inst.module_name.name
                            ),
                            c.span,
                        ));
                    }
                    _ => {} // unreachable
                }
            }
        }
    }

    /// Walk every compile-time expression in the source (param defaults +
    /// const-typed `let` bindings) and emit an error when a `/` or `%`
    /// subexpression's divisor folds to 0. We rely on `eval_const_expr`
    /// already returning `None` on /0, so this pass is the only place
    /// that *rejects* such cases — elsewhere they're just "not reducible".
    pub(crate) fn check_const_div_zero(&mut self) {
        fn params_of(item: &Item) -> &[ParamDecl] {
            match item {
                Item::Module(m) => &m.params,
                Item::Fsm(f) => &f.params,
                Item::Fifo(f) => &f.params,
                Item::Ram(r) => &r.params,
                Item::Cam(c) => &c.params,
                Item::Counter(c) => &c.params,
                Item::Arbiter(a) => &a.params,
                Item::Regfile(r) => &r.params,
                Item::Pipeline(p) => &p.params,
                Item::Synchronizer(s) => &s.params,
                _ => &[],
            }
        }

        // Collect param defaults + const lets from the whole source tree.
        // Use an empty local_types map; any name that can't resolve as a
        // const-propagating identifier just returns None (ignored).
        let empty_types: HashMap<String, Ty> = HashMap::new();
        let mut report_sites: Vec<Span> = Vec::new();
        for item in &self.source.items {
            for p in params_of(item) {
                if let Some(def) = &p.default {
                    self.scan_expr_for_div_zero(def, &empty_types, &mut report_sites);
                }
            }
            // Module-body const lets (and const regs) — divisor in their
            // initializer is also compile-time and worth catching.
            if let Item::Module(m) = item {
                for it in &m.body {
                    if let ModuleBodyItem::LetBinding(l) = it {
                        self.scan_expr_for_div_zero(&l.value, &empty_types, &mut report_sites);
                    }
                }
            }
        }
        for sp in report_sites {
            self.errors.push(CompileError::General {
                message: "divide by zero in constant expression: divisor evaluates to 0"
                    .to_string(),
                span: span_to_source_span(sp),
            });
        }
    }

    /// `shared(when EXPR) function`: EXPR picks per parameter value whether
    /// the function is shared, so it must be a 1-bit constant over the
    /// enclosing module's params. A top-level or package function has no
    /// module params to refer to, so the form is rejected there.
    fn check_shared_when_conditions(&mut self) {
        let items = self.source.items.clone();
        // Thread lowering clones a module's functions into its generated
        // `_threads` submodule; report each source condition once.
        let mut reported: HashSet<(usize, usize)> = HashSet::new();
        for item in &items {
            match item {
                Item::Function(f) => self.reject_shared_when_outside_module(f),
                Item::Package(pkg) => {
                    for f in &pkg.functions {
                        self.reject_shared_when_outside_module(f);
                    }
                }
                Item::Module(m) => {
                    let params: HashSet<String> =
                        m.params.iter().map(|p| p.name.name.clone()).collect();
                    for it in &m.body {
                        let ModuleBodyItem::Function(f) = it else {
                            continue;
                        };
                        let Some(cond) = &f.shared_when else { continue };
                        if !reported.insert((cond.span.start, cond.span.end)) {
                            continue;
                        }
                        let mut idents = HashSet::new();
                        crate::comb_graph::collect_expr_idents(cond, &mut idents);
                        let mut not_params: Vec<String> =
                            idents.into_iter().filter(|i| !params.contains(i)).collect();
                        not_params.sort();
                        if let Some(name) = not_params.first() {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "`shared(when ...)` on function `{}` may only reference \
                                     params of module `{}`: `{}` is not a param",
                                    f.name.name, m.name.name, name
                                ),
                                cond.span,
                            ));
                            continue;
                        }
                        // Params type as generic here (`Ty::Error`), so decide
                        // 1-bit-ness from the expression's shape instead.
                        if !shared_when_is_one_bit(cond, &m.params) {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "`shared(when ...)` condition on function `{}` must be 1 bit: \
                                     a comparison or logical expression (e.g. \
                                     `shared(when SHARE == 1)`), a Bool literal, or a 1-bit param",
                                    f.name.name
                                ),
                                cond.span,
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn reject_shared_when_outside_module(&mut self, f: &FunctionDecl) {
        if let Some(cond) = &f.shared_when {
            self.errors.push(CompileError::general(
                &format!(
                    "`shared(when ...)` is only allowed on a function declared inside a \
                     module (its condition is evaluated against that module's params); \
                     `{}` is a top-level or package function",
                    f.name.name
                ),
                cond.span,
            ));
        }
    }

    fn scan_expr_for_div_zero(
        &self,
        e: &Expr,
        local_types: &HashMap<String, Ty>,
        out: &mut Vec<Span>,
    ) {
        match &e.kind {
            ExprKind::Binary(op, lhs, rhs) => {
                self.scan_expr_for_div_zero(lhs, local_types, out);
                self.scan_expr_for_div_zero(rhs, local_types, out);
                if matches!(op, BinOp::Div | BinOp::Mod) {
                    if let Some(0) = self.eval_const_expr(rhs, local_types) {
                        out.push(rhs.span);
                    }
                }
            }
            ExprKind::Unary(_, inner) => self.scan_expr_for_div_zero(inner, local_types, out),
            ExprKind::Index(base, idx) => {
                self.scan_expr_for_div_zero(base, local_types, out);
                self.scan_expr_for_div_zero(idx, local_types, out);
            }
            ExprKind::BitSlice(base, _, _) => {
                self.scan_expr_for_div_zero(base, local_types, out);
            }
            ExprKind::PartSelect(a, start, width, _) => {
                self.scan_expr_for_div_zero(a, local_types, out);
                self.scan_expr_for_div_zero(start, local_types, out);
                self.scan_expr_for_div_zero(width, local_types, out);
            }
            ExprKind::Ternary(c, t, f) => {
                self.scan_expr_for_div_zero(c, local_types, out);
                self.scan_expr_for_div_zero(t, local_types, out);
                self.scan_expr_for_div_zero(f, local_types, out);
            }
            ExprKind::MethodCall(base, _, args) => {
                self.scan_expr_for_div_zero(base, local_types, out);
                for a in args {
                    self.scan_expr_for_div_zero(a, local_types, out);
                }
            }
            ExprKind::FunctionCall(_, args) => {
                for a in args {
                    self.scan_expr_for_div_zero(a, local_types, out);
                }
            }
            ExprKind::Clog2(a) => self.scan_expr_for_div_zero(a, local_types, out),
            ExprKind::Concat(parts) => {
                for p in parts {
                    self.scan_expr_for_div_zero(p, local_types, out);
                }
            }
            ExprKind::FieldAccess(base, _) => self.scan_expr_for_div_zero(base, local_types, out),
            _ => {}
        }
    }

    pub(crate) fn check_domain(&mut self, d: &DomainDecl) {
        self.check_pascal_case(&d.name);
    }

    pub(crate) fn check_struct(&mut self, s: &StructDecl) {
        self.check_pascal_case(&s.name);
        for field in &s.fields {
            self.check_snake_case(&field.name);
        }
    }

    pub(crate) fn check_enum(&mut self, e: &EnumDecl) {
        self.check_pascal_case(&e.name);
        for variant in &e.variants {
            self.check_pascal_case(variant);
        }
    }

    pub(crate) fn check_module(&mut self, m: &ModuleDecl) {
        self.check_pascal_case(&m.name);

        // Interface stub loaded from a `.archi` file — body is empty by
        // construction. Skip body-driven checks (output-driven, CDC/RDC,
        // body item validation) entirely; the stub exists only to provide
        // the port signature for parent-side instantiation checking, which
        // happens in `check_inst_decl` when validating the inst connections.
        if m.is_interface {
            return;
        }

        // Per-module map of Vec-of-bus port → count. Used by the Assign
        // path so that `chans[i].sig = ...` records all N flat copies as
        // driven when `i` is a loop variable (or any non-literal index).
        self.vec_of_bus_ports.clear();
        let empty_types: HashMap<String, Ty> = HashMap::new();
        for p in &m.ports {
            if let Some(bi) = p.bus_info.as_ref() {
                if let Some(count_expr) = bi.count.as_ref() {
                    if let Some(n) = self.eval_const_expr(count_expr, &empty_types) {
                        if n > 0 {
                            self.vec_of_bus_ports.insert(p.name.name.clone(), n as u32);
                        }
                    }
                }
            }
            // `split` is a ScaledVec-only layout modifier. Checked here rather
            // than in the parser because type aliases resolve after parsing —
            // `port s: in split MXFP4;` is still `Named` at parse time.
            if p.split && !matches!(p.ty, TypeExpr::ScaledVec(..)) {
                self.errors.push(CompileError::general(
                    "`split` is only valid on `ScaledVec<Elem, N, Scale>` ports",
                    p.span,
                ));
            }
            self.check_scaled_vec_members(&p.ty, p.span);
        }
        // Same check for every other declaration that can name a block type.
        for item in &m.body {
            match item {
                ModuleBodyItem::RegDecl(r) => self.check_scaled_vec_members(&r.ty, r.name.span),
                ModuleBodyItem::WireDecl(w) => self.check_scaled_vec_members(&w.ty, w.name.span),
                ModuleBodyItem::LetBinding(l) => {
                    if let Some(ty) = &l.ty {
                        self.check_scaled_vec_members(ty, l.name.span);
                    }
                }
                _ => {}
            }
        }

        // A float `reg`'s reset value must be a float literal, not an integer
        // literal (`reset rst => 1` would store the bit pattern 0x1, a tiny
        // subnormal — almost never the intent). Catch the common foot-gun.
        for item in &m.body {
            if let ModuleBodyItem::RegDecl(r) = item {
                if let Some(tn) = float_slot_type_name(&r.ty) {
                    let val = match &r.reset {
                        RegReset::Explicit(_, _, _, v) => Some(v),
                        RegReset::Inherit(_, v) => Some(v),
                        RegReset::None => None,
                    };
                    if let Some(v) = val {
                        if matches!(
                            &v.kind,
                            ExprKind::Literal(
                                LitKind::Dec(_)
                                    | LitKind::Hex(_)
                                    | LitKind::Bin(_)
                                    | LitKind::Sized(_, _)
                            )
                        ) {
                            self.errors.push(CompileError::general(
                                &format!("float `reg {}: {tn}` reset value must be a float literal (e.g. `=> 0.0`), not an integer literal", r.name.name),
                                v.span,
                            ));
                        }
                    }
                }
            }
        }

        // Same foot-gun check as above, for the `init` slot (arch#624) and
        // `port` default-value slot (arch#622): an integer literal directly
        // initializing a float reg/port is almost never the intent (it would
        // store the bit pattern, not the numeric value) and is rejected
        // consistently with `reset`, never silently accepted.
        {
            let mut int_lit_float_slots: Vec<(Span, &'static str, String)> = Vec::new();
            for item in &m.body {
                if let ModuleBodyItem::RegDecl(r) = item {
                    if let Some(tn) = float_slot_type_name(&r.ty) {
                        if let Some(v) = &r.init {
                            if is_bare_int_literal(v) {
                                int_lit_float_slots.push((v.span, tn, r.name.name.clone()));
                            }
                        }
                    }
                }
            }
            for p in &m.ports {
                if let Some(tn) = float_slot_type_name(&p.ty) {
                    if let Some(ri) = &p.reg_info {
                        if let Some(v) = &ri.init {
                            if is_bare_int_literal(v) {
                                int_lit_float_slots.push((v.span, tn, p.name.name.clone()));
                            }
                        }
                    }
                    if let Some(v) = &p.default {
                        if is_bare_int_literal(v) {
                            int_lit_float_slots.push((v.span, tn, p.name.name.clone()));
                        }
                    }
                }
            }
            for (span, tn, name) in int_lit_float_slots {
                self.errors.push(CompileError::general(
                    &format!("float `{name}: {tn}` initializer must be a float literal (e.g. `0.0`), not an integer literal"),
                    span,
                ));
            }
        }

        // Track driven signals
        let mut driven: HashSet<String> = HashSet::new();

        // Collect reg names for comb target validation (includes port reg ports)
        let reg_names: HashSet<String> = m
            .body
            .iter()
            .filter_map(|item| {
                if let ModuleBodyItem::RegDecl(r) = item {
                    Some(r.name.name.clone())
                } else {
                    None
                }
            })
            .chain(m.ports.iter().filter_map(|p| {
                if p.reg_info.is_some() {
                    Some(p.name.name.clone())
                } else {
                    None
                }
            }))
            .collect();

        // Validate `guard <sig>` annotations: signal must exist in scope and be Bool.
        self.check_guards(m);

        // Check params
        for p in &m.params {
            self.check_upper_snake(&p.name);
            self.check_width_const_overflow(p);
            self.check_param_where_default(p);
        }

        // Check ports — no naming enforcement; ports must match external interfaces
        // which may use any convention (uppercase, PascalCase, etc.)

        // Build local type environment
        let mut local_types: HashMap<String, Ty> = HashMap::new();
        for p in &m.params {
            if let Some(default) = &p.default {
                let ty = self.resolve_expr_type(default, &m.name.name, &local_types);
                local_types.insert(p.name.name.clone(), ty);
            }
        }
        for p in &m.ports {
            if p.bus_info.is_some() {
                // Bus ports: validate bus exists, register as a special type
                if let Some(ref bi) = p.bus_info {
                    if let Some((crate::resolve::Symbol::Bus(_), _)) =
                        self.global_symbol(&bi.bus_name.name)
                    {
                        local_types.insert(p.name.name.clone(), Ty::Bus(bi.bus_name.name.clone()));
                        // Thread lowering forwards bus fields using their emitted
                        // flat names. Register exactly those declared fields so
                        // input connection resolution works without changing the
                        // AST shapes consumed by the native and SV backends.
                        let fields: Vec<String> = if let Some((Symbol::Bus(info), _)) =
                            self.global_symbol(&bi.bus_name.name)
                        {
                            let mut params = info.default_param_map();
                            for pa in &bi.params {
                                params.insert(pa.name.name.clone(), &pa.value);
                            }
                            info.effective_signals(&params)
                                .into_iter()
                                .map(|(name, _, _)| name)
                                .collect()
                        } else {
                            Vec::new()
                        };
                        for field in fields {
                            let ty = self.resolve_field_access_type(
                                &Expr::new(ExprKind::Ident(p.name.name.clone()), p.name.span),
                                &Ident::new(field.clone(), p.name.span),
                                p.name.span,
                                &m.name.name,
                                &local_types,
                            );
                            if let Some(&n) = self.vec_of_bus_ports.get(&p.name.name) {
                                local_types
                                    .entry(format!("{}_{}", p.name.name, field))
                                    .or_insert_with(|| Ty::Vec(Box::new(ty.clone()), n));
                                for i in 0..n {
                                    local_types
                                        .entry(format!("{}_{}_{}", p.name.name, i, field))
                                        .or_insert_with(|| ty.clone());
                                }
                            } else {
                                local_types
                                    .entry(format!("{}_{}", p.name.name, field))
                                    .or_insert(ty);
                            }
                        }
                        // Bus params are overridden at the port declaration
                        // (`port axi: initiator BusAxi4<DATA_W=64>;`), not at
                        // an inst site — enforce `where` constraints here.
                        self.check_bus_port_param_constraints(p, bi);
                    } else {
                        self.errors.push(CompileError::general(
                            &format!("unknown bus type `{}`", bi.bus_name.name),
                            bi.bus_name.span,
                        ));
                    }
                }
                continue;
            }
            let ty = self.resolve_type_expr(&p.ty, &m.name.name, &local_types);
            local_types.insert(p.name.name.clone(), ty);
        }

        // Pre-pass: collect all declared names/types so declarations are order-independent.
        // No validation here — just populate local_types for forward reference resolution.
        for item in &m.body {
            match item {
                ModuleBodyItem::RegDecl(r) => {
                    let ty = self.resolve_type_expr(&r.ty, &m.name.name, &local_types);
                    local_types.insert(r.name.name.clone(), ty);
                }
                ModuleBodyItem::LetBinding(l) => {
                    if !l.destructure_fields.is_empty() {
                        // Destructuring: infer each bound name's type from the
                        // RHS struct. If we can't resolve the struct yet
                        // (forward reference), leave names unbound — the
                        // main pass re-checks.
                        let rhs_ty = self.resolve_expr_type(&l.value, &m.name.name, &local_types);
                        if let Ty::Struct(sname) = &rhs_ty {
                            // Synthesized find_first result: derive fields
                            // directly from the width-suffixed name.
                            if let Some(w_str) = sname.strip_prefix("__ArchFindResult_") {
                                if let Ok(w) = w_str.parse::<u32>() {
                                    for bind in &l.destructure_fields {
                                        let bty = match bind.name.as_str() {
                                            "found" => Ty::Bool,
                                            "index" => Ty::UInt(w),
                                            _ => Ty::Error,
                                        };
                                        local_types.insert(bind.name.clone(), bty);
                                    }
                                    continue;
                                }
                            }
                            if let Some((crate::resolve::Symbol::Struct(info), _)) =
                                self.global_symbol(sname).cloned()
                            {
                                for bind in &l.destructure_fields {
                                    if let Some((_, fty)) =
                                        info.fields.iter().find(|(fname, _)| fname == &bind.name)
                                    {
                                        let bty =
                                            self.resolve_type_expr(fty, &m.name.name, &local_types);
                                        local_types.insert(bind.name.clone(), bty);
                                    }
                                }
                            }
                        }
                    } else if let Some(ty) = &l.ty {
                        let resolved = self.resolve_type_expr(ty, &m.name.name, &local_types);
                        local_types.insert(l.name.name.clone(), resolved);
                    }
                }
                ModuleBodyItem::WireDecl(w) => {
                    let ty = self.resolve_type_expr(&w.ty, &m.name.name, &local_types);
                    local_types.insert(w.name.name.clone(), ty);
                }
                ModuleBodyItem::PipeRegDecl(p) => {
                    // Type = source type; may not be resolved yet, will be set in main pass
                    // Just reserve the name so other pipe_regs can chain from it
                    local_types.entry(p.name.name.clone()).or_insert(Ty::Error);
                }
                _ => {}
            }
        }

        // Main pass: check body items (validation, expression checking, driver tracking)
        for item in &m.body {
            match item {
                ModuleBodyItem::RegDecl(r) => {
                    self.check_snake_case(&r.name);
                    let ty = self.resolve_type_expr(&r.ty, &m.name.name, &local_types);
                    local_types.insert(r.name.name.clone(), ty);
                    // Defensive: parser rejects `multicycle 0`, but if the AST
                    // is ever constructed programmatically (elaboration, tests)
                    // surface the constraint here too. Phase A landing point;
                    // Phase B will add input-feeding-tree analysis for the
                    // `--check-uninit` valid-tracking codegen pass.
                    if let Some(0) = r.multicycle {
                        self.errors.push(CompileError::general(
                            "`multicycle <N>` requires N >= 1",
                            r.span,
                        ));
                    }
                }
                ModuleBodyItem::RegBlock(rb) => {
                    // Check stmts
                    for stmt in &rb.stmts {
                        self.check_reg_stmt(stmt, &m.name.name, &local_types, &mut driven);
                    }
                    // Reject wait until / do..until in module seq blocks (only valid in pipeline stages)
                    Self::reject_wait_in_stmts(&rb.stmts, &mut self.errors);
                    // Reject `target <= expr;` (bare-ident target) inside a
                    // `for` loop in seq — last-iteration's NBA write wins,
                    // so the loop never has the cumulative effect users
                    // expect. Indexed targets (`vec[i] <= ...`) write a
                    // distinct element each iteration and stay allowed.
                    for stmt in &rb.stmts {
                        Self::reject_bare_assign_in_for(stmt, false, &mut self.errors);
                    }
                    // Validate reset consistency: all registers with reset in the
                    // same seq block must agree on signal name, sync/async, and polarity.
                    self.check_always_block_reset_consistency(rb, m);
                    // Warn if the seq body contains a redundant `if reset_signal` branch
                    // that shadows the declaration-level reset guard.
                    self.check_redundant_reset_branch(rb, m);
                }
                ModuleBodyItem::LatchBlock(lb) => {
                    // Validate enable signal exists and is Bool
                    if let Some(ty) = local_types.get(&lb.enable.name) {
                        if !matches!(ty, Ty::Bool | Ty::Clock(_)) {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "latch enable signal `{}` must be Bool or Clock, found {:?}",
                                    lb.enable.name, ty
                                ),
                                lb.span,
                            ));
                        }
                    }
                    // Check stmts (same as seq — targets must be regs)
                    for stmt in &lb.stmts {
                        self.check_reg_stmt(stmt, &m.name.name, &local_types, &mut driven);
                    }
                }
                ModuleBodyItem::CombBlock(cb) => {
                    for stmt in &cb.stmts {
                        self.check_comb_stmt(
                            stmt,
                            &m.name.name,
                            &local_types,
                            &mut driven,
                            &reg_names,
                        );
                    }
                    self.check_comb_latch(&cb.stmts, cb.span);
                }
                ModuleBodyItem::LetBinding(l) => {
                    // Destructuring form: `let {f1, f2} = expr;`
                    if !l.destructure_fields.is_empty() {
                        let rhs_ty = self.resolve_expr_type(&l.value, &m.name.name, &local_types);
                        if l.ty.is_some() {
                            self.errors.push(CompileError::general(
                                "destructuring `let` does not accept a type annotation — types are inferred from the RHS struct",
                                l.span,
                            ));
                        }
                        let Ty::Struct(sname) = &rhs_ty else {
                            if rhs_ty != Ty::Error {
                                self.errors.push(CompileError::general(
                                    &format!(
                                        "destructuring `let` requires a struct-typed RHS, got `{}`",
                                        rhs_ty.display()
                                    ),
                                    l.value.span,
                                ));
                            }
                            continue;
                        };
                        // Synthesized find_first result: fields are derived
                        // from the struct name's width suffix, no StructInfo
                        // is registered in globals.
                        if sname.starts_with("__ArchFindResult_") {
                            for bind in &l.destructure_fields {
                                self.check_snake_case(bind);
                                if !matches!(bind.name.as_str(), "found" | "index") {
                                    self.errors.push(CompileError::general(
                                        &format!(
                                            "find_first result has no field named `{}`; valid fields are `found` and `index`",
                                            bind.name),
                                        bind.span,
                                    ));
                                }
                                let is_port = m.ports.iter().any(|p| p.name.name == bind.name);
                                if is_port {
                                    self.errors.push(CompileError::general(
                                        &format!("`{}` is already declared as a port", bind.name),
                                        bind.span,
                                    ));
                                }
                            }
                            continue;
                        }
                        let Some((crate::resolve::Symbol::Struct(info), _)) =
                            self.global_symbol(sname).cloned()
                        else {
                            continue;
                        };
                        for bind in &l.destructure_fields {
                            self.check_snake_case(bind);
                            let field = info.fields.iter().find(|(fname, _)| fname == &bind.name);
                            if field.is_none() {
                                self.errors.push(CompileError::general(
                                    &format!(
                                        "struct `{}` has no field named `{}`",
                                        sname, bind.name
                                    ),
                                    bind.span,
                                ));
                                continue;
                            }
                            // local_types already contains these names — the
                            // pre-pass inserted them for forward-reference
                            // resolution. Only real name collisions (existing
                            // driven signals, port names) are problems.
                            let is_port = m.ports.iter().any(|p| p.name.name == bind.name);
                            if is_port {
                                self.errors.push(CompileError::general(
                                    &format!("`{}` is already declared as a port", bind.name),
                                    bind.span,
                                ));
                            }
                        }
                        continue;
                    }
                    self.check_snake_case(&l.name);
                    if l.ty.is_none() {
                        // `let x = expr;` without type annotation — assign to existing port/wire
                        let name = &l.name.name;
                        // Check if it's an input port
                        let is_input_port = m
                            .ports
                            .iter()
                            .any(|p| &p.name.name == name && p.direction == Direction::In);
                        // Check if it's an output port (non-reg)
                        let is_output_port = m.ports.iter().any(|p| {
                            &p.name.name == name
                                && p.direction == Direction::Out
                                && p.reg_info.is_none()
                        });
                        // Check if it's a reg (declared reg or port-reg)
                        let is_reg = reg_names.contains(name);

                        if is_input_port {
                            self.errors.push(CompileError::general(
                                &format!("cannot assign to input port `{}` in let", name),
                                l.span,
                            ));
                        } else if is_reg {
                            self.errors.push(CompileError::general(
                                &format!("cannot assign to reg `{}` in let; use seq block", name),
                                l.span,
                            ));
                        } else if is_output_port {
                            // Comb assignment to output port
                            let rhs_ty = self.resolve_expr_type_in_context(
                                &l.value,
                                &m.name.name,
                                &local_types,
                                local_types.get(name),
                            );
                            if let Some(port_ty) = local_types.get(name).cloned() {
                                if rhs_ty != Ty::Error
                                    && rhs_ty != Ty::Todo
                                    && port_ty != rhs_ty
                                    && !types_compatible(&port_ty, &rhs_ty)
                                {
                                    self.errors.push(CompileError::type_mismatch(
                                        &port_ty.display(),
                                        &rhs_ty.display(),
                                        l.value.span,
                                    ));
                                }
                            }
                            if driven.contains(name) {
                                self.errors.push(CompileError::general(
                                    &format!("signal `{}` already has a driver", name),
                                    l.span,
                                ));
                            } else {
                                driven.insert(name.clone());
                            }
                        } else if local_types.contains_key(name) {
                            // Wire or previously declared let
                            let rhs_ty = self.resolve_expr_type_in_context(
                                &l.value,
                                &m.name.name,
                                &local_types,
                                local_types.get(name),
                            );
                            if let Some(wire_ty) = local_types.get(name).cloned() {
                                if rhs_ty != Ty::Error
                                    && rhs_ty != Ty::Todo
                                    && wire_ty != rhs_ty
                                    && !types_compatible(&wire_ty, &rhs_ty)
                                {
                                    self.errors.push(CompileError::type_mismatch(
                                        &wire_ty.display(),
                                        &rhs_ty.display(),
                                        l.value.span,
                                    ));
                                }
                            }
                            if driven.contains(name) {
                                self.errors.push(CompileError::general(
                                    &format!("signal `{}` already has a driver", name),
                                    l.span,
                                ));
                            } else {
                                driven.insert(name.clone());
                            }
                        } else {
                            self.errors.push(CompileError::general(
                                &format!("`{}` is not declared; use `let {}: T = expr;` to declare a new wire", name, name),
                                l.span,
                            ));
                        }
                        // Do NOT insert into local_types or driven here — handled above per case
                    } else {
                        let expected = l.ty.as_ref().map(|declared_ty| {
                            self.resolve_type_expr(declared_ty, &m.name.name, &local_types)
                        });
                        let ty = self.resolve_expr_type_in_context(
                            &l.value,
                            &m.name.name,
                            &local_types,
                            expected.as_ref(),
                        );
                        // `let` bindings are always a fixed combinational
                        // expression (spec: "declaration (fixed combinational
                        // expr)") — a latency-N (N>0) `<pipelined, N>` result
                        // has no cycle to land on here; it must be bound in a
                        // `seq` block via an `@N` tap.
                        if let ExprKind::PipelinedCall(name, _, call_stages) = &l.value.kind {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "`{name}<pipelined, {call_stages}>(...)` produces a latency-{call_stages} \
                                     result and cannot be used in a `let` binding (always combinational); \
                                     bind it in a `seq` block via `target@{call_stages} <= {name}<pipelined, {call_stages}>(...)`"
                                ),
                                l.value.span,
                            ));
                        }
                        if let Some(declared_ty) = &l.ty {
                            let expected = expected.unwrap_or_else(|| {
                                self.resolve_type_expr(declared_ty, &m.name.name, &local_types)
                            });
                            if expected != Ty::Error
                                && ty != Ty::Error
                                && ty != Ty::Todo
                                && expected != ty
                                && !types_compatible(&expected, &ty)
                            {
                                self.errors.push(CompileError::type_mismatch(
                                    &expected.display(),
                                    &ty.display(),
                                    l.value.span,
                                ));
                            }
                            // Shift width check (ARCH shifts are non-widening)
                            if let (Some(ew), Some(aw)) = (expected.width(), ty.width()) {
                                if !expr_is_shift(&l.value) {
                                    self.check_shift_demand(&l.value, ew);
                                }
                                if ew > aw && expr_is_shift(&l.value) {
                                    self.errors.push(CompileError::general(
                                        &format!(
                                            "shift result is UInt<{aw}> but target `{}` is UInt<{ew}>; \
                                             shifts do not widen. \
                                             To capture overflow, widen the operand first: `.zext<{ew}>() << n`",
                                            l.name.name
                                        ),
                                        l.value.span,
                                    ));
                                }
                            }
                        }
                        // Use the declared type if provided (it may be wider than what was inferred)
                        let final_ty = if let Some(declared_ty) = &l.ty {
                            self.resolve_type_expr(declared_ty, &m.name.name, &local_types)
                        } else {
                            ty
                        };
                        local_types.insert(l.name.name.clone(), final_ty);
                        driven.insert(l.name.name.clone());
                    }
                }
                ModuleBodyItem::PipeRegDecl(p) => {
                    self.check_snake_case(&p.name);
                    if p.stages == 0 {
                        self.errors.push(CompileError::general(
                            &format!("pipe_reg '{}': stages must be > 0", p.name.name),
                            p.span,
                        ));
                    }
                    if !local_types.contains_key(&p.source.name) {
                        self.errors.push(CompileError::general(
                            &format!(
                                "pipe_reg '{}': source signal '{}' not found",
                                p.name.name, p.source.name
                            ),
                            p.source.span,
                        ));
                    }
                    // Update type from pre-pass placeholder (Ty::Error) to actual source type
                    let ty = local_types
                        .get(&p.source.name)
                        .cloned()
                        .unwrap_or(Ty::Error);
                    local_types.insert(p.name.name.clone(), ty);
                    driven.insert(p.name.name.clone());
                }
                ModuleBodyItem::Inst(inst) => {
                    self.check_inst_decl(inst, &mut driven);
                    self.check_inst_connection_types(inst, &m.name.name, &local_types);
                }
                ModuleBodyItem::WireDecl(w) => {
                    self.check_snake_case(&w.name);
                    let ty = self.resolve_type_expr(&w.ty, &m.name.name, &local_types);
                    local_types.insert(w.name.name.clone(), ty);
                    // Wire is NOT marked as driven here — it must be driven by a comb block
                }
                // Generate blocks that were preserved (param-dependent range) —
                // mark their inst output connections as driven.
                ModuleBodyItem::Generate(gen) => {
                    let mut gen_types = local_types.clone();
                    if let crate::ast::GenerateDecl::For(gf) = gen {
                        gen_types.insert(gf.var.name.clone(), Ty::UInt(32));
                    }
                    let items = match gen {
                        crate::ast::GenerateDecl::For(gf) => &gf.items,
                        crate::ast::GenerateDecl::If(gi) => &gi.then_items,
                    };
                    for gi in items {
                        if let crate::ast::GenItem::Inst(inst) = gi {
                            self.check_inst_param_constraints(inst);
                            self.validate_inst_ports(inst);
                            self.check_inst_connection_types(inst, &m.name.name, &gen_types);
                            // Look up the instantiated module's bus ports so we can
                            // mark per-bus-signal flat names for bus-typed inst-outputs
                            // (`inst_port -> outer_vec[loop_var]`), mirroring
                            // check_inst_decl's static-inst handling.
                            let inst_module_ports: Option<&[crate::ast::PortDecl]> =
                                self.source.items.iter().find_map(|item| match item {
                                    Item::Module(m2) if m2.name.name == inst.module_name.name => {
                                        Some(m2.ports.as_slice())
                                    }
                                    Item::Fsm(f2) if f2.name.name == inst.module_name.name => {
                                        Some(f2.ports.as_slice())
                                    }
                                    _ => None,
                                });
                            for conn in &inst.connections {
                                if conn.direction == ConnectDir::Output {
                                    if let ExprKind::Ident(name) = &conn.signal.kind {
                                        driven.insert(name.clone());
                                    }
                                    // Handle bit-slice targets (e.g. data_out[...])
                                    if let ExprKind::BitSlice(base, _, _) = &conn.signal.kind {
                                        if let ExprKind::Ident(name) = &base.kind {
                                            driven.insert(name.clone());
                                        }
                                    }
                                    let flat = Self::expr_flat_name_tc(&conn.signal);
                                    if !flat.is_empty() {
                                        driven.insert(flat);
                                    }
                                    // Bus-port output to indexed Vec-of-bus parent
                                    // port (`inst_bus_port -> vec_port[loop_var]`):
                                    // SV emitter uses D2 array shape but driver
                                    // tracking still uses per-element flat names.
                                    // For a literal idx mark just that element; for
                                    // a loop variable, conservatively mark ALL N
                                    // (each sibling unroll iteration fills one).
                                    let inst_bus_info = inst_module_ports.and_then(|ports| {
                                        ports
                                            .iter()
                                            .find(|p| p.name.name == conn.port_name.name)
                                            .and_then(|p| p.bus_info.as_ref())
                                    });
                                    if let Some(bi) = inst_bus_info {
                                        if let Some((crate::resolve::Symbol::Bus(info), _)) =
                                            self.global_symbol(&bi.bus_name.name)
                                        {
                                            let mut pm = info.default_param_map();
                                            for pa in &bi.params {
                                                pm.insert(pa.name.name.clone(), &pa.value);
                                            }
                                            let eff = info.effective_signals(&pm);
                                            let prefixes: Vec<String> = match &conn.signal.kind {
                                                ExprKind::Ident(n) => vec![n.clone()],
                                                ExprKind::Index(arr, idx) => {
                                                    if let ExprKind::Ident(arr_name) = &arr.kind {
                                                        if let ExprKind::Literal(LitKind::Dec(i)) =
                                                            &idx.kind
                                                        {
                                                            vec![format!("{}_{}", arr_name, i)]
                                                        } else if let Some(&n) =
                                                            self.vec_of_bus_ports.get(arr_name)
                                                        {
                                                            (0..n)
                                                                .map(|i| {
                                                                    format!("{}_{}", arr_name, i)
                                                                })
                                                                .collect()
                                                        } else {
                                                            Vec::new()
                                                        }
                                                    } else {
                                                        Vec::new()
                                                    }
                                                }
                                                _ => Vec::new(),
                                            };
                                            for prefix in &prefixes {
                                                for (sname, sdir, _) in &eff {
                                                    let inst_dir = match bi.perspective {
                                                        BusPerspective::Initiator => *sdir,
                                                        BusPerspective::Target => (*sdir).flip(),
                                                    };
                                                    if inst_dir == Direction::Out {
                                                        driven.insert(format!(
                                                            "{}_{}",
                                                            prefix, sname
                                                        ));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // The loop above walks the taken branch's items; a
                    // `generate if` also carries an else-branch that no check
                    // previously reached, so instances there escaped both the
                    // `where`-constraint check and port validation.
                    if let crate::ast::GenerateDecl::If(gen_if) = gen {
                        for else_item in &gen_if.else_items {
                            if let crate::ast::GenItem::Inst(inst) = else_item {
                                self.check_inst_param_constraints(inst);
                                self.validate_inst_ports(inst);
                                self.check_inst_connection_types(inst, &m.name.name, &gen_types);
                            }
                        }
                    }
                }
                ModuleBodyItem::Thread(t) => {
                    // Lowering normally rejects this; under --thread-sim
                    // parallel it is skipped, so check it here too.
                    let reset_ty = m
                        .ports
                        .iter()
                        .find(|p| p.name.name == t.reset.name)
                        .map(|p| &p.ty);
                    if let Some(e) = crate::elaborate::thread_reset_level_mismatch(t, reset_ty) {
                        self.errors.push(e);
                    }
                    // Under --thread-sim parallel, lower_threads is skipped,
                    // so threads survive to typecheck. Mark thread-driven
                    // signals (CombAssign + SeqAssign LHS) as driven so the
                    // single-driver check sees them. Full typecheck of thread
                    // bodies is light in Phase 1 (the spike emitter rejects
                    // unsupported shapes itself).
                    let vob_ports = self.vec_of_bus_ports.clone();
                    fn mark_target(
                        target: &crate::ast::Expr,
                        driven: &mut HashSet<String>,
                        vob_ports: &HashMap<String, u32>,
                    ) {
                        // Bare Ident, `bus.sig`, `arr[i].sig`, `arr[i]` all flow
                        // through expr_flat_name_tc / expr_root_name_tc the same
                        // way they do for comb-block targets — ensures bus-port
                        // outputs assigned inside thread bodies satisfy the
                        // driver-completeness check.
                        let root = TypeChecker::expr_root_name_tc(target);
                        if !root.is_empty() {
                            driven.insert(root.clone());
                        }
                        let flat = TypeChecker::expr_flat_name_tc(target);
                        if !flat.is_empty() && flat != root {
                            driven.insert(flat.clone());
                        }
                        // Indexed Vec-of-bus target with a non-literal idx —
                        // mirror the comb-block handling: mark every flat copy.
                        if let crate::ast::ExprKind::FieldAccess(base, field) = &target.kind {
                            if let crate::ast::ExprKind::Index(arr, idx) = &base.kind {
                                if let crate::ast::ExprKind::Ident(arr_name) = &arr.kind {
                                    let is_lit =
                                        matches!(&idx.kind, crate::ast::ExprKind::Literal(_));
                                    if !is_lit {
                                        if let Some(&n) = vob_ports.get(arr_name) {
                                            for i in 0..n {
                                                driven.insert(format!(
                                                    "{}_{}_{}",
                                                    arr_name, i, field.name
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    fn walk_thread(
                        stmts: &[crate::ast::ThreadStmt],
                        driven: &mut HashSet<String>,
                        vob_ports: &HashMap<String, u32>,
                    ) {
                        use crate::ast::ThreadStmt;
                        for s in stmts {
                            match s {
                                ThreadStmt::CombAssign(a) => {
                                    mark_target(&a.target, driven, vob_ports)
                                }
                                ThreadStmt::SeqAssign(a) => {
                                    mark_target(&a.target, driven, vob_ports)
                                }
                                ThreadStmt::ForkTlmAssign(a) => {
                                    mark_target(&a.target, driven, vob_ports)
                                }
                                ThreadStmt::IfElse(ie) => {
                                    walk_thread(&ie.then_stmts, driven, vob_ports);
                                    walk_thread(&ie.else_stmts, driven, vob_ports);
                                }
                                ThreadStmt::For { body, .. }
                                | ThreadStmt::Lock { body, .. }
                                | ThreadStmt::DoUntil { body, .. } => {
                                    walk_thread(body, driven, vob_ports)
                                }
                                ThreadStmt::ForkJoin(branches, _) => {
                                    for b in branches {
                                        walk_thread(b, driven, vob_ports);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    walk_thread(&t.body, &mut driven, &vob_ports);
                    // `default comb ... end default` targets — these drive
                    // bus signals between active states; they also satisfy
                    // the driver-completeness check (every output port has
                    // at least a default value).
                    for s in &t.default_comb {
                        if let Stmt::Assign(a) = s {
                            mark_target(&a.target, &mut driven, &vob_ports);
                        }
                    }
                }
                ModuleBodyItem::Resource(_) => {
                    // Resources are lowered before typecheck.
                }
                ModuleBodyItem::Assert(a) => {
                    // Verify expr is Bool; require a Clock port. Resolve in
                    // SVA context so multi-cycle constructs (`past`, `|=>`)
                    // are legal inside this body and rejected elsewhere.
                    // `assert<bound_err>` additionally unlocks the spec
                    // builtins exact()/abs()/ulp().
                    self.in_sva_context = true;
                    self.in_bound_err = a.engine == crate::ast::AssertEngine::BoundErr;
                    let ty = self.resolve_expr_type(&a.expr, &m.name.name, &local_types);
                    self.in_bound_err = false;
                    self.in_sva_context = false;
                    if ty != Ty::Bool && ty != Ty::Error && ty != Ty::Todo {
                        self.errors.push(CompileError::general(
                            &format!(
                                "assert/cover expression must be Bool, found {}",
                                ty.display()
                            ),
                            a.expr.span,
                        ));
                    }
                    let has_clock = m.ports.iter().any(|p| matches!(&p.ty, TypeExpr::Clock(_)));
                    if !has_clock {
                        self.errors.push(CompileError::general(
                            "assert/cover requires a Clock port (needed for concurrent SVA)",
                            a.span,
                        ));
                    }
                }
                ModuleBodyItem::Function(f) => {
                    self.check_function(f);
                }
                ModuleBodyItem::TlmConnect(_) => {
                    // Source-level sugar lowered during elaboration.
                }
                ModuleBodyItem::TypeAlias(_) => {
                    // Aliases are substituted by `type_alias::resolve_type_aliases`
                    // before typecheck runs; reaching here means the resolver
                    // pre-pass was skipped (e.g. a programmatic AST). Silently
                    // ignore — the alias has no semantic effect on typecheck.
                }
            }
        }

        // Multi-driver check (SFG Check 1, closes #375)
        let sfg_drivers = crate::signal_flow::collect_module_drivers(m, self.source);
        self.errors
            .extend(crate::signal_flow::check_multi_driver(m, &sfg_drivers));

        // A wire declaration does not drive the wire. Instance-bound nets
        // retain their declaration syntax; a misspelled output connection must
        // still expose the intended, declared wire as undriven (#1074).
        for item in &m.body {
            if let ModuleBodyItem::WireDecl(w) = item {
                // Bus bundles have per-field drivers, often split between
                // initiator and target instances. They need field-level checks.
                if matches!(local_types.get(&w.name.name), Some(Ty::Bus(_))) {
                    continue;
                }
                let name = &w.name.name;
                let has_driver = driven.contains(name)
                    || sfg_drivers.keys().any(|key| {
                        key == name
                            || key.starts_with(&format!("{name}["))
                            || key.starts_with(&format!("{name}."))
                    });
                if !has_driver {
                    self.errors.push(CompileError::general(
                        &format!("wire `{name}` has no driver"),
                        w.name.span,
                    ));
                }
            }
        }

        // Check all output ports are driven
        for p in &m.ports {
            if let Some(ref bi) = p.bus_info {
                // Bus port: check each output signal is driven (flattened name: port_signal).
                // For Vec<Bus,N> ports, check each of the N copies independently.
                let bus_name = &bi.bus_name.name;
                if let Some((crate::resolve::Symbol::Bus(info), _)) = self.global_symbol(bus_name) {
                    let mut pm = info.default_param_map();
                    for pa in &bi.params {
                        pm.insert(pa.name.name.clone(), &pa.value);
                    }
                    let eff = info.effective_signals(&pm);
                    let prefixes: Vec<String> = match bi.count.as_ref() {
                        None => vec![p.name.name.clone()],
                        Some(_) => {
                            let n = self
                                .vec_of_bus_ports
                                .get(&p.name.name)
                                .copied()
                                .unwrap_or(0);
                            (0..n).map(|i| format!("{}_{}", p.name.name, i)).collect()
                        }
                    };
                    for prefix in &prefixes {
                        for (sname, sdir, _) in &eff {
                            let actual_dir = match bi.perspective {
                                BusPerspective::Initiator => *sdir,
                                BusPerspective::Target => (*sdir).flip(),
                            };
                            if actual_dir == Direction::Out {
                                let flat = format!("{}_{}", prefix, sname);
                                if !driven.contains(&flat) {
                                    self.errors.push(CompileError::UndriveOutput {
                                        name: flat,
                                        span: crate::diagnostics::span_to_source_span(p.name.span),
                                    });
                                }
                            }
                        }
                    }
                }
            } else if p.direction == Direction::Out && !driven.contains(&p.name.name) {
                self.errors.push(CompileError::UndriveOutput {
                    name: p.name.name.clone(),
                    span: crate::diagnostics::span_to_source_span(p.name.span),
                });
            }
        }

        // ── CDC check: detect cross-domain register reads ─────────────────────
        // Build clock port → domain name map
        let clk_domain: HashMap<String, String> = m
            .ports
            .iter()
            .filter_map(|p| {
                if let TypeExpr::Clock(domain) = &p.ty {
                    Some((p.name.name.clone(), domain.name.clone()))
                } else {
                    None
                }
            })
            .collect();

        // Phase 1 RDC and the in-module CDC pass share the multi-clock gate,
        // but not the pragma opt-outs:
        //   `pragma cdc_safe;` opts out of CDC + phase 1 (legacy);
        //   `pragma rdc_safe;` opts out of the RDC phases only — CDC still runs.
        if clk_domain.len() >= 2 {
            // Build reg → domain map (which domain drives each register)
            let mut reg_domain: HashMap<String, String> = HashMap::new();
            for item in &m.body {
                if let ModuleBodyItem::RegBlock(rb) = item {
                    if let Some(domain) = clk_domain.get(&rb.clock.name) {
                        let mut assigned = HashSet::new();
                        Self::collect_stmt_targets(&rb.stmts, &mut assigned);
                        for name in assigned {
                            reg_domain.insert(name, domain.clone());
                        }
                    }
                }
            }

            if !m.cdc_safe {
                // For each seq block, check reads against domain map
                for item in &m.body {
                    if let ModuleBodyItem::RegBlock(rb) = item {
                        if let Some(this_domain) = clk_domain.get(&rb.clock.name) {
                            let mut reads = HashSet::new();
                            Self::collect_stmt_reads(&rb.stmts, &mut reads);
                            for name in &reads {
                                if let Some(src_domain) = reg_domain.get(name) {
                                    if src_domain != this_domain {
                                        self.errors.push(CompileError::general(
                                            &format!(
                                                "CDC violation: register `{name}` is driven in domain `{src_domain}` \
                                                 but read in domain `{this_domain}` (clock `{}`). \
                                                 Use a `synchronizer` or async `fifo` to cross clock domains",
                                                rb.clock.name
                                            ),
                                            rb.span,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }

                // Comb → seq crossings. Each comb signal — a `comb` block
                // target or a `let` — is checked against its OWN transitive
                // register fan-in, through wires, other comb targets and
                // `let`s, across comb blocks. Not against the union of
                // everything its comb block reads: that flags `a = ra;`
                // because a sibling `b = rb;` in the same block reads a
                // foreign-domain register (false positive) and names that
                // unrelated register as the source. Diagnostics point at the
                // comb block or `let` that drives the signal.
                let comb_deps = Self::module_comb_deps(m);
                let mut comb_signals: Vec<(Span, Vec<String>)> = Vec::new();
                for item in &m.body {
                    match item {
                        ModuleBodyItem::CombBlock(cb) => {
                            let mut targets = HashSet::new();
                            Self::collect_comb_stmt_targets(&cb.stmts, &mut targets);
                            let mut targets: Vec<String> = targets.into_iter().collect();
                            targets.sort();
                            comb_signals.push((cb.span, targets));
                        }
                        ModuleBodyItem::LetBinding(lb) => {
                            let names = if lb.destructure_fields.is_empty() {
                                vec![lb.name.name.clone()]
                            } else {
                                lb.destructure_fields
                                    .iter()
                                    .map(|f| f.name.clone())
                                    .collect()
                            };
                            comb_signals.push((lb.span, names));
                        }
                        _ => {}
                    }
                }
                for (span, signals) in &comb_signals {
                    for target in signals {
                        let src_regs = Self::comb_reg_fanin(target, &comb_deps, &reg_domain);
                        if src_regs.is_empty() {
                            continue;
                        }
                        // Check if any seq block in a different domain reads this signal
                        for item in &m.body {
                            if let ModuleBodyItem::RegBlock(rb) = item {
                                if let Some(consumer_domain) = clk_domain.get(&rb.clock.name) {
                                    let mut seq_reads = HashSet::new();
                                    Self::collect_stmt_reads(&rb.stmts, &mut seq_reads);
                                    if !seq_reads.contains(target) {
                                        continue;
                                    }
                                    for name in &src_regs {
                                        let src_domain = &reg_domain[name];
                                        if src_domain != consumer_domain {
                                            self.errors.push(CompileError::general(
                                                &format!(
                                                    "CDC violation: comb signal `{target}` reads register `{name}` \
                                                     (domain `{src_domain}`) but is consumed in domain `{consumer_domain}`. \
                                                     Use a `synchronizer` or async `fifo` to cross clock domains"
                                                ),
                                                *span,
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // CDC check across instance boundaries
                for item in &m.body {
                    if let ModuleBodyItem::Inst(inst) = item {
                        self.check_inst_cdc(inst, &clk_domain, &reg_domain, m);
                    }
                }
            }

            if !m.cdc_safe && !m.rdc_safe {
                // ── RDC check: a reset signal used by registers in more than
                // one clock domain is unsafe (deassertion not synchronised).
                // Reset's "domain" is inferred from the registers that use it
                // — no separate annotation needed. Fix is `synchronizer kind
                // reset` to deassert-synchronise the reset into the new domain.
                //
                // v1 narrows the check to **async** reset ports. Sync resets
                // crossing domains are technically a CDC concern (reset signal
                // treated as data) but rarely a real bug in practice — they
                // propagate through clocks and the deassertion-edge race that
                // makes async cross-domain reset dangerous doesn't apply. If
                // false-negatives become an issue, broaden by removing the
                // is-async filter below.
                let async_reset_ports: HashSet<String> = m
                    .ports
                    .iter()
                    .filter_map(|p| {
                        if let TypeExpr::Reset(ResetKind::Async, _) = &p.ty {
                            Some(p.name.name.clone())
                        } else {
                            None
                        }
                    })
                    .collect();
                // Tracks (reset_signal_name → set of (clock_domain, conflict span)).
                // Span carries the first reg-decl that introduced each domain so
                // the diagnostic can point at the offending site. Both inline
                // `reg` decls and `port reg` decls participate.
                let mut reset_users: HashMap<String, Vec<(String, crate::lexer::Span)>> =
                    HashMap::new();
                let record_reset = |sig: &str,
                                    reg_name: &str,
                                    span: crate::lexer::Span,
                                    reset_users: &mut HashMap<
                    String,
                    Vec<(String, crate::lexer::Span)>,
                >| {
                    if let Some(domain) = reg_domain.get(reg_name) {
                        let entry = reset_users.entry(sig.to_string()).or_default();
                        if !entry.iter().any(|(d, _)| d == domain) {
                            entry.push((domain.clone(), span));
                        }
                    }
                };
                for item in &m.body {
                    if let ModuleBodyItem::RegDecl(rd) = item {
                        let sig_name = match &rd.reset {
                            RegReset::None => continue,
                            RegReset::Explicit(s, _, _, _) => s.name.clone(),
                            RegReset::Inherit(s, _) => s.name.clone(),
                        };
                        if !async_reset_ports.contains(&sig_name) {
                            continue;
                        }
                        record_reset(&sig_name, &rd.name.name, rd.name.span, &mut reset_users);
                    }
                }
                for p in &m.ports {
                    if let Some(ri) = &p.reg_info {
                        let sig_name = match &ri.reset {
                            RegReset::None => continue,
                            RegReset::Explicit(s, _, _, _) => s.name.clone(),
                            RegReset::Inherit(s, _) => s.name.clone(),
                        };
                        if !async_reset_ports.contains(&sig_name) {
                            continue;
                        }
                        record_reset(&sig_name, &p.name.name, p.name.span, &mut reset_users);
                    }
                }
                for (sig, users) in &reset_users {
                    if users.len() > 1 {
                        let domains: Vec<&str> = users.iter().map(|(d, _)| d.as_str()).collect();
                        // Point at the second domain's introducer — the first is
                        // the established domain, the second is the violating
                        // crossing.
                        let report_span = users[1].1;
                        self.errors.push(CompileError::general(
                            &format!(
                                "RDC violation: reset signal `{sig}` is used by registers in \
                                 multiple clock domains ({}). Use `synchronizer kind reset` to \
                                 deassert-synchronise the reset into each receiving domain.",
                                domains.join(", ")
                            ),
                            report_span,
                        ));
                    }
                }
            }
        }

        // ── Phase 2a RDC: data-path async reset domain crossing ─────────
        // Each async reset signal originates its OWN domain (by name).
        // Sync and reset-none flops are transparent — they propagate
        // whatever async domains reach their data input. Violation:
        //   f.Async        and any data source reaches domain ≠ f.reset
        //   f.{Sync,None}  and the reach set contains > 1 domain.
        //
        // Fires on any module (single- or multi-clock-domain). Phase 2a
        // is intentionally NOT gated on `pragma cdc_safe;` — that pragma
        // suppresses CDC and the phase-1 cross-clock RDC structural
        // check, but the data-path RDC hazard is structurally distinct
        // (a single-clock multi-reset module trips it without any CDC
        // concern). A future `pragma rdc_safe;` annotation will be the
        // dedicated opt-out; for now, fix the design or refactor the
        // resets through synchronizers.
        // `pragma rdc_safe;` blanket-suppresses every data-flow / boundary
        // RDC check (phases 2a–2d). The cross-clock structural rule
        // (phase 1, gated above) honours this pragma too.
        if !m.rdc_safe {
            self.check_rdc_phase2a(m);
            self.check_reconvergent_syncs(m);
            self.check_rdc_combiner_at_inst(m);
        }

        // Validate `implements` template conformance
        if let Some(ref tmpl_name) = m.implements {
            self.check_implements(m, tmpl_name);
        }

        // Warn about port reg outputs assigned inside state-dependent if/elsif chains.
        // port reg adds 1-cycle output latency — if the output is driven by FSM state,
        // the value appears 1 cycle after the state transition, which is a common
        // source of timing mismatch with testbench models.
        self.check_port_reg_timing(m);

        // Deprecation: legacy `port reg NAME: out T` → suggest
        // `port NAME: out pipe_reg<T, 1>`. Both spellings emit identical
        // SV, so this is a pure soft nudge. Suppressed when ARCH_NO_DEPRECATIONS
        // is set (useful for large legacy codebases migrating incrementally).
        if std::env::var("ARCH_NO_DEPRECATIONS").is_err() {
            for p in &m.ports {
                if let Some(ri) = &p.reg_info {
                    if ri.legacy_port_reg {
                        self.warnings.push(CompileWarning {
                            message: format!(
                                "`port reg {name}: ...` is deprecated — use `port {name}: out pipe_reg<T, 1> ...` instead (identical SV; latency is visible in the port signature).",
                                name = p.name.name
                            ),
                            span: p.span,
                        });
                    }
                }
            }
        }

        // Tier 1.5 (Option A): warn on handshake payload reads that are not
        // enclosed in an `if <port>.<valid>` scope. Catches consumer-side
        // contract violations (reading stale/undefined payload when the
        // producer hasn't asserted valid). See doc/archive/plan_handshake_construct.md.
        self.check_handshake_reads(m);
    }

    /// Check an `inst` declaration: validates port connections (unconnected
    /// inputs error, unconnected outputs warn), expands whole-bus connections
    /// to per-signal driven entries, and marks output signals as driven.
    /// Extracted from `check_module`'s main pass for readability — the
    /// original arm was 122 lines.
    pub(crate) fn check_inst_decl(&mut self, inst: &InstDecl, driven: &mut HashSet<String>) {
        self.check_snake_case(&inst.name);
        self.check_inst_param_constraints(inst);
        // Find the target construct's bus port info for whole-bus expansion
        let target_bus_ports: Vec<(String, String)> = self
            .source
            .items
            .iter()
            .find_map(|item| match item {
                Item::Module(m2) if m2.name.name == inst.module_name.name => {
                    Some(m2.ports.as_slice())
                }
                Item::Fsm(f2) if f2.name.name == inst.module_name.name => Some(f2.ports.as_slice()),
                _ => None,
            })
            .map(|ports| {
                ports
                    .iter()
                    .filter_map(|p| {
                        p.bus_info
                            .as_ref()
                            .map(|bi| (p.name.name.clone(), bi.bus_name.name.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();

        // Check for unconnected ports on the instantiated construct.
        //
        // Bus ports can be connected in one of two shapes:
        //   (a) whole-bus: `p -> tb;` — connection.port_name == "p"
        //   (b) per-field: `p.cmd_valid <- x; p.cmd_addr <- y;` —
        //       the parser concatenates base.field, producing
        //       port_name == "p_cmd_valid", "p_cmd_addr", ...
        // For the per-field shape we consider the bus port connected
        // if any connection's port_name starts with `<bus_port>_`.
        {
            let child_ports: Option<&[PortDecl]> =
                self.source.items.iter().find_map(|item| match item {
                    Item::Module(m2) if m2.name.name == inst.module_name.name => {
                        Some(m2.ports.as_slice())
                    }
                    Item::Fsm(f2) if f2.name.name == inst.module_name.name => {
                        Some(f2.ports.as_slice())
                    }
                    Item::Pipeline(p2) if p2.name.name == inst.module_name.name => {
                        Some(p2.ports.as_slice())
                    }
                    _ => None,
                });
            if let Some(ports) = child_ports {
                let connected: std::collections::HashSet<&str> = inst
                    .connections
                    .iter()
                    .map(|c| c.port_name.name.as_str())
                    .collect();
                for port in ports {
                    // Skip Clock and Reset ports — they may be handled via domain defaults
                    let is_infra = matches!(&port.ty, TypeExpr::Clock(_) | TypeExpr::Reset(_, _));
                    if is_infra {
                        continue;
                    }
                    let name = port.name.name.as_str();
                    let is_connected = if port.bus_info.is_some() {
                        // Accept whole-bus OR per-field bindings.
                        let prefix = format!("{}_", name);
                        connected.contains(name) || connected.iter().any(|c| c.starts_with(&prefix))
                    } else {
                        connected.contains(name)
                    };
                    if !is_connected {
                        if port.direction == Direction::In {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "input port `{}` of `{}` is not connected in inst `{}`",
                                    name, inst.module_name.name, inst.name.name
                                ),
                                inst.span,
                            ));
                        } else {
                            self.warnings.push(CompileWarning {
                                message: format!(
                                    "output port `{}` of `{}` is not connected in inst `{}`",
                                    name, inst.module_name.name, inst.name.name
                                ),
                                span: inst.span,
                            });
                        }
                    }
                }
            }
        }

        // Validate connections → ports (reverse direction) before driven marking.
        self.validate_inst_ports(inst);

        // Base names of the child's Vec-of-bus ports (`port mm: ...
        // Vec<Bus, N>`). The parser flattens a per-element connection
        // `mm[k] <- ...` into port_name `mm_<k>`, so to credit the right
        // parent driver below we must recognise `mm_<k>` as element k of
        // the child's `mm` port. We only need to know which child ports are
        // Vec-of-bus (count present) — not the concrete N — so this avoids
        // resolving a possibly param-dependent count here.
        let child_vob_bases: Vec<String> = self
            .source
            .items
            .iter()
            .find_map(|item| match item {
                Item::Module(m2) if m2.name.name == inst.module_name.name => {
                    Some(m2.ports.as_slice())
                }
                Item::Fsm(f2) if f2.name.name == inst.module_name.name => Some(f2.ports.as_slice()),
                Item::Pipeline(p2) if p2.name.name == inst.module_name.name => {
                    Some(p2.ports.as_slice())
                }
                _ => None,
            })
            .map(|ports| {
                ports
                    .iter()
                    .filter(|p| p.bus_info.as_ref().map_or(false, |bi| bi.count.is_some()))
                    .map(|p| p.name.name.clone())
                    .collect()
            })
            .unwrap_or_default();

        // Mark connected output ports as driven
        for conn in &inst.connections {
            // Resolve the child bus port this connection targets. Whole-bus
            // (`mm <- ...`) keeps the port name verbatim; per-element
            // (`mm[k] <- ...`, flattened to `mm_<k>`) strips the trailing
            // `_<idx>` back to the Vec-of-bus base `mm`.
            let conn_port_base: String = child_vob_bases
                .iter()
                .find_map(|base| {
                    let rest = conn.port_name.name.strip_prefix(&format!("{base}_"))?;
                    rest.parse::<u32>().ok().map(|_| base.clone())
                })
                .unwrap_or_else(|| conn.port_name.name.clone());
            if conn.direction == ConnectDir::Output {
                if let ExprKind::Ident(name) = &conn.signal.kind {
                    driven.insert(name.clone());
                }
                // Bus port FieldAccess: itcm.cmd_valid → driven itcm_cmd_valid
                let flat = Self::expr_flat_name_tc(&conn.signal);
                if !flat.is_empty() {
                    driven.insert(flat);
                }
                // Packed Vec-of-bus port-element drive:
                // `Index(Ident("<base>_<sig>"), <i>)` from the thread-wrapper
                // emission credits the per-element flat name `<base>_<i>_<sig>`
                // that the undriven-port check looks for. Detect when the
                // base ident matches a `<vobport>_<sig>` pair.
                if let ExprKind::Index(arr, idx) = &conn.signal.kind {
                    if let (ExprKind::Ident(arr_name), ExprKind::Literal(LitKind::Dec(i))) =
                        (&arr.kind, &idx.kind)
                    {
                        // Try every Vec-of-bus port name as a prefix.
                        for (vobport, _n) in self.vec_of_bus_ports.iter() {
                            let prefix = format!("{vobport}_");
                            if let Some(sig) = arr_name.strip_prefix(&prefix) {
                                driven.insert(format!("{vobport}_{i}_{sig}"));
                            }
                        }
                    }
                }
            }
            // Whole-bus connection: axi_rd -> m_axi_mm2s expands to N signals.
            // The inst's bus port drives/receives signals based on its perspective.
            // We need to mark parent signals as "driven" when the inst OUTPUTS them.
            if let Some((_, bus_name)) = target_bus_ports
                .iter()
                .find(|(pn, _)| *pn == conn_port_base)
            {
                if let Some((crate::resolve::Symbol::Bus(info), _)) = self.global_symbol(bus_name) {
                    // Find the inst's bus port perspective, params, and Vec count.
                    let inst_bus_info = self
                        .source
                        .items
                        .iter()
                        .find_map(|item| match item {
                            Item::Module(m2) if m2.name.name == inst.module_name.name => {
                                Some(m2.ports.as_slice())
                            }
                            Item::Fsm(f2) if f2.name.name == inst.module_name.name => {
                                Some(f2.ports.as_slice())
                            }
                            _ => None,
                        })
                        .and_then(|ports| {
                            ports
                                .iter()
                                .find(|p| p.name.name == conn_port_base)
                                .and_then(|p| p.bus_info.as_ref())
                        });
                    let inst_perspective = inst_bus_info.map(|bi| bi.perspective);
                    // Inst port's Vec count (Some(N) means `port: ... Vec<Bus, N>`).
                    let inst_vec_count: Option<u32> = inst_bus_info
                        .and_then(|bi| bi.count.as_ref())
                        .and_then(|ce| {
                            let empty: HashMap<String, Ty> = HashMap::new();
                            self.eval_const_expr(ce, &empty).map(|v| v as u32)
                        });

                    // Resolve the parent-side base prefix(es):
                    //   * `Ident("w")`           → `w`            (scalar bus wire/port)
                    //                              or when inst port is Vec<Bus,N> and
                    //                              `w` is also Vec<Bus,N>: expand to
                    //                              `w_0`, `w_1`, ..., `w_{N-1}`.
                    //   * `Index(Ident("v"), i)` → `v_<i>`        (Vec-of-bus element)
                    let sig_bases: Vec<String> = match &conn.signal.kind {
                        ExprKind::Ident(n) => {
                            // Whole-Vec forwarding: child port `m: ... Vec<Bus,N>`
                            // wired to parent ident `n` that is itself a Vec-of-Bus
                            // port. Expand to N per-element prefixes so the
                            // undriven-port check sees `n_0_<sig>`, `n_1_<sig>`, ...
                            // (which is what the prefixes loop at the module-level
                            // undriven check produces for a Vec<Bus,N> parent port).
                            if let Some(n_count) = inst_vec_count {
                                if self.vec_of_bus_ports.get(n).copied() == Some(n_count) {
                                    (0..n_count).map(|i| format!("{}_{}", n, i)).collect()
                                } else {
                                    vec![n.clone()]
                                }
                            } else {
                                vec![n.clone()]
                            }
                        }
                        ExprKind::Index(arr, idx) => {
                            if let (ExprKind::Ident(arr_name), ExprKind::Literal(LitKind::Dec(i))) =
                                (&arr.kind, &idx.kind)
                            {
                                vec![format!("{}_{}", arr_name, i)]
                            } else {
                                Vec::new()
                            }
                        }
                        _ => Vec::new(),
                    };
                    if !sig_bases.is_empty() {
                        let mut pm = info.default_param_map();
                        if let Some(bi) = inst_bus_info {
                            for pa in &bi.params {
                                pm.insert(pa.name.name.clone(), &pa.value);
                            }
                        }
                        let eff = info.effective_signals(&pm);
                        for sig_base in &sig_bases {
                            for (sname, sdir, _) in &eff {
                                // Determine actual direction from inst's perspective
                                let inst_dir = match inst_perspective {
                                    Some(BusPerspective::Initiator) => *sdir,
                                    Some(BusPerspective::Target) => (*sdir).flip(),
                                    None => *sdir,
                                };
                                // If signal is an output FROM the inst, it drives the parent wire/port
                                if inst_dir == Direction::Out {
                                    driven.insert(format!("{}_{}", sig_base, sname));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    /// Compile-time lint: if a module has a bus port whose bus declares one or
    /// more `handshake` channels, every read of a payload signal inside
    /// comb/seq/latch blocks should sit under an `if <port>.<valid>` (or the
    /// variant's `<port>.<req>`) conditional.
    ///
    /// v1 scope:
    /// - Recognized guards: the exact valid/req field access (`port.ch_valid`),
    ///   either directly as the if-condition or as an AND-conjunct of it.
    /// - Does NOT trace let-bindings: `let g = port.ch_valid; if g ...` is a
    ///   known false-positive and documented in the plan. If this becomes
    ///   noisy, extend by resolving single-ident let RHS before matching.
    /// - Variants with no valid signal (`ready_only`) are skipped entirely;
    ///   `req_ack_2phase` uses the pending-transfer guard (`req != ack`).
    pub(crate) fn check_handshake_reads(&mut self, m: &ModuleDecl) {
        use std::collections::HashMap as Map;
        // port_name -> Vec<(channel_name, guard, payload_field_names)>
        let mut info: Map<String, Vec<(String, HandshakePayloadGuard, Vec<String>)>> = Map::new();
        for p in &m.ports {
            let Some(ref bi) = p.bus_info else {
                continue;
            };
            let Some(crate::resolve::Symbol::Bus(binfo)) =
                self.global_symbol(&bi.bus_name.name).map(|(s, _)| s)
            else {
                continue;
            };
            for hs in &binfo.handshakes {
                let guard = match hs.variant.name.as_str() {
                    "valid_ready" | "valid_only" | "valid_stall" => {
                        HandshakePayloadGuard::Field(format!("{}_valid", hs.name.name))
                    }
                    "req_ack_4phase" => {
                        HandshakePayloadGuard::Field(format!("{}_req", hs.name.name))
                    }
                    "req_ack_2phase" => HandshakePayloadGuard::ReqAck2PhasePending {
                        req_field: format!("{}_req", hs.name.name),
                        ack_field: format!("{}_ack", hs.name.name),
                    },
                    _ => continue,
                };
                let payloads: Vec<String> =
                    hs.payload_names.iter().map(|i| i.name.clone()).collect();
                info.entry(p.name.name.clone()).or_default().push((
                    hs.name.name.clone(),
                    guard,
                    payloads
                        .into_iter()
                        .map(|n| format!("{}_{}", hs.name.name, n))
                        .collect(),
                ));
            }
        }
        if info.is_empty() {
            return;
        }

        for item in &m.body {
            match item {
                ModuleBodyItem::CombBlock(cb) => {
                    for s in &cb.stmts {
                        self.walk_comb_for_hs_reads(s, &[], &info);
                    }
                }
                ModuleBodyItem::RegBlock(rb) => {
                    for s in &rb.stmts {
                        self.walk_seq_for_hs_reads(s, &[], &info);
                    }
                }
                ModuleBodyItem::LatchBlock(lb) => {
                    for s in &lb.stmts {
                        self.walk_seq_for_hs_reads(s, &[], &info);
                    }
                }
                _ => {}
            }
        }
    }

    fn walk_comb_for_hs_reads(
        &mut self,
        stmt: &Stmt,
        enclosing: &[&Expr],
        info: &std::collections::HashMap<String, Vec<(String, HandshakePayloadGuard, Vec<String>)>>,
    ) {
        match stmt {
            Stmt::Assign(a) => {
                self.check_expr_for_unguarded_payload(&a.value, enclosing, info, a.span);
            }
            Stmt::IfElse(ie) => {
                // Expressions inside the condition itself don't get the
                // condition as a guard — they're evaluated before the branch.
                self.check_expr_for_unguarded_payload(&ie.cond, enclosing, info, ie.span);
                let mut then_stack: Vec<&Expr> = enclosing.to_vec();
                then_stack.push(&ie.cond);
                for s in &ie.then_stmts {
                    self.walk_comb_for_hs_reads(s, &then_stack, info);
                }
                // Else branch does NOT add the condition (would need negation logic).
                for s in &ie.else_stmts {
                    self.walk_comb_for_hs_reads(s, enclosing, info);
                }
            }
            Stmt::Match(mm) => {
                self.check_expr_for_unguarded_payload(&mm.scrutinee, enclosing, info, mm.span);
                for arm in &mm.arms {
                    for s in &arm.body {
                        self.walk_comb_for_hs_reads(s, enclosing, info);
                    }
                }
            }
            Stmt::For(fl) => {
                for s in &fl.body {
                    self.walk_comb_for_hs_reads(s, enclosing, info);
                }
            }
            Stmt::Init(_) | Stmt::WaitUntil(..) | Stmt::DoUntil { .. } => {
                unreachable!("seq-only Stmt variant inside comb-context walker")
            }
            Stmt::Log(_) => {}
        }
    }

    fn walk_seq_for_hs_reads(
        &mut self,
        stmt: &Stmt,
        enclosing: &[&Expr],
        info: &std::collections::HashMap<String, Vec<(String, HandshakePayloadGuard, Vec<String>)>>,
    ) {
        match stmt {
            Stmt::Assign(a) => {
                self.check_expr_for_unguarded_payload(&a.value, enclosing, info, a.span);
            }
            Stmt::IfElse(ie) => {
                self.check_expr_for_unguarded_payload(&ie.cond, enclosing, info, ie.span);
                let mut then_stack: Vec<&Expr> = enclosing.to_vec();
                then_stack.push(&ie.cond);
                for s in &ie.then_stmts {
                    self.walk_seq_for_hs_reads(s, &then_stack, info);
                }
                for s in &ie.else_stmts {
                    self.walk_seq_for_hs_reads(s, enclosing, info);
                }
            }
            Stmt::Match(mm) => {
                self.check_expr_for_unguarded_payload(&mm.scrutinee, enclosing, info, mm.span);
                for arm in &mm.arms {
                    for s in &arm.body {
                        self.walk_seq_for_hs_reads(s, enclosing, info);
                    }
                }
            }
            Stmt::For(fl) => {
                for s in &fl.body {
                    self.walk_seq_for_hs_reads(s, enclosing, info);
                }
            }
            Stmt::Init(ib) => {
                for s in &ib.body {
                    self.walk_seq_for_hs_reads(s, enclosing, info);
                }
            }
            Stmt::DoUntil { body, cond, span } => {
                self.check_expr_for_unguarded_payload(cond, enclosing, info, *span);
                for s in body {
                    self.walk_seq_for_hs_reads(s, enclosing, info);
                }
            }
            Stmt::WaitUntil(e, sp) => {
                self.check_expr_for_unguarded_payload(e, enclosing, info, *sp);
            }
            Stmt::Log(_) => {}
        }
    }

    /// Scan `expr` for reads of `<port>.<payload_field>` where the (port,field)
    /// pair is known to be a handshake payload. If no enclosing condition
    /// guards the access, emit a warning.
    pub(crate) fn check_expr_for_unguarded_payload(
        &mut self,
        expr: &Expr,
        enclosing: &[&Expr],
        info: &std::collections::HashMap<String, Vec<(String, HandshakePayloadGuard, Vec<String>)>>,
        default_span: Span,
    ) {
        match &expr.kind {
            ExprKind::FieldAccess(base, field) => {
                if let ExprKind::Ident(port) = &base.kind {
                    if let Some(channels) = info.get(port) {
                        for (ch_name, guard, payload_fields) in channels {
                            if payload_fields.iter().any(|pf| pf == &field.name) {
                                let needs_guard = guard.display(port);
                                if !enclosing
                                    .iter()
                                    .any(|c| cond_contains_guard(c, port, guard))
                                {
                                    let span = if expr.span.start == 0 && expr.span.end == 0 {
                                        default_span
                                    } else {
                                        expr.span
                                    };
                                    self.warnings.push(CompileWarning {
                                        message: format!(
                                            "handshake payload `{}.{}` (channel `{}`) is read outside an `if {}` guard — consumer may observe stale/undefined data. Guard the read: `if {} ...`",
                                            port, field.name, ch_name, needs_guard, needs_guard
                                        ),
                                        span,
                                    });
                                }
                            }
                        }
                    }
                }
                self.check_expr_for_unguarded_payload(base, enclosing, info, default_span);
            }
            ExprKind::Binary(op, l, r) => {
                self.check_expr_for_unguarded_payload(l, enclosing, info, default_span);
                // Short-circuit `and` / `&`: the right-hand side only evaluates
                // when the left-hand side is true, so `l` acts as an enclosing
                // guard while we check `r`. Matches the recursive walk in
                // `cond_contains_guard` which also treats And/BitAnd as
                // conjunction. `Or` does not short-circuit this way (either
                // side can be the deciding operand), so leave it alone.
                if matches!(op, BinOp::And | BinOp::BitAnd) {
                    let mut extended: Vec<&Expr> = enclosing.to_vec();
                    extended.push(l);
                    self.check_expr_for_unguarded_payload(r, &extended, info, default_span);
                } else {
                    self.check_expr_for_unguarded_payload(r, enclosing, info, default_span);
                }
            }
            ExprKind::Unary(_, e) => {
                self.check_expr_for_unguarded_payload(e, enclosing, info, default_span);
            }
            ExprKind::Index(b, i) => {
                self.check_expr_for_unguarded_payload(b, enclosing, info, default_span);
                self.check_expr_for_unguarded_payload(i, enclosing, info, default_span);
            }
            ExprKind::BitSlice(b, hi, lo) => {
                self.check_expr_for_unguarded_payload(b, enclosing, info, default_span);
                self.check_expr_for_unguarded_payload(hi, enclosing, info, default_span);
                self.check_expr_for_unguarded_payload(lo, enclosing, info, default_span);
            }
            ExprKind::PartSelect(b, s, w, _) => {
                self.check_expr_for_unguarded_payload(b, enclosing, info, default_span);
                self.check_expr_for_unguarded_payload(s, enclosing, info, default_span);
                self.check_expr_for_unguarded_payload(w, enclosing, info, default_span);
            }
            ExprKind::MethodCall(b, _, args) => {
                self.check_expr_for_unguarded_payload(b, enclosing, info, default_span);
                for a in args {
                    self.check_expr_for_unguarded_payload(a, enclosing, info, default_span);
                }
            }
            ExprKind::FunctionCall(_, args) => {
                for a in args {
                    self.check_expr_for_unguarded_payload(a, enclosing, info, default_span);
                }
            }
            ExprKind::Ternary(c, t, e) => {
                self.check_expr_for_unguarded_payload(c, enclosing, info, default_span);
                // Then-branch only evaluates when `c` is true → treat `c` as
                // an enclosing guard. Else-branch stays un-augmented because
                // we can't easily synthesize `!c` as a condition the existing
                // `cond_contains_guard` walker understands (it only accepts
                // positive AND-conjunctions of guard fields).
                let mut then_encl: Vec<&Expr> = enclosing.to_vec();
                then_encl.push(c);
                self.check_expr_for_unguarded_payload(t, &then_encl, info, default_span);
                self.check_expr_for_unguarded_payload(e, enclosing, info, default_span);
            }
            ExprKind::ExprMatch(s, arms) => {
                self.check_expr_for_unguarded_payload(s, enclosing, info, default_span);
                for arm in arms {
                    self.check_expr_for_unguarded_payload(
                        &arm.value,
                        enclosing,
                        info,
                        default_span,
                    );
                }
            }
            _ => {}
        }
    }

    pub(crate) fn check_implements(&mut self, m: &ModuleDecl, tmpl_name: &Ident) {
        // Find the template in the source file
        let tmpl = self.source.items.iter().find_map(|item| {
            if let Item::Template(t) = item {
                if t.name.name == tmpl_name.name {
                    Some(t)
                } else {
                    None
                }
            } else {
                None
            }
        });
        let tmpl = match tmpl {
            Some(t) => t,
            None => {
                self.errors.push(CompileError::general(
                    &format!("template `{}` not found", tmpl_name.name),
                    tmpl_name.span,
                ));
                return;
            }
        };

        // Check required params
        for tp in &tmpl.params {
            let found = m.params.iter().any(|mp| mp.name.name == tp.name.name);
            if !found {
                self.errors.push(CompileError::general(
                    &format!(
                        "module `{}` is missing param `{}` required by template `{}`",
                        m.name.name, tp.name.name, tmpl.name.name
                    ),
                    m.name.span,
                ));
            }
        }

        // Check required ports (name + direction)
        for tp in &tmpl.ports {
            let found = m.ports.iter().find(|mp| mp.name.name == tp.name.name);
            match found {
                None => {
                    self.errors.push(CompileError::general(
                        &format!(
                            "module `{}` is missing port `{}` required by template `{}`",
                            m.name.name, tp.name.name, tmpl.name.name
                        ),
                        m.name.span,
                    ));
                }
                Some(mp) => {
                    if mp.direction != tp.direction {
                        self.errors.push(CompileError::general(
                            &format!("port `{}` direction mismatch: template requires {:?}, module has {:?}",
                                     tp.name.name, tp.direction, mp.direction),
                            mp.name.span,
                        ));
                    }
                }
            }
        }

        // Check required hooks
        for th in &tmpl.hooks {
            let found = m.hooks.iter().any(|mh| mh.hook_name.name == th.name.name);
            if !found {
                self.errors.push(CompileError::general(
                    &format!(
                        "module `{}` is missing hook `{}` required by template `{}`",
                        m.name.name, th.name.name, tmpl.name.name
                    ),
                    m.name.span,
                ));
            }
        }
    }

    /// Warn when **deprecated** `port reg` outputs are assigned inside
    /// state-dependent if/elsif chains in seq blocks. The motivation is the
    /// implicit 1-cycle latency the legacy `port reg` form hides — a common
    /// timing mismatch with testbench models that expect same-cycle outputs.
    ///
    /// Filter is `ri.legacy_port_reg` (not just `reg_info.is_some()`) so that:
    ///   * user-written `port: out pipe_reg<T, N>` is silent — the user has
    ///     explicitly opted into the N-cycle latency by writing the type, so
    ///     the foot-gun the warning was designed to catch doesn't apply;
    ///   * thread-lowering synthesizes port-regs with `legacy_port_reg: false`
    ///     (see `src/elaborate.rs::lower_threads`), so internal artifacts the
    ///     user can't act on are silent automatically — no separate
    ///     `synthesized` flag needed.
    pub(crate) fn check_port_reg_timing(&mut self, m: &ModuleDecl) {
        // Collect names of *legacy-form* registered output ports only.
        let port_reg_names: HashSet<String> = m
            .ports
            .iter()
            .filter(|p| {
                p.direction == Direction::Out
                    && p.reg_info.as_ref().is_some_and(|ri| ri.legacy_port_reg)
            })
            .map(|p| p.name.name.clone())
            .collect();
        if port_reg_names.is_empty() {
            return;
        }

        // Collect internal register names (potential state variables)
        let internal_reg_names: HashSet<String> = m
            .body
            .iter()
            .filter_map(|item| {
                if let ModuleBodyItem::RegDecl(r) = item {
                    Some(r.name.name.clone())
                } else {
                    None
                }
            })
            .collect();

        // Collect registered output spans for warning locations.
        let port_reg_spans: HashMap<String, Span> = m
            .ports
            .iter()
            .filter(|p| {
                p.direction == Direction::Out
                    && p.reg_info.as_ref().is_some_and(|ri| ri.legacy_port_reg)
            })
            .map(|p| (p.name.name.clone(), p.span))
            .collect();

        // Scan seq blocks for state-dependent registered-output assignments.
        let mut warned: HashSet<String> = HashSet::new();
        for item in &m.body {
            if let ModuleBodyItem::RegBlock(rb) = item {
                for stmt in &rb.stmts {
                    self.find_state_dependent_port_reg_assigns(
                        stmt,
                        &port_reg_names,
                        &internal_reg_names,
                        &port_reg_spans,
                        &mut warned,
                        false,
                    );
                }
            }
        }
    }

    /// Recursively scan a seq statement for registered-output assignments inside
    /// state-dependent if/elsif chains.
    fn find_state_dependent_port_reg_assigns(
        &mut self,
        stmt: &Stmt,
        port_reg_names: &HashSet<String>,
        reg_names: &HashSet<String>,
        port_reg_spans: &HashMap<String, Span>,
        warned: &mut HashSet<String>,
        inside_state_if: bool,
    ) {
        match stmt {
            Stmt::IfElse(ie) => {
                // Check if this condition tests a register (state variable)
                let cond_tests_reg = Self::expr_references_any(&ie.cond, reg_names);
                let in_state = inside_state_if || cond_tests_reg;

                // Check assignments in then/else branches
                for s in &ie.then_stmts {
                    if in_state {
                        if let Stmt::Assign(ra) = s {
                            let target = Self::expr_root_name_tc(&ra.target);
                            if port_reg_names.contains(&target) && !warned.contains(&target) {
                                warned.insert(target.clone());
                                if let Some(&span) = port_reg_spans.get(&target) {
                                    self.warnings.push(CompileWarning {
                                        message: format!(
                                            "`{target}` is a deprecated `port reg` output assigned inside a state-dependent \
                                             branch — the implicit 1-cycle latency makes the output appear one cycle after \
                                             the state that drives it. Migrate to either `port {target}: out T` driven by \
                                             `comb` (same-cycle output) or `port {target}: out pipe_reg<T, N>` (explicit \
                                             N-cycle registered output)"
                                        ),
                                        span,
                                    });
                                }
                            }
                        }
                    }
                    self.find_state_dependent_port_reg_assigns(
                        s,
                        port_reg_names,
                        reg_names,
                        port_reg_spans,
                        warned,
                        in_state,
                    );
                }
                for s in &ie.else_stmts {
                    self.find_state_dependent_port_reg_assigns(
                        s,
                        port_reg_names,
                        reg_names,
                        port_reg_spans,
                        warned,
                        in_state,
                    );
                }
            }
            Stmt::Match(ms) => {
                let cond_tests_reg = Self::expr_references_any(&ms.scrutinee, reg_names);
                let in_state = inside_state_if || cond_tests_reg;
                for arm in &ms.arms {
                    for s in &arm.body {
                        self.find_state_dependent_port_reg_assigns(
                            s,
                            port_reg_names,
                            reg_names,
                            port_reg_spans,
                            warned,
                            in_state,
                        );
                    }
                }
            }
            Stmt::For(fl) => {
                for s in &fl.body {
                    self.find_state_dependent_port_reg_assigns(
                        s,
                        port_reg_names,
                        reg_names,
                        port_reg_spans,
                        warned,
                        inside_state_if,
                    );
                }
            }
            _ => {}
        }
    }

    /// Check if an expression references any name in the given set.
    fn expr_references_any(expr: &Expr, names: &HashSet<String>) -> bool {
        match &expr.kind {
            ExprKind::Ident(name) => names.contains(name.as_str()),
            ExprKind::Binary(_, l, r) => {
                Self::expr_references_any(l, names) || Self::expr_references_any(r, names)
            }
            ExprKind::Unary(_, inner) => Self::expr_references_any(inner, names),
            ExprKind::Index(base, idx) => {
                Self::expr_references_any(base, names) || Self::expr_references_any(idx, names)
            }
            ExprKind::MethodCall(base, _, _) => Self::expr_references_any(base, names),
            _ => false,
        }
    }

    /// Validate that every `reg ... guard <sig>` and `port reg ... guard <sig>`
    /// annotation references a signal that:
    ///  (a) exists in scope (module ports, regs, wires, or let bindings), and
    ///  (b) resolves to a Bool type.
    /// Reports `CompileError::general` with the offending identifier's span.
    pub(crate) fn check_guards(&mut self, m: &ModuleDecl) {
        // Build name → TypeExpr map for all in-scope signals
        let mut sig_types: HashMap<String, TypeExpr> = HashMap::new();
        for p in &m.ports {
            if p.bus_info.is_some() {
                continue;
            }
            sig_types.insert(p.name.name.clone(), p.ty.clone());
        }
        for item in &m.body {
            match item {
                ModuleBodyItem::RegDecl(r) => {
                    sig_types.insert(r.name.name.clone(), r.ty.clone());
                }
                ModuleBodyItem::WireDecl(w) => {
                    sig_types.insert(w.name.name.clone(), w.ty.clone());
                }
                ModuleBodyItem::LetBinding(l) => {
                    if let Some(ty) = &l.ty {
                        sig_types.insert(l.name.name.clone(), ty.clone());
                    }
                }
                _ => {}
            }
        }

        // Helper: validate a single guard annotation
        let check_one = |errors: &mut Vec<CompileError>, guard: &Ident, owner: &str| {
            match sig_types.get(&guard.name) {
                Some(TypeExpr::Bool) => {} // OK
                Some(other) => {
                    let ty_str = match other {
                        TypeExpr::UInt(_) => "UInt",
                        TypeExpr::SInt(_) => "SInt",
                        TypeExpr::Bit => "Bit",
                        TypeExpr::Clock(_) => "Clock",
                        TypeExpr::Reset(..) => "Reset",
                        TypeExpr::Vec(..) => "Vec",
                        TypeExpr::Named(n) => &n.name,
                        _ => "<other>",
                    };
                    errors.push(CompileError::general(
                        &format!(
                            "guard signal `{}` for `{}` must be Bool, found {}",
                            guard.name, owner, ty_str
                        ),
                        guard.span,
                    ));
                }
                None => errors.push(CompileError::general(
                    &format!(
                        "guard signal `{}` for `{}` not found in module scope",
                        guard.name, owner
                    ),
                    guard.span,
                )),
            }
        };

        for p in &m.ports {
            if let Some(ri) = &p.reg_info {
                if let Some(ref g) = ri.guard {
                    check_one(&mut self.errors, g, &p.name.name);
                }
            }
        }
        for item in &m.body {
            if let ModuleBodyItem::RegDecl(r) = item {
                if let Some(ref g) = r.guard {
                    check_one(&mut self.errors, g, &r.name.name);
                }
            }
        }
    }

    /// Validate that all registers with reset assigned in an `always on` block
    /// agree on reset signal name, sync/async kind, and polarity.
    pub(crate) fn check_always_block_reset_consistency(&mut self, rb: &RegBlock, m: &ModuleDecl) {
        // Collect assigned register root names
        let mut assigned = std::collections::BTreeSet::new();
        Self::collect_assigned_roots_tc(&rb.stmts, &mut assigned);

        // Gather reg declarations for assigned registers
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

        // Resolved reset info: (signal_name, kind, level)
        struct ResetProps {
            signal: String,
            kind: ResetKind,
            level: ResetLevel,
        }

        let mut first_reset: Option<ResetProps> = None;

        for name in &assigned {
            if name.is_empty() {
                continue;
            }
            let rd = match reg_decls.iter().find(|r| r.name.name == *name) {
                Some(rd) => rd,
                None => continue,
            };

            let (signal, kind, level) = match &rd.reset {
                RegReset::None => continue,
                RegReset::Explicit(sig, k, l, _) => (sig.name.clone(), *k, *l),
                RegReset::Inherit(sig, _) => {
                    // Look up port to resolve kind and level
                    if let Some(port) = m.ports.iter().find(|p| p.name.name == sig.name) {
                        if let TypeExpr::Reset(k, l) = &port.ty {
                            (sig.name.clone(), *k, *l)
                        } else {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "`{}` reset signal `{}` is not a Reset port",
                                    name, sig.name
                                ),
                                sig.span,
                            ));
                            continue;
                        }
                    } else {
                        self.errors.push(CompileError::general(
                            &format!(
                                "`{}` reset signal `{}` not found in module ports",
                                name, sig.name
                            ),
                            sig.span,
                        ));
                        continue;
                    }
                }
            };

            if let Some(ref first) = first_reset {
                if signal != first.signal {
                    self.errors.push(CompileError::general(
                        &format!(
                            "register `{}` uses reset signal `{}` but other registers in the same seq block use `{}`",
                            name, signal, first.signal
                        ),
                        rd.span,
                    ));
                }
                if kind != first.kind {
                    self.errors.push(CompileError::general(
                        &format!(
                            "register `{}` uses {} reset but other registers in the same seq block use {}",
                            name,
                            if kind == ResetKind::Async { "async" } else { "sync" },
                            if first.kind == ResetKind::Async { "async" } else { "sync" },
                        ),
                        rd.span,
                    ));
                }
                if level != first.level {
                    self.errors.push(CompileError::general(
                        &format!(
                            "register `{}` uses active-{} reset but other registers in the same seq block use active-{}",
                            name,
                            if level == ResetLevel::Low { "low" } else { "high" },
                            if first.level == ResetLevel::Low { "low" } else { "high" },
                        ),
                        rd.span,
                    ));
                }
            } else {
                first_reset = Some(ResetProps {
                    signal,
                    kind,
                    level,
                });
            }
        }
    }

    /// Collect root signal names from LHS assignments (typecheck version, no codegen dependency).
    fn collect_assigned_roots_tc(stmts: &[Stmt], out: &mut std::collections::BTreeSet<String>) {
        for stmt in stmts {
            match stmt {
                Stmt::Assign(a) => {
                    out.insert(Self::expr_root_name_tc(&a.target));
                }
                Stmt::IfElse(ie) => {
                    Self::collect_assigned_roots_tc(&ie.then_stmts, out);
                    Self::collect_assigned_roots_tc(&ie.else_stmts, out);
                }
                Stmt::Match(m) => {
                    for arm in &m.arms {
                        Self::collect_assigned_roots_tc(&arm.body, out);
                    }
                }
                Stmt::Log(_) => {}
                Stmt::For(f) => {
                    Self::collect_assigned_roots_tc(&f.body, out);
                }
                Stmt::Init(ib) => {
                    Self::collect_assigned_roots_tc(&ib.body, out);
                }
                Stmt::WaitUntil(_, _) => {}
                Stmt::DoUntil { body, .. } => {
                    Self::collect_assigned_roots_tc(body, out);
                }
            }
        }
    }

    fn expr_root_name_tc(expr: &Expr) -> String {
        match &expr.kind {
            ExprKind::Ident(n) => n.clone(),
            ExprKind::FieldAccess(base, _) => Self::expr_root_name_tc(base),
            ExprKind::Index(base, _)
            | ExprKind::BitSlice(base, _, _)
            | ExprKind::PartSelect(base, _, _, _) => Self::expr_root_name_tc(base),
            ExprKind::LatencyAt(inner, _) | ExprKind::SvaNext(_, inner) => {
                Self::expr_root_name_tc(inner)
            }
            _ => String::new(),
        }
    }

    /// Like expr_root_name_tc but returns the flattened name for single-level FieldAccess
    /// (e.g. `itcm.cmd_valid` → `"itcm_cmd_valid"`). Used for bus port driven tracking.
    fn expr_flat_name_tc(expr: &Expr) -> String {
        match &expr.kind {
            ExprKind::LatencyAt(inner, _) | ExprKind::SvaNext(_, inner) => {
                Self::expr_flat_name_tc(inner)
            }
            ExprKind::Ident(n) => n.clone(),
            ExprKind::FieldAccess(base, field) => {
                if let ExprKind::Ident(base_name) = &base.kind {
                    format!("{}_{}", base_name, field.name)
                // Indexed bus: m_axi[0].valid → m_axi_0_valid
                } else if let ExprKind::Index(arr, idx) = &base.kind {
                    if let (ExprKind::Ident(arr_name), ExprKind::Literal(LitKind::Dec(i))) =
                        (&arr.kind, &idx.kind)
                    {
                        format!("{}_{}_{}", arr_name, i, field.name)
                    } else {
                        Self::expr_root_name_tc(base)
                    }
                } else {
                    Self::expr_root_name_tc(base)
                }
            }
            ExprKind::Index(base, _)
            | ExprKind::BitSlice(base, _, _)
            | ExprKind::PartSelect(base, _, _, _) => Self::expr_flat_name_tc(base),
            _ => String::new(),
        }
    }

    /// Emit an error when the RHS is wider than the LHS register/port.
    /// Compute total bit width of a type, resolving structs via symbol table.
    fn type_total_width(&self, ty: &Ty) -> Option<u32> {
        match ty {
            Ty::UInt(w) | Ty::SInt(w) => Some(*w),
            Ty::Bool | Ty::Clock(_) | Ty::Reset(_, _) => Some(1),
            Ty::FP32 => Some(32),
            Ty::BF16 => Some(16),
            Ty::FP8E4M3 | Ty::FP8E5M2 => Some(8),
            Ty::FP4E2M1 => Some(4),
            Ty::FP6E2M3 | Ty::FP6E3M2 => Some(6),
            Ty::E8M0 | Ty::UE4M3 => Some(8),
            Ty::Enum(_, w) => Some(*w),
            Ty::Vec(inner, count) => self.type_total_width(inner).map(|w| w * count),
            Ty::ScaledVec(elem, n, scale) => Some(
                n.checked_mul(self.type_total_width(elem)?)?
                    .checked_add(self.type_total_width(scale)?)?,
            ),
            Ty::Struct(name) => {
                if let Some((crate::resolve::Symbol::Struct(info), _)) = self.global_symbol(name) {
                    let mut total = 0u32;
                    for (_, field_ty) in &info.fields {
                        let w = self.type_expr_width(field_ty)?;
                        total += w;
                    }
                    Some(total)
                } else {
                    None
                }
            }
            Ty::Bus(_) => None, // bus is not a single-width type
            Ty::Todo | Ty::Error => None,
        }
    }

    /// A `ScaledVec`'s element and scale must be types a block is actually
    /// defined over. Unchecked, `ScaledVec<UInt<8>, 4, E8M0>` type-checked
    /// clean and then emitted a 40-bit SV port against an 8-bit sim variable,
    /// because the two width paths disagreed about whether an integer element
    /// was legal. Rejecting it here removes the disagreement at the source.
    fn check_scaled_vec_members(&mut self, ty: &TypeExpr, span: Span) {
        let TypeExpr::ScaledVec(elem, n, scale) = ty else {
            return;
        };
        if !crate::fp_format::is_block_element(elem) {
            self.errors.push(CompileError::general(
                "`ScaledVec` element must be a block element format \
                 (`FP4E2M1`, `FP6E2M3`, `FP6E3M2`, `FP8E4M3`, `FP8E5M2`) — a \
                 shared scale has no meaning over wider or integer elements",
                span,
            ));
        }
        if !crate::fp_format::is_block_scale(scale) {
            self.errors.push(CompileError::general(
                "`ScaledVec` scale must be `E8M0` (OCP MX) or `UE4M3` (NVFP4). \
                 `FP8E4M3` is NOT a substitute for `UE4M3` — that one is \
                 signed and its NaN is sign-agnostic",
                span,
            ));
        }
        let empty: HashMap<String, Ty> = HashMap::new();
        if let Some(0) = self.eval_const_expr(n, &empty) {
            self.errors.push(CompileError::general(
                "`ScaledVec` block size N must be at least 1 — a block with no \
                 elements is just a bare scale",
                span,
            ));
        }
    }

    /// Compute bit width directly from a TypeExpr without needing &mut self.
    fn type_expr_width(&self, ty: &TypeExpr) -> Option<u32> {
        match ty {
            TypeExpr::UInt(w) | TypeExpr::SInt(w) => eval_type_width_expr(w),
            TypeExpr::Bool | TypeExpr::Bit | TypeExpr::Clock(_) | TypeExpr::Reset(_, _) => Some(1),
            TypeExpr::FP32 => Some(32),
            TypeExpr::BF16 => Some(16),
            TypeExpr::FP8E4M3 | TypeExpr::FP8E5M2 => Some(8),
            TypeExpr::FP4E2M1 => Some(4),
            TypeExpr::FP6E2M3 | TypeExpr::FP6E3M2 => Some(6),
            TypeExpr::E8M0 | TypeExpr::UE4M3 => Some(8),
            TypeExpr::Vec(inner, size) => {
                let iw = self.type_expr_width(inner)?;
                let n = eval_type_width_expr(size)?;
                Some(iw * n)
            }
            TypeExpr::ScaledVec(elem, size, scale) => {
                let n = eval_type_width_expr(size)?;
                crate::fp_format::scaled_vec_width(elem, n, scale)
            }
            TypeExpr::Named(ident) => {
                if let Some((crate::resolve::Symbol::Struct(info), _)) =
                    self.global_symbol(&ident.name)
                {
                    let mut total = 0u32;
                    for (_, field_ty) in &info.fields {
                        total += self.type_expr_width(field_ty)?;
                    }
                    Some(total)
                } else if let Some((crate::resolve::Symbol::Enum(info), _)) =
                    self.global_symbol(&ident.name)
                {
                    Some(enum_width(info.variants.len()))
                } else {
                    None
                }
            }
        }
    }

    /// Warn when a seq block contains a top-level `if reset_signal` branch that
    /// is dead code because the declaration-level `reset signal=>value` already
    /// generates an outer reset guard wrapping the entire seq body.
    pub(crate) fn check_redundant_reset_branch(&mut self, rb: &RegBlock, m: &ModuleDecl) {
        // Collect all reset signal names used by regs (decl or port reg) assigned in this block.
        let mut assigned = std::collections::BTreeSet::new();
        Self::collect_assigned_roots_tc(&rb.stmts, &mut assigned);

        let mut reset_signals: std::collections::HashSet<String> = std::collections::HashSet::new();

        for name in &assigned {
            // Check RegDecl
            for item in &m.body {
                if let ModuleBodyItem::RegDecl(r) = item {
                    if r.name.name != *name {
                        continue;
                    }
                    let sig = match &r.reset {
                        RegReset::Inherit(sig, _) | RegReset::Explicit(sig, _, _, _) => {
                            Some(sig.name.clone())
                        }
                        RegReset::None => None,
                    };
                    if let Some(s) = sig {
                        reset_signals.insert(s);
                    }
                }
            }
            // Check port reg
            for p in &m.ports {
                if p.name.name != *name {
                    continue;
                }
                if let Some(ri) = &p.reg_info {
                    let sig = match &ri.reset {
                        RegReset::Inherit(sig, _) | RegReset::Explicit(sig, _, _, _) => {
                            Some(sig.name.clone())
                        }
                        RegReset::None => None,
                    };
                    if let Some(s) = sig {
                        reset_signals.insert(s);
                    }
                }
            }
        }

        if reset_signals.is_empty() {
            return;
        }

        // Check top-level stmts for `if reset_signal { ... }` or `if ~reset_signal { ... }`
        for stmt in &rb.stmts {
            if let Stmt::IfElse(ie) = stmt {
                let tested = match &ie.cond.kind {
                    ExprKind::Ident(id) => Some(id.clone()),
                    ExprKind::Unary(crate::ast::UnaryOp::Not, inner) => {
                        if let ExprKind::Ident(id) = &inner.kind {
                            Some(id.clone())
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some(sig) = tested {
                    if reset_signals.contains(&sig) {
                        self.warnings.push(crate::diagnostics::CompileWarning {
                            message: format!(
                                "redundant reset branch: `if {}` in seq body is dead code — \
                                 the `reset {}=>...` declaration already generates an outer reset guard",
                                sig, sig
                            ),
                            span: ie.span,
                        });
                    }
                }
            }
        }
    }

    pub(crate) fn check_width_compatible(
        &mut self,
        lhs_ty: &Ty,
        rhs_ty: &Ty,
        name: &str,
        span: Span,
    ) {
        // Floating-point: no implicit conversion. The target and RHS must be the
        // exact same float type; a float can't be assigned to/from a non-float
        // either. (Errors and todo! propagate silently.)
        if (lhs_ty.is_float() || rhs_ty.is_float())
            && !matches!(lhs_ty, Ty::Error | Ty::Todo)
            && !matches!(rhs_ty, Ty::Error | Ty::Todo)
            && lhs_ty != rhs_ty
        {
            self.errors.push(CompileError::general(
                &format!(
                    "type mismatch: `{name}` is {} but RHS is {} (no implicit float conversion; use .to_fp32()/.to_bf16()/.to_uint<N>()/.to_sint<N>())",
                    lhs_ty.display(), rhs_ty.display()
                ),
                span,
            ));
            return;
        }
        match (lhs_ty, rhs_ty) {
            (Ty::UInt(lw), Ty::UInt(rw)) if rw > lw => {
                let hint = if *rw == lw + 1 {
                    " (arithmetic widening)"
                } else {
                    ""
                };
                self.errors.push(CompileError::general(
                    &format!(
                        "width mismatch: `{name}` is UInt<{lw}> but RHS is UInt<{rw}>{hint}; \
                         use `.trunc<{lw}>()` to truncate explicitly"
                    ),
                    span,
                ));
            }
            (Ty::SInt(lw), Ty::SInt(rw)) if rw > lw => {
                let hint = if *rw == lw + 1 {
                    " (arithmetic widening)"
                } else {
                    ""
                };
                self.errors.push(CompileError::general(
                    &format!(
                        "width mismatch: `{name}` is SInt<{lw}> but RHS is SInt<{rw}>{hint}; \
                         use `.trunc<{lw}>()` to truncate explicitly"
                    ),
                    span,
                ));
            }
            _ => {}
        }
    }

    /// Emit an error when an enum match is not exhaustive (no wildcard and missing variants).
    pub(crate) fn check_match_exhaustive(
        &mut self,
        scrutinee: &Expr,
        patterns: &[Pattern],
        span: Span,
        module_name: &str,
        local_types: &HashMap<String, Ty>,
    ) {
        // `_` (wildcard) must be the final arm, and may appear at most once.
        // Match arms resolve by priority (source order; `unique match` only
        // asserts mutual exclusivity), so `_` matches every remaining value and
        // any arm written after it is unreachable. A bare identifier arm
        // (`FOO =>`) is a constant comparison (lowered to `s == FOO`), not a
        // catch-all, so it is unrestricted. This applies to every match — enum
        // or integer/literal — so it runs before the enum-only logic below.
        // Both spellings of the wildcard (`Pattern::Wildcard` and the bare
        // identifier `_`) count, mirroring codegen's `default` lowering.
        let is_wildcard = |p: &Pattern| {
            matches!(p, Pattern::Wildcard) || matches!(p, Pattern::Ident(id) if id.name == "_")
        };
        let wildcard_idxs: Vec<usize> = patterns
            .iter()
            .enumerate()
            .filter(|(_, p)| is_wildcard(p))
            .map(|(i, _)| i)
            .collect();
        if wildcard_idxs.len() > 1 {
            self.errors.push(CompileError::general(
                "duplicate wildcard arm: a `match` may contain at most one `_`",
                span,
            ));
        } else if let Some(&first) = wildcard_idxs.first() {
            if first != patterns.len() - 1 {
                self.errors.push(CompileError::general(
                    "unreachable match arm: the wildcard `_` already matches every \
                     value — make `_` the last arm, or remove the arm(s) after it",
                    span,
                ));
            }
        }

        let scrutinee_ty = self.resolve_expr_type(scrutinee, module_name, local_types);
        let enum_name = match &scrutinee_ty {
            Ty::Enum(name, _) => name.clone(),
            _ => return, // only check enum matches
        };
        if patterns.iter().any(is_wildcard) {
            return; // wildcard covers everything
        }
        let covered: HashSet<String> = patterns
            .iter()
            .filter_map(|p| {
                if let Pattern::EnumVariant(_, variant) = p {
                    Some(variant.name.clone())
                } else {
                    None
                }
            })
            .collect();
        if let Some((Symbol::Enum(info), _)) = self.global_symbol(&enum_name).cloned() {
            let missing: Vec<String> = info
                .variants
                .iter()
                .filter(|v| !covered.contains(*v))
                .map(|v| format!("`{enum_name}::{v}`"))
                .collect();
            if !missing.is_empty() {
                self.errors.push(CompileError::general(
                    &format!(
                        "non-exhaustive match on `{enum_name}`: missing {}; \
                         add arms or a wildcard `_`",
                        missing.join(", ")
                    ),
                    span,
                ));
            }
        }
    }

    pub(crate) fn check_reg_stmt(
        &mut self,
        stmt: &Stmt,
        module_name: &str,
        local_types: &HashMap<String, Ty>,
        driven: &mut HashSet<String>,
    ) {
        let empty_regs: HashSet<String> = HashSet::new();
        self.check_stmt(
            stmt,
            module_name,
            local_types,
            driven,
            BlockKind::Seq,
            &empty_regs,
        );
    }

    /// Unified `Stmt` typecheck walker for both `comb` and `seq` (and seq's
    /// `init` sub-block) blocks. Phase 5b part 3: replaces the previously
    /// parallel `check_reg_stmt` and `check_comb_stmt` walkers. Behavior
    /// gated by `block_kind`:
    /// - `Comb`: rejects assignment targets that name a `reg`; tracks the
    ///   `driven` set with branch-aware merging across `if`/`else` so a
    ///   signal driven on one branch is not flagged as undriven on the
    ///   other; rejects `Init` / `WaitUntil` / `DoUntil` (defensive — the
    ///   parser already routes them to seq blocks only).
    /// - `Seq` / `PipelineStage`: drives the common width / shift / match
    ///   exhaustiveness / log / for-body / wait / do-until / init-block
    ///   checks. `WaitUntil` and `DoUntil` are not rejected by block-kind
    ///   here — that's `reject_wait_in_stmts`'s job at the block-level
    ///   call site (it has the context to allow them in pipeline stages
    ///   and reject them in plain seq).
    pub(crate) fn check_stmt(
        &mut self,
        stmt: &Stmt,
        module_name: &str,
        local_types: &HashMap<String, Ty>,
        driven: &mut HashSet<String>,
        block_kind: BlockKind,
        reg_names: &HashSet<String>,
    ) {
        let in_comb = block_kind == BlockKind::Comb;
        match stmt {
            Stmt::Assign(a) => {
                let name = Self::expr_root_name_tc(&a.target);
                let target_name = if name.is_empty() {
                    format!("{:?}", a.target.kind)
                } else {
                    name.clone()
                };
                // Comb-only: `reg` targets must be assigned in seq, not comb.
                if in_comb && reg_names.contains(&target_name) {
                    self.errors.push(CompileError::general(
                        &format!(
                            "`{}` is a reg — assign it with `<=` in a `seq` block, not `=` in a `comb` block",
                            target_name
                        ),
                        a.span,
                    ));
                }
                if !target_name.is_empty() {
                    driven.insert(target_name.clone());
                }
                let flat = Self::expr_flat_name_tc(&a.target);
                if flat != target_name {
                    driven.insert(flat.clone());
                }
                // Vec-of-bus indexed write with a non-literal index — e.g.
                // `chans[i].sig = ...` inside a `for i in 0..N` loop. The
                // root name alone ("chans") doesn't satisfy the per-copy
                // completeness check, and the index isn't a literal so
                // `expr_flat_name_tc` couldn't pin it to a specific copy.
                // Conservatively mark every copy's matching signal driven
                // (the scalar Vec port case has the same "any indexed
                // write covers the whole array" semantics).
                if let ExprKind::FieldAccess(base, field) = &a.target.kind {
                    if let ExprKind::Index(arr, idx) = &base.kind {
                        if let ExprKind::Ident(arr_name) = &arr.kind {
                            let is_literal = matches!(
                                &idx.kind,
                                ExprKind::Literal(LitKind::Dec(_))
                                    | ExprKind::Literal(LitKind::Hex(_))
                                    | ExprKind::Literal(LitKind::Bin(_))
                                    | ExprKind::Literal(LitKind::Sized(..))
                            );
                            if !is_literal {
                                if let Some(&n) = self.vec_of_bus_ports.get(arr_name) {
                                    for i in 0..n {
                                        driven.insert(format!("{}_{}_{}", arr_name, i, field.name));
                                    }
                                }
                            }
                        }
                    }
                }

                let is_indexed = !matches!(&a.target.kind, ExprKind::Ident(_));
                // Resolve the RHS with the assignment target as context.  In
                // particular, `onehot(index)` is width-polymorphic: its
                // result width is the destination width, while the index is
                // still resolved and checked normally.
                let lhs_context = if in_comb {
                    if is_indexed {
                        let t = self.resolve_expr_type(&a.target, module_name, local_types);
                        (t != Ty::Error).then_some(t)
                    } else {
                        local_types.get(&target_name).cloned()
                    }
                } else {
                    let t = self.resolve_expr_type(&a.target, module_name, local_types);
                    if t != Ty::Error && local_types.contains_key(&target_name) {
                        Some(t)
                    } else {
                        None
                    }
                };
                let rhs_ty = self.resolve_expr_type_in_context(
                    &a.value,
                    module_name,
                    local_types,
                    lhs_context.as_ref(),
                );
                self.check_pipelined_call_binding(a, in_comb);
                // LHS-type lookup: comb uses local_types directly so missing
                // entries silently skip the width check (matches historical
                // behavior); seq uses resolve_expr_type to handle Index /
                // BitSlice correctly.
                let lhs_ty: Option<Ty> = if in_comb {
                    if is_indexed {
                        None
                    } else {
                        // #1074 case 3: resolve the bare-identifier target so a
                        // genuinely-undeclared name (`ww = din;`) is reported,
                        // mirroring the seq path below. Before this, a comb LHS
                        // name absent from `local_types` silently skipped
                        // resolution, so `arch check` passed and codegen emitted
                        // `assign ww = ...;` referencing a 1-bit implicit net.
                        // `resolve_expr_type` only pushes `undefined name` for a
                        // name that is neither in `local_types` nor resolvable in
                        // the construct's symbol scope (ports/regs/lets/wires,
                        // #748); a legal wire or output-port target resolves
                        // cleanly. The width type still comes from `local_types`
                        // (a scope-resolvable-but-untyped name yields the
                        // `Ty::Error` poison, so the width check stays skipped
                        // exactly as before for those).
                        let _ = self.resolve_expr_type(&a.target, module_name, local_types);
                        local_types.get(&target_name).cloned()
                    }
                } else {
                    let t = self.resolve_expr_type(&a.target, module_name, local_types);
                    if t != Ty::Error && local_types.contains_key(&target_name) {
                        Some(t)
                    } else {
                        None
                    }
                };
                if let Some(lhs_ty) = lhs_ty {
                    self.check_width_compatible(&lhs_ty, &rhs_ty, &target_name, a.span);
                    if let (Some(lw), Some(rw)) = (lhs_ty.width(), rhs_ty.width()) {
                        if !expr_is_shift(&a.value) {
                            self.check_shift_demand(&a.value, lw);
                        }
                        if lw > rw && expr_is_shift(&a.value) {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "shift result is UInt<{rw}> but target `{target_name}` is UInt<{lw}>; \
                                     shifts do not widen. \
                                     To capture overflow, widen the operand first: `.zext<{lw}>() << n`"
                                ),
                                a.span,
                            ));
                        }
                    }
                }
            }
            Stmt::IfElse(ie) => {
                let _cond_ty = self.resolve_expr_type(&ie.cond, module_name, local_types);
                if in_comb {
                    // Branch-aware driven tracking: each branch sees a clone
                    // of driven; signals assigned in mutually-exclusive
                    // branches are not multi-driven. Merge after.
                    let mut then_driven = driven.clone();
                    for s in &ie.then_stmts {
                        self.check_stmt(
                            s,
                            module_name,
                            local_types,
                            &mut then_driven,
                            block_kind,
                            reg_names,
                        );
                    }
                    let mut else_driven = driven.clone();
                    for s in &ie.else_stmts {
                        self.check_stmt(
                            s,
                            module_name,
                            local_types,
                            &mut else_driven,
                            block_kind,
                            reg_names,
                        );
                    }
                    for nm in then_driven.iter().chain(else_driven.iter()) {
                        driven.insert(nm.clone());
                    }
                } else {
                    for s in &ie.then_stmts {
                        self.check_stmt(s, module_name, local_types, driven, block_kind, reg_names);
                    }
                    for s in &ie.else_stmts {
                        self.check_stmt(s, module_name, local_types, driven, block_kind, reg_names);
                    }
                }
            }
            Stmt::Match(m) => {
                let patterns: Vec<Pattern> = m.arms.iter().map(|a| a.pattern.clone()).collect();
                self.check_match_exhaustive(
                    &m.scrutinee,
                    &patterns,
                    m.span,
                    module_name,
                    local_types,
                );
                for arm in &m.arms {
                    for s in &arm.body {
                        self.check_stmt(s, module_name, local_types, driven, block_kind, reg_names);
                    }
                }
            }
            Stmt::Log(l) => {
                for arg in &l.args {
                    self.resolve_expr_type(arg, module_name, local_types);
                }
            }
            Stmt::For(f) => {
                // The loop iterator is a binding visible only inside the body.
                // It is inserted as `Ty::Error` deliberately: that is the type
                // it effectively had before undefined-name checking existed, so
                // width/latency checks on iterator-derived expressions keep
                // their previous behaviour and only name *resolution* changes.
                // Giving iterators a real integer type is a separate change.
                let mut body_types = local_types.clone();
                body_types.insert(f.var.name.clone(), Ty::Error);
                self.for_iters.push(f.var.name.clone());
                for s in &f.body {
                    self.check_stmt(s, module_name, &body_types, driven, block_kind, reg_names);
                }
                self.for_iters.pop();
            }
            Stmt::Init(ib) => {
                if in_comb {
                    self.errors.push(CompileError::general(
                        "`init on rst.asserted` is only valid inside a `seq` block, not `comb`",
                        ib.span,
                    ));
                    return;
                }
                let valid_reset = self
                    .source
                    .items
                    .iter()
                    .find_map(|item| {
                        if let Item::Module(m) = item {
                            if m.name.name == module_name {
                                return Some(m.ports.iter().any(|p| {
                                    p.name.name == ib.reset_signal.name
                                        && matches!(&p.ty, TypeExpr::Reset(_, _))
                                }));
                            }
                        }
                        None
                    })
                    .unwrap_or(false);
                if !valid_reset {
                    self.errors.push(CompileError::general(
                        &format!(
                            "`init on {}.asserted`: `{}` is not a Reset port in module `{}`",
                            ib.reset_signal.name, ib.reset_signal.name, module_name
                        ),
                        ib.reset_signal.span,
                    ));
                }
                for s in &ib.body {
                    self.check_stmt(s, module_name, local_types, driven, block_kind, reg_names);
                }
            }
            Stmt::WaitUntil(expr, span) => {
                if in_comb {
                    self.errors.push(CompileError::general(
                        "`wait until` is only valid inside a pipeline stage `seq` block, not `comb`",
                        *span,
                    ));
                    return;
                }
                let ty = self.resolve_expr_type(expr, module_name, local_types);
                if ty != Ty::Bool && ty != Ty::Error {
                    self.errors.push(CompileError::general(
                        &format!("wait until condition must be Bool, found {:?}", ty),
                        *span,
                    ));
                }
            }
            Stmt::DoUntil { body, cond, span } => {
                if in_comb {
                    self.errors.push(CompileError::general(
                        "`do..until` is only valid inside a pipeline stage `seq` block, not `comb`",
                        *span,
                    ));
                    return;
                }
                for s in body {
                    self.check_stmt(s, module_name, local_types, driven, block_kind, reg_names);
                }
                let ty = self.resolve_expr_type(cond, module_name, local_types);
                if ty != Ty::Bool && ty != Ty::Error {
                    self.errors.push(CompileError::general(
                        &format!("do-until condition must be Bool, found {:?}", ty),
                        *span,
                    ));
                }
            }
        }
    }

    /// Reject `wait until` / `do..until` in non-pipeline seq blocks.
    /// Reject `target <= expr;` (bare-ident LHS) inside a `for` loop in
    /// a seq block. Each iteration evaluates the RHS using the same
    /// pre-block value of every signal, then the last iteration's
    /// non-blocking schedule wins — so the loop never has the
    /// cumulative effect users expect (see also the SV antipattern
    /// `sum <= sum + data[i];` inside `for`).
    ///
    /// Indexed targets (`vec[i] <= ...`) write a different element
    /// each iteration and stay allowed — that's the canonical shift
    /// register pattern. Same for field-access targets like
    /// `bus.data <= ...` where the LHS varies per iteration.
    ///
    /// Recurses into nested `if/elsif/else`, `match`, and nested `for`
    /// (where the rule still applies). The `in_for` flag activates the
    /// rejection only when we're inside at least one for-loop.
    fn reject_bare_assign_in_for(stmt: &Stmt, in_for: bool, errors: &mut Vec<CompileError>) {
        match stmt {
            Stmt::Assign(a) => {
                if in_for && matches!(&a.target.kind, ExprKind::Ident(_)) {
                    errors.push(CompileError::general(
                        "non-blocking assignment `<=` to a bare identifier inside a `for` loop in seq has no cumulative effect — every iteration reads the same pre-block value of the target and only the last iteration's update commits. Compute the value combinationally in a `comb` block (which uses blocking `=` and accumulates correctly), then register it once with `<=` in seq. Indexed targets like `vec[i] <= ...` are fine because each iteration writes a different element.",
                        a.span,
                    ));
                }
            }
            Stmt::IfElse(ie) => {
                for s in &ie.then_stmts {
                    Self::reject_bare_assign_in_for(s, in_for, errors);
                }
                for s in &ie.else_stmts {
                    Self::reject_bare_assign_in_for(s, in_for, errors);
                }
            }
            Stmt::For(f) => {
                for s in &f.body {
                    Self::reject_bare_assign_in_for(s, true, errors);
                }
            }
            Stmt::Match(m) => {
                for arm in &m.arms {
                    for s in &arm.body {
                        Self::reject_bare_assign_in_for(s, in_for, errors);
                    }
                }
            }
            Stmt::Init(ib) => {
                for s in &ib.body {
                    Self::reject_bare_assign_in_for(s, in_for, errors);
                }
            }
            Stmt::DoUntil { body, .. } => {
                for s in body {
                    Self::reject_bare_assign_in_for(s, in_for, errors);
                }
            }
            _ => {}
        }
    }

    fn reject_wait_in_stmts(stmts: &[Stmt], errors: &mut Vec<CompileError>) {
        for stmt in stmts {
            match stmt {
                Stmt::WaitUntil(_, span) => {
                    errors.push(CompileError::general(
                        "`wait until` is only valid inside pipeline stage `seq` blocks",
                        *span,
                    ));
                }
                Stmt::DoUntil { span, .. } => {
                    errors.push(CompileError::general(
                        "`do..until` is only valid inside pipeline stage `seq` blocks",
                        *span,
                    ));
                }
                Stmt::IfElse(ie) => {
                    Self::reject_wait_in_stmts(&ie.then_stmts, errors);
                    Self::reject_wait_in_stmts(&ie.else_stmts, errors);
                }
                Stmt::For(f) => {
                    Self::reject_wait_in_stmts(&f.body, errors);
                }
                _ => {}
            }
        }
    }

    pub(crate) fn check_comb_stmt(
        &mut self,
        stmt: &Stmt,
        module_name: &str,
        local_types: &HashMap<String, Ty>,
        driven: &mut HashSet<String>,
        reg_names: &HashSet<String>,
    ) {
        self.check_stmt(
            stmt,
            module_name,
            local_types,
            driven,
            BlockKind::Comb,
            reg_names,
        );
    }

    /// Check for latches: signals assigned on some but not all paths in a comb block.
    /// Returns (all_assigned, fully_assigned) for the statement list.
    fn comb_latch_targets(
        stmts: &[Stmt],
        symbols: &crate::resolve::SymbolTable,
    ) -> (HashSet<String>, HashSet<String>) {
        let mut all = HashSet::new();
        let mut full = HashSet::new();

        for stmt in stmts {
            match stmt {
                Stmt::Assign(a) => {
                    let name = Self::expr_flat_name_tc(&a.target);
                    if !name.is_empty() {
                        all.insert(name.clone());
                        full.insert(name);
                    }
                }
                Stmt::IfElse(ie) => {
                    let (then_all, then_full) = Self::comb_latch_targets(&ie.then_stmts, symbols);
                    let (else_all, else_full) = Self::comb_latch_targets(&ie.else_stmts, symbols);
                    all.extend(then_all);
                    all.extend(else_all);
                    // Const-true cond (e.g. desugared `port.ch.no_send()` /
                    // `.send(x)` wrappers): the then-branch is unconditional,
                    // promote its assigns to full regardless of an empty else.
                    let cond_is_true = matches!(&ie.cond.kind,
                        ExprKind::Literal(LitKind::Sized(_, n)) if *n != 0)
                        || matches!(&ie.cond.kind, ExprKind::Literal(LitKind::Dec(n)) if *n != 0);
                    if cond_is_true {
                        for name in &then_full {
                            full.insert(name.clone());
                        }
                    } else {
                        // A signal is fully assigned through an if/else only if
                        // assigned on BOTH branches.  No else = empty else_full.
                        for name in then_full.intersection(&else_full) {
                            full.insert(name.clone());
                        }
                    }
                }
                Stmt::Match(m) => {
                    let has_wildcard = m
                        .arms
                        .iter()
                        .any(|a| matches!(a.pattern, Pattern::Wildcard));
                    let arm_results: Vec<(HashSet<String>, HashSet<String>)> = m
                        .arms
                        .iter()
                        .map(|arm| {
                            // Comb match arm bodies are Vec<Stmt> — extract assign targets.
                            let mut arm_all = HashSet::new();
                            let mut arm_full = HashSet::new();
                            for s in &arm.body {
                                if let Stmt::Assign(a) = s {
                                    let name = Self::expr_flat_name_tc(&a.target);
                                    if !name.is_empty() {
                                        arm_all.insert(name.clone());
                                        arm_full.insert(name);
                                    }
                                }
                            }
                            (arm_all, arm_full)
                        })
                        .collect();
                    for (arm_all, _) in &arm_results {
                        all.extend(arm_all.iter().cloned());
                    }
                    // Check if match is exhaustive: wildcard, unique, or all enum variants covered
                    let mut is_exhaustive = has_wildcard || m.unique;
                    if !is_exhaustive {
                        // Check if all arms are EnumVariant patterns covering every variant
                        let covered: HashSet<String> = m
                            .arms
                            .iter()
                            .filter_map(|a| {
                                if let Pattern::EnumVariant(_, v) = &a.pattern {
                                    Some(v.name.clone())
                                } else {
                                    None
                                }
                            })
                            .collect();
                        // Find the enum name from the first EnumVariant pattern
                        if let Some(enum_name) = m.arms.iter().find_map(|a| {
                            if let Pattern::EnumVariant(e, _) = &a.pattern {
                                Some(e.name.clone())
                            } else {
                                None
                            }
                        }) {
                            if let Some((Symbol::Enum(info), _)) = symbols.globals.get(&enum_name) {
                                is_exhaustive = info.variants.iter().all(|v| covered.contains(v));
                            }
                        }
                    }
                    if is_exhaustive {
                        if let Some(first_full) = arm_results.first().map(|(_, f)| f.clone()) {
                            let intersection: HashSet<String> =
                                arm_results.iter().fold(first_full, |acc, (_, f)| {
                                    acc.intersection(f).cloned().collect()
                                });
                            full.extend(intersection);
                        }
                    }
                }
                Stmt::For(f) => {
                    // Comb for-loop body is Vec<Stmt> — treat assigns as fully driven.
                    for s in &f.body {
                        if let Stmt::Assign(a) = s {
                            let name = Self::expr_flat_name_tc(&a.target);
                            if !name.is_empty() {
                                all.insert(name.clone());
                                full.insert(name);
                            }
                        }
                    }
                }
                Stmt::Init(_) | Stmt::WaitUntil(..) | Stmt::DoUntil { .. } => {
                    unreachable!("seq-only Stmt variant inside comb-context walker")
                }
                Stmt::Log(_) => {}
            }
        }
        (all, full)
    }

    /// Check a comb block for latch-inducing patterns and emit warnings.
    pub(crate) fn check_comb_latch(&mut self, stmts: &[Stmt], span: Span) {
        let (all_assigned, fully_assigned) = Self::comb_latch_targets(stmts, self.symbols);
        for name in &all_assigned {
            if !fully_assigned.contains(name) {
                self.errors.push(CompileError::general(
                    &format!(
                        "signal `{}` is not assigned on all control paths in comb block \
                         (infers a latch); add an `else` branch or a default assignment",
                        name
                    ),
                    span,
                ));
            }
        }
    }

    fn resolve_type_expr(
        &mut self,
        ty: &TypeExpr,
        _module_name: &str,
        local_types: &HashMap<String, Ty>,
    ) -> Ty {
        match ty {
            TypeExpr::UInt(width_expr) => {
                self.check_hidden_package_expr(width_expr);
                if let Some(w) = self.eval_const_expr(width_expr, local_types) {
                    Ty::UInt(w as u32)
                } else {
                    Ty::Error
                }
            }
            TypeExpr::SInt(width_expr) => {
                self.check_hidden_package_expr(width_expr);
                if let Some(w) = self.eval_const_expr(width_expr, local_types) {
                    Ty::SInt(w as u32)
                } else {
                    Ty::Error
                }
            }
            TypeExpr::Bool => Ty::Bool,
            TypeExpr::Bit => Ty::UInt(1),
            TypeExpr::FP32 => Ty::FP32,
            TypeExpr::BF16 => Ty::BF16,
            TypeExpr::FP8E4M3 => Ty::FP8E4M3,
            TypeExpr::FP8E5M2 => Ty::FP8E5M2,
            TypeExpr::FP4E2M1 => Ty::FP4E2M1,
            TypeExpr::FP6E2M3 => Ty::FP6E2M3,
            TypeExpr::FP6E3M2 => Ty::FP6E3M2,
            TypeExpr::E8M0 => Ty::E8M0,
            TypeExpr::UE4M3 => Ty::UE4M3,
            TypeExpr::Clock(domain) => {
                if self.package_member_hidden(&domain.name) {
                    self.errors
                        .push(CompileError::undefined(&domain.name, domain.span));
                    Ty::Error
                } else {
                    Ty::Clock(domain.name.clone())
                }
            }
            TypeExpr::Reset(kind, level) => Ty::Reset(*kind, *level),
            TypeExpr::Vec(inner, size_expr) => {
                let inner_ty = self.resolve_type_expr(inner, _module_name, local_types);
                self.check_hidden_package_expr(size_expr);
                if let Some(n) = self.eval_const_expr(size_expr, local_types) {
                    Ty::Vec(Box::new(inner_ty), n as u32)
                } else {
                    Ty::Error
                }
            }
            TypeExpr::ScaledVec(elem, size_expr, scale) => {
                let elem_ty = self.resolve_type_expr(elem, _module_name, local_types);
                let scale_ty = self.resolve_type_expr(scale, _module_name, local_types);
                self.check_hidden_package_expr(size_expr);
                match self.eval_const_expr(size_expr, local_types) {
                    Some(n) => Ty::ScaledVec(Box::new(elem_ty), n as u32, Box::new(scale_ty)),
                    None => Ty::Error,
                }
            }
            TypeExpr::Named(ident) => {
                if let Some((sym, _)) = self.global_symbol(&ident.name) {
                    match sym {
                        crate::resolve::Symbol::Struct(_) => Ty::Struct(ident.name.clone()),
                        crate::resolve::Symbol::Enum(info) => {
                            let bits = enum_width(info.variants.len());
                            Ty::Enum(ident.name.clone(), bits)
                        }
                        // Bus types are permitted as wire/reg types — direction
                        // metadata is only meaningful on ports; in a wire
                        // context the bus is just a named bundle of fields.
                        // Each field becomes a flat signal at codegen.
                        crate::resolve::Symbol::Bus(_) => Ty::Bus(ident.name.clone()),
                        _ => {
                            self.errors.push(CompileError::type_mismatch(
                                "type",
                                &ident.name,
                                ident.span,
                            ));
                            Ty::Error
                        }
                    }
                } else {
                    self.errors
                        .push(CompileError::undefined(&ident.name, ident.span));
                    Ty::Error
                }
            }
        }
    }

    /// The cycle offset an expression's value materializes at, per the
    /// `LatencyAt`/`PipelinedCall` machinery (`doc/proposal_pipelined_operators.md`
    /// §2). `0` for any expression not explicitly annotated — i.e. a plain
    /// signal read or a comb result. Used by [`Self::check_operand_latency_alignment`]
    /// to reject mixed-latency combinations without auto-alignment (v1: no
    /// auto-inserted delay lines — see the proposal's "Mixed-latency
    /// expressions" decision).
    fn expr_latency_tc(expr: &Expr) -> u32 {
        match &expr.kind {
            ExprKind::PipelinedCall(_, _, n) => *n,
            // `scaled_quantize<Fmt, pipelined, N>` carries latency N; the
            // bare comb form adds no pipeline stages (arch#955).
            ExprKind::ScaledQuantize(_, _, _, _, stages) => stages.unwrap_or(0),
            ExprKind::LatencyAt(_, n) => *n,
            _ => 0,
        }
    }

    /// Returns whether an expression contains a latency-bearing operator call
    /// below its root. Pipelined calls currently lower to a single register
    /// cascade at their binding site, so composing one inside another call
    /// would silently turn the inner result into a combinational expression
    /// during lowering. Reject the composition until the IR can represent
    /// the required intermediate pipeline and latency.
    fn expr_contains_pipelined_call(expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::PipelinedCall(_, _, _) => true,
            // Not a pipelined call; recurse into the value being quantized.
            ExprKind::ScaledQuantize(v, _, _, _, _) => Self::expr_contains_pipelined_call(v),
            ExprKind::Binary(_, a, b) => {
                Self::expr_contains_pipelined_call(a) || Self::expr_contains_pipelined_call(b)
            }
            ExprKind::Unary(_, e)
            | ExprKind::Cast(e, _)
            | ExprKind::LatencyAt(e, _)
            | ExprKind::SvaNext(_, e)
            | ExprKind::Signed(e)
            | ExprKind::Unsigned(e)
            | ExprKind::Clog2(e)
            | ExprKind::Onehot(e)
            | ExprKind::Repeat(e, _) => Self::expr_contains_pipelined_call(e),
            ExprKind::FieldAccess(e, _) => Self::expr_contains_pipelined_call(e),
            ExprKind::MethodCall(recv, _, args) => {
                Self::expr_contains_pipelined_call(recv)
                    || args.iter().any(Self::expr_contains_pipelined_call)
            }
            ExprKind::Index(base, idx) => {
                Self::expr_contains_pipelined_call(base) || Self::expr_contains_pipelined_call(idx)
            }
            ExprKind::BitSlice(base, hi, lo) | ExprKind::PartSelect(base, hi, lo, _) => {
                Self::expr_contains_pipelined_call(base)
                    || Self::expr_contains_pipelined_call(hi)
                    || Self::expr_contains_pipelined_call(lo)
            }
            ExprKind::StructLiteral(_, fields) => fields
                .iter()
                .any(|f| Self::expr_contains_pipelined_call(&f.value)),
            ExprKind::Match(scrut, arms) => {
                Self::expr_contains_pipelined_call(scrut)
                    || arms
                        .iter()
                        .any(|arm| arm.body.iter().any(Self::stmt_contains_pipelined_call))
            }
            ExprKind::ExprMatch(scrut, arms) => {
                Self::expr_contains_pipelined_call(scrut)
                    || arms
                        .iter()
                        .any(|arm| Self::expr_contains_pipelined_call(&arm.value))
            }
            ExprKind::Concat(xs) | ExprKind::FunctionCall(_, xs) => {
                xs.iter().any(Self::expr_contains_pipelined_call)
            }
            ExprKind::Inside(e, members) => {
                Self::expr_contains_pipelined_call(e)
                    || members.iter().any(|member| match member {
                        InsideMember::Single(v) => Self::expr_contains_pipelined_call(v),
                        InsideMember::Range(lo, hi) => {
                            Self::expr_contains_pipelined_call(lo)
                                || Self::expr_contains_pipelined_call(hi)
                        }
                    })
            }
            ExprKind::Ternary(c, t, e) => {
                Self::expr_contains_pipelined_call(c)
                    || Self::expr_contains_pipelined_call(t)
                    || Self::expr_contains_pipelined_call(e)
            }
            ExprKind::Literal(_)
            | ExprKind::Ident(_)
            | ExprKind::SynthIdent(_, _)
            | ExprKind::EnumVariant(_, _)
            | ExprKind::Todo
            | ExprKind::Bool(_) => false,
        }
    }

    fn stmt_contains_pipelined_call(stmt: &Stmt) -> bool {
        match stmt {
            Stmt::Assign(a) => Self::expr_contains_pipelined_call(&a.value),
            Stmt::IfElse(ie) => {
                Self::expr_contains_pipelined_call(&ie.cond)
                    || ie.then_stmts.iter().any(Self::stmt_contains_pipelined_call)
                    || ie.else_stmts.iter().any(Self::stmt_contains_pipelined_call)
            }
            Stmt::Match(m) => {
                Self::expr_contains_pipelined_call(&m.scrutinee)
                    || m.arms
                        .iter()
                        .any(|arm| arm.body.iter().any(Self::stmt_contains_pipelined_call))
            }
            Stmt::Log(l) => l.args.iter().any(Self::expr_contains_pipelined_call),
            Stmt::For(f) => f.body.iter().any(Self::stmt_contains_pipelined_call),
            Stmt::Init(i) => i.body.iter().any(Self::stmt_contains_pipelined_call),
            Stmt::WaitUntil(e, _) => Self::expr_contains_pipelined_call(e),
            Stmt::DoUntil { body, cond, .. } => {
                body.iter().any(Self::stmt_contains_pipelined_call)
                    || Self::expr_contains_pipelined_call(cond)
            }
        }
    }

    /// Rejects combining operands materializing at different cycle offsets
    /// in a single expression (e.g. `acc@6 + x` where `x` is latency-0),
    /// per the proposal's "no auto-alignment in v1" rule. Reports the
    /// *first* mismatching pair found, phrased like the proposal's
    /// `fadd(acc@6, x)` example: "operands at cycle 6 and cycle 0".
    fn check_operand_latency_alignment(&mut self, operands: &[&Expr], span: Span) {
        let mut first: Option<(u32, Span)> = None;
        for op in operands {
            let lat = Self::expr_latency_tc(op);
            match &first {
                None => first = Some((lat, op.span)),
                Some((f, _)) if *f != lat => {
                    self.errors.push(CompileError::general(
                        &format!("operands at cycle {} and cycle {}", f, lat),
                        span,
                    ));
                    return;
                }
                _ => {}
            }
        }
    }

    /// Typecheck resolution for `Name<pipelined, N>(args...)` —
    /// `doc/proposal_pipelined_operators.md` §2. Reuses the same operand
    /// type-profile detection each registry operator's bare comb form
    /// already uses (currently only `fma`), resolves `(operator, profile, N)`
    /// against `pipelined_ops::lookup`, and returns the operator's normal
    /// result type. The call's own latency (`N`) is not carried in `Ty` —
    /// callers recover it structurally via [`Self::expr_latency_tc`], which
    /// treats a `PipelinedCall` node itself as materializing at cycle `N`.
    fn resolve_pipelined_call_type(
        &mut self,
        name: &str,
        call_args: &[Expr],
        stages: u32,
        span: Span,
        module_name: &str,
        local_types: &HashMap<String, Ty>,
    ) -> Ty {
        if name == "scaled_dot" {
            // `scaled_dot<pipelined, N>(a, b) -> FP32` (arch#955): same operand
            // rule as the comb form (two matching ScaledVec blocks), plus the
            // staged datapath's fixed latency and E8M0-scale-only support.
            if call_args.len() != 2 {
                self.errors.push(CompileError::general(
                    "`scaled_dot<pipelined, N>(a, b)` takes exactly 2 arguments (two blocks)",
                    span,
                ));
                return Ty::Error;
            }
            let at = self.resolve_expr_type(&call_args[0], module_name, local_types);
            let bt = self.resolve_expr_type(&call_args[1], module_name, local_types);
            if matches!(at, Ty::Todo | Ty::Error) || matches!(bt, Ty::Todo | Ty::Error) {
                return Ty::Error;
            }
            let (Ty::ScaledVec(_, an, ascale), Ty::ScaledVec(..)) = (&at, &bt) else {
                self.errors.push(CompileError::general(
                    &format!(
                        "`scaled_dot<pipelined, N>` requires `ScaledVec` operands, got {} and {}",
                        at.display(),
                        bt.display()
                    ),
                    span,
                ));
                return Ty::Error;
            };
            if at != bt {
                self.errors.push(CompileError::general(
                    &format!(
                        "`scaled_dot<pipelined, N>` requires matching block types: {} vs {}",
                        at.display(),
                        bt.display()
                    ),
                    span,
                ));
                return Ty::Error;
            }
            if **ascale != Ty::E8M0 {
                self.errors.push(CompileError::general(
                    "`scaled_dot<pipelined, N>` is implemented for E8M0 block scales only \
                     today (arch#955)",
                    span,
                ));
                return Ty::Error;
            }
            // The coarse per-level staging pipelines the `f32_add` reduction
            // tree one level per stage. Formerly this was latency-uniform only
            // for power-of-two block sizes — a non-power-of-two count carries
            // an odd element across levels. The emitter now inserts
            // delay-balancing pass-through registers on carried paths (registers
            // delay, they do not add — unlike zero-padding, which would flip
            // `-0.0` to `+0.0`), so every element crosses the same number of
            // stages. See `fp_block::sv_staged_dot` and issue #980.
            let want = crate::fp_block::staged_dot_binding_latency(*an);
            if stages != want {
                self.errors.push(CompileError::general(
                    &format!(
                        "`scaled_dot<pipelined, {stages}>` has a fixed latency of {want} for this \
                         block size (one product stage + {} reduction levels + a scale stage + \
                         the output register); write `pipelined, {want}`.",
                        want - 3
                    ),
                    span,
                ));
                return Ty::Error;
            }
            let arg_refs: Vec<&Expr> = call_args.iter().collect();
            self.check_operand_latency_alignment(&arg_refs, span);
            return Ty::FP32;
        }
        if name != "fma" {
            self.errors.push(CompileError::general(
                &format!(
                    "`{name}<pipelined, {stages}>(...)` — `{name}` is not a registry-backed \
                     pipelined operator; only `fma` is registered today (run `arch ops` to list all)"
                ),
                span,
            ));
            return Ty::Error;
        }
        // Same arity/type-profile rule as bare `fma(a, b, c)` (see the
        // `FunctionCall` arm below) — three same-float-type operands.
        if call_args.len() != 3 {
            self.errors.push(CompileError::general(
                &format!(
                    "`fma<pipelined, {stages}>(a, b, c)` takes 3 arguments, got {}",
                    call_args.len()
                ),
                span,
            ));
            return Ty::Error;
        }
        let arg_tys: Vec<Ty> = call_args
            .iter()
            .map(|a| self.resolve_expr_type(a, module_name, local_types))
            .collect();
        if arg_tys.iter().any(|t| *t == Ty::Error) {
            return Ty::Error;
        }
        if call_args.iter().any(Self::expr_contains_pipelined_call) {
            self.errors.push(CompileError::general(
                "nested pipelined calls are not supported; bind the inner result to a pipe_reg tap before consuming it",
                span,
            ));
            return Ty::Error;
        }
        let ta = &arg_tys[0];
        if !ta.is_float() || arg_tys[1] != *ta || arg_tys[2] != *ta {
            self.errors.push(CompileError::general(
                &format!(
                    "`fma<pipelined, {stages}>` requires three operands of the same float type, got {}, {}, {}",
                    arg_tys[0].display(), arg_tys[1].display(), arg_tys[2].display()
                ),
                span,
            ));
            return Ty::Error;
        }
        // The pipelined call's own inputs are combinational (cycle-0) reads
        // — no auto-alignment, so mixed-latency operands are rejected here
        // the same way they are for any other multi-operand call.
        let arg_refs: Vec<&Expr> = call_args.iter().collect();
        self.check_operand_latency_alignment(&arg_refs, span);

        let profile = match ta {
            Ty::FP32 => "FP32",
            Ty::BF16 => "BF16",
            // No fp8 registry rows exist (single-cycle fp8 fma closes timing
            // comfortably — see tests/fp_v1/synth/nangate45); route through
            // the registry lookup so the user gets the enumerated-miss error
            // instead of a panic.
            Ty::FP8E4M3 => "FP8E4M3",
            Ty::FP8E5M2 => "FP8E5M2",
            Ty::FP4E2M1 => "FP4E2M1",
            Ty::FP6E2M3 => "FP6E2M3",
            Ty::FP6E3M2 => "FP6E3M2",
            Ty::E8M0 => "E8M0",
            Ty::UE4M3 => "UE4M3",
            _ => unreachable!("is_float() covers exactly the float Tys above"),
        };
        match crate::pipelined_ops::lookup(name, profile, stages) {
            Ok(_entry) => ta.clone(),
            Err(miss) => {
                // Reuse LookupMiss's Display verbatim — it already renders
                // the exact enumerated-miss error text specified in
                // doc/proposal_pipelined_operators.md §1.
                self.errors
                    .push(CompileError::general(&miss.to_string(), span));
                Ty::Error
            }
        }
    }

    /// Enforces the comb-context restriction and the optional delay-line
    /// warning from `doc/proposal_pipelined_operators.md` §2 for one
    /// assignment statement (`target <op> value;`).
    ///
    /// - A bare `PipelinedCall` (latency N>0) directly assigned in a
    ///   `comb` block is an error — it has no cycle to land on.
    /// - The optional delay-line warning: `acc@N <= fma(a,b,c)` (comb fma,
    ///   *not* `<pipelined, N>`) written into an `@N` (N>=1) tap compiles
    ///   (unchanged pipe_reg delay-line semantics) but warns, since it's
    ///   almost always a "did you mean `fma<pipelined, N>`?" mistake — the
    ///   delay-line trap the proposal's Motivation section describes.
    ///
    /// The seq-context binding/consistency rule ("latency-M result bound
    /// at @N", "must be bound via a tapped target") is enforced earlier,
    /// in `elaborate::validate_pipe_assign_stmt` — it runs *before* the
    /// pipe_reg cascade rewrite strips the `@N` off the target, which by
    /// the time this function runs has already happened for any
    /// `PipelinedCall` reaching a seq assignment (a program that failed
    /// that check never reaches typecheck at all).
    fn check_pipelined_call_binding(&mut self, a: &Assign, in_comb: bool) {
        let target_latency = match &a.target.kind {
            ExprKind::LatencyAt(_, n) => Some(*n),
            _ => None,
        };
        match &a.value.kind {
            ExprKind::PipelinedCall(name, _, call_stages) => {
                if in_comb {
                    self.errors.push(CompileError::general(
                        &format!(
                            "`{name}<pipelined, {call_stages}>(...)` produces a latency-{call_stages} \
                             result and cannot be used in a `comb` block; bind it in a `seq` block via \
                             `target@{call_stages} <= {name}<pipelined, {call_stages}>(...)`"
                        ),
                        a.span,
                    ));
                }
            }
            ExprKind::FunctionCall(name, _) if !in_comb => {
                // Optional warning (proposal §2, "No silent retiming of
                // arbitrary exprs"): a bare comb call delayed via a
                // pipe_reg tap is legal (unchanged delay-line semantics)
                // but is almost always meant to be the pipelined variant.
                if let Some(target_n) = target_latency {
                    if target_n >= 1
                        && crate::pipelined_ops::BUILTIN_REGISTRY
                            .iter()
                            .any(|e| e.operator == name)
                    {
                        self.warnings.push(CompileWarning {
                            message: format!(
                                "comb `{name}` delayed {target_n} cycles via `@{target_n}`; did you mean \
                                 `{name}<pipelined, {target_n}>(...)`?"
                            ),
                            span: a.span,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    /// Resolve an expression in an assignment context. `onehot(index)` is
    /// target-typed per the ARCH specification; the index is still resolved
    /// normally so name and operand diagnostics are preserved.
    fn resolve_expr_type_in_context(
        &mut self,
        expr: &Expr,
        module_name: &str,
        local_types: &HashMap<String, Ty>,
        expected: Option<&Ty>,
    ) -> Ty {
        match (&expr.kind, expected) {
            (ExprKind::Onehot(index), Some(Ty::UInt(width))) => {
                self.resolve_expr_type(index, module_name, local_types);
                Ty::UInt(*width)
            }
            (ExprKind::Ternary(..), Some(expected_ty)) => {
                self.resolve_ternary_type(expr, module_name, local_types, Some(expected_ty))
            }
            _ => self.resolve_expr_type(expr, module_name, local_types),
        }
    }

    fn resolve_ternary_type(
        &mut self,
        expr: &Expr,
        module_name: &str,
        local_types: &HashMap<String, Ty>,
        expected: Option<&Ty>,
    ) -> Ty {
        let ExprKind::Ternary(cond, then_expr, else_expr) = &expr.kind else {
            unreachable!("ternary resolver requires a ternary expression");
        };
        // All three children must be resolved.  In particular, do not
        // let a valid then-branch hide an undefined condition or
        // else-branch (the old implementation only resolved the
        // else branch when the then branch was already `Error`).
        let cond_ty = self.resolve_expr_type(cond, module_name, local_types);
        let then_ty =
            self.resolve_expr_type_in_context(then_expr, module_name, local_types, expected);
        let else_ty =
            self.resolve_expr_type_in_context(else_expr, module_name, local_types, expected);

        if !matches!(cond_ty, Ty::Bool | Ty::UInt(1) | Ty::Error | Ty::Todo) {
            self.errors.push(CompileError::type_mismatch(
                &Ty::Bool.display(),
                &cond_ty.display(),
                cond.span,
            ));
        }
        if matches!(cond_ty, Ty::Error)
            || matches!(then_ty, Ty::Error)
            || matches!(else_ty, Ty::Error)
        {
            return Ty::Error;
        }
        if matches!(cond_ty, Ty::Todo) || matches!(then_ty, Ty::Todo) || matches!(else_ty, Ty::Todo)
        {
            return Ty::Todo;
        }

        // A conditional value has one hardware width and type on both
        // runtime paths.  Requiring matching branch types prevents a
        // narrower runtime arm from silently truncating the other arm.
        // Unsized integer literals retain their usual contextual
        // typing, so `sel ? data_u8 : 0` is the same as assigning the
        // literal to a UInt<8> target.  Users can make conversions of
        // runtime values explicit with `.trunc`, `.zext`, `.sext`, or
        // a cast; float literals are context-typed by elaboration.
        let then_is_unsized_int = matches!(
            &then_expr.kind,
            ExprKind::Literal(LitKind::Dec(_) | LitKind::Hex(_) | LitKind::Bin(_))
        ) || matches!(
            &then_expr.kind,
            ExprKind::Unary(
                UnaryOp::Neg,
                inner,
            ) if matches!(
                &inner.kind,
                ExprKind::Literal(LitKind::Dec(_) | LitKind::Hex(_) | LitKind::Bin(_))
            )
        ) || matches!(&then_expr.kind, ExprKind::Signed(inner) | ExprKind::Unsigned(inner)
            if matches!(&inner.kind, ExprKind::Literal(LitKind::Dec(_) | LitKind::Hex(_) | LitKind::Bin(_))));
        let else_is_unsized_int = matches!(
            &else_expr.kind,
            ExprKind::Literal(LitKind::Dec(_) | LitKind::Hex(_) | LitKind::Bin(_))
        ) || matches!(
            &else_expr.kind,
            ExprKind::Unary(
                UnaryOp::Neg,
                inner,
            ) if matches!(
                &inner.kind,
                ExprKind::Literal(LitKind::Dec(_) | LitKind::Hex(_) | LitKind::Bin(_))
            )
        ) || matches!(&else_expr.kind, ExprKind::Signed(inner) | ExprKind::Unsigned(inner)
            if matches!(&inner.kind, ExprKind::Literal(LitKind::Dec(_) | LitKind::Hex(_) | LitKind::Bin(_))));
        let bool_uint1_pair = matches!(
            (&then_ty, &else_ty),
            (Ty::Bool, Ty::UInt(1)) | (Ty::UInt(1), Ty::Bool)
        );
        let branches_compatible = then_ty == else_ty
            || bool_uint1_pair
            || (then_is_unsized_int && types_compatible(&else_ty, &then_ty))
            || (else_is_unsized_int && types_compatible(&then_ty, &else_ty));
        if !branches_compatible {
            self.errors.push(CompileError::general(
                &format!(
                    "ternary branches must have matching types: then is {}, else is {}; use an explicit cast or width conversion",
                    then_ty.display(),
                    else_ty.display(),
                ),
                expr.span,
            ));
            return Ty::Error;
        }
        if then_ty == else_ty {
            then_ty
        } else if then_is_unsized_int && types_compatible(&else_ty, &then_ty) {
            else_ty
        } else {
            then_ty
        }
    }

    /// arch#937: `a << n` is non-widening — its result is `W(a)` bits. SV
    /// instead sizes `a` by the surrounding expression, so older builds kept
    /// the shifted-out bits whenever more than `W(a)` bits of the shift were
    /// observed. Report every `<<` whose result reaches a width boundary that
    /// uses `demand > W(a)` bits, so that no design changes value silently.
    ///
    /// `e` is evaluated in the context of a boundary that uses its low
    /// `demand` bits (an assignment target, `.trunc<N>()`, a comparison, …).
    /// The walk descends only through operators whose SV operands take the
    /// surrounding context; everything else is a boundary of its own and is
    /// checked where it is resolved.
    fn check_shift_demand(&mut self, e: &Expr, demand: u32) {
        match &e.kind {
            ExprKind::Binary(BinOp::Shl, _, _) => {
                let Some(ty) = self.shift_lhs_width.get(&(e.span.start, e.span.end)) else {
                    return;
                };
                let (Some(w), shown) = (ty.width(), ty.display()) else {
                    return;
                };
                if demand > w
                    && self
                        .shift_demand_reported
                        .insert((e.span.start, e.span.end))
                {
                    self.errors.push(CompileError::general(
                        &format!(
                            "shift result is {shown} but {demand} bits of it are used here; \
                             shifts do not widen, so the bits shifted out of the top are \
                             dropped. To keep them, widen the operand first: \
                             `.zext<{demand}>() << n`; to drop them, bind the shift to a \
                             `let` of width {w}"
                        ),
                        e.span,
                    ));
                }
            }
            // A right shift pulls higher bits down, so it observes at least
            // its whole operand.
            ExprKind::Binary(BinOp::Shr, a, _) => {
                let w = self
                    .shift_lhs_width
                    .get(&(e.span.start, e.span.end))
                    .and_then(Ty::width)
                    .unwrap_or(0);
                self.check_shift_demand(a, demand.max(w));
            }
            ExprKind::Binary(
                BinOp::Add
                | BinOp::Sub
                | BinOp::Mul
                | BinOp::AddWrap
                | BinOp::SubWrap
                | BinOp::MulWrap
                | BinOp::BitAnd
                | BinOp::BitOr
                | BinOp::BitXor,
                l,
                r,
            ) => {
                self.check_shift_demand(l, demand);
                self.check_shift_demand(r, demand);
            }
            ExprKind::Unary(UnaryOp::BitNot | UnaryOp::Neg, x) => {
                self.check_shift_demand(x, demand);
            }
            ExprKind::Ternary(_, t, f) => {
                self.check_shift_demand(t, demand);
                self.check_shift_demand(f, demand);
            }
            _ => {}
        }
    }

    fn resolve_expr_type(
        &mut self,
        expr: &Expr,
        module_name: &str,
        local_types: &HashMap<String, Ty>,
    ) -> Ty {
        match &expr.kind {
            // `scaled_quantize<Fmt, policy, rounding>(v)` — the output format
            // is named at the call site, never inferred: a `Vec<FP32,N>`
            // argument says nothing about the element format or scale.
            ExprKind::ScaledQuantize(v, fmt, policy, rounding, stages) => {
                if let Some(n) = stages {
                    let want = crate::fp_block::staged_quantize_binding_latency();
                    if let Some(sh) = crate::fp_block::shape_of_type(fmt) {
                        if !crate::fp_block::staged_quantize_supported(sh) {
                            self.errors.push(CompileError::general(
                                "`scaled_quantize<Fmt, pipelined, N>` is implemented for E8M0 \
                                 block scales only today (arch#955); this format's scale needs \
                                 the boundary-compare quantizer, which is a follow-up.",
                                expr.span,
                            ));
                        }
                    }
                    if *n != want {
                        let mstages =
                            crate::pipelined_ops::F32_MUL_S4_SCHEDULE.main_starts.len() - 1;
                        self.errors.push(CompileError::general(
                            &format!(
                                "`scaled_quantize<Fmt, pipelined, {n}>(v)` — the staged block \
                                 quantizer has a fixed latency of {want} (one scale stage + the \
                                 {mstages}-stage multiply + the output register); write \
                                 `pipelined, {want}`."
                            ),
                            expr.span,
                        ));
                    }
                }
                let vt = self.resolve_expr_type(v, module_name, local_types);
                let n_in = match &vt {
                    Ty::Vec(elem, n) if **elem == Ty::FP32 => Some(*n),
                    Ty::Todo | Ty::Error => return Ty::Error,
                    other => {
                        self.errors.push(CompileError::general(
                            &format!(
                                "`scaled_quantize` requires a `Vec<FP32, N>` operand, got {}",
                                other.display()
                            ),
                            v.span,
                        ));
                        None
                    }
                };
                // The named format must be a block, and its N must match the
                // input length — quantizing 32 values into a 16-element block
                // is a silent data loss otherwise.
                self.check_scaled_vec_members(fmt, expr.span);
                let out = self.resolve_type_expr(fmt, module_name, local_types);
                match (&out, n_in) {
                    (Ty::ScaledVec(_, n_out, _), Some(n_in)) if *n_out != n_in => {
                        self.errors.push(CompileError::general(
                            &format!(
                                "`scaled_quantize` block size mismatch: operand is \
                                 `Vec<FP32, {n_in}>` but the named format holds {n_out} elements"
                            ),
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    (Ty::ScaledVec(..), _) => {}
                    (Ty::Error, _) => return Ty::Error,
                    (other, _) => {
                        self.errors.push(CompileError::general(
                            &format!(
                                "`scaled_quantize<Fmt, ...>` requires a `ScaledVec` format, got {}",
                                other.display()
                            ),
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                }
                // Only RNE narrowing is lowered. `rtz`/`rna` are refused HERE
                // rather than at parse so the surface stays forward-compatible
                // and the diagnostic can explain the actual blocker: the
                // element narrow (`arch_f32_to_e2m1` and its siblings) is a
                // single round-to-nearest-even rounder in each backend, each
                // pinned by an exhaustive SMT miter, and the other two modes
                // are separate rounders with genuinely different overflow
                // behaviour (RTZ on E5M2 must give max-finite, not Inf). That
                // is its own piece of work, not glue — see arch#890.
                if *rounding != crate::ast::RoundMode::Rne {
                    self.errors.push(CompileError::general(
                        "`scaled_quantize` supports only `rne` rounding today (arch#890). \
                         `rtz` and `rna` need their own element rounders in both backends — \
                         each with its own overflow rule and equivalence proof — rather than \
                         a flag on the existing one",
                        expr.span,
                    ));
                    return Ty::Error;
                }
                // `exact` divides by the element maximum instead of snapping
                // the scale to a power of two, so it only means anything for a
                // scale that CAN hold a non-power-of-two value. Refused rather
                // than silently treated as `floor_pow2`, which would quietly
                // give a different block than the one asked for.
                //
                // `fmt` is concrete here: `resolve_type_aliases` substitutes
                // and then removes every alias before typecheck runs, so
                // `shape_of_type` sees through `type NVFP4 = ScaledVec<…>`.
                if *policy == Some(crate::ast::ScalePolicy::Exact)
                    && crate::fp_block::shape_of_type(fmt).is_some_and(|s| s.scale.is_pow2())
                {
                    self.errors.push(CompileError::general(
                        "`exact` scale policy is meaningless for an `E8M0`-scaled block: \
                         every value of that scale is already a power of two, so there is \
                         no mantissa for it to use. Use `floor_pow2` (OCP §6.3) or \
                         `ceil_pow2` here, or a `UE4M3`-scaled block for `exact`",
                        expr.span,
                    ));
                    return Ty::Error;
                }
                out
            }
            ExprKind::SvaNext(_, inner) => {
                if !self.in_sva_context {
                    self.errors.push(CompileError::general(
                        "`##N expr` is only legal inside `assert` / `cover` bodies",
                        expr.span,
                    ));
                    return Ty::Error;
                }
                // Cycle-shift only — type matches the inner expression.
                self.resolve_expr_type(inner, module_name, local_types)
            }
            ExprKind::LatencyAt(inner, _) => {
                // Latency annotation is a typing no-op — the value's type
                // matches the underlying signal. Placement/value validation
                // happens in check_reg_stmt / check_comb_stmt where the
                // target context is known.
                self.resolve_expr_type(inner, module_name, local_types)
            }
            ExprKind::PipelinedCall(name, call_args, stages) => self.resolve_pipelined_call_type(
                name,
                call_args,
                *stages,
                expr.span,
                module_name,
                local_types,
            ),
            ExprKind::SynthIdent(_, ty) => {
                // SynthIdent carries its own type — used by the
                // credit_channel dispatch pass (PR #3b-v). No symbol-table
                // lookup needed; the declaration lives in codegen.
                match ty {
                    TypeExpr::UInt(w) => eval_type_width_expr(w).map(Ty::UInt).unwrap_or(Ty::Error),
                    TypeExpr::SInt(w) => eval_type_width_expr(w).map(Ty::SInt).unwrap_or(Ty::Error),
                    TypeExpr::Bool | TypeExpr::Bit => Ty::Bool,
                    TypeExpr::Named(ident) => {
                        if let Some((crate::resolve::Symbol::Struct(_), _)) =
                            self.global_symbol(&ident.name)
                        {
                            Ty::Struct(ident.name.clone())
                        } else if let Some((crate::resolve::Symbol::Enum(info), _)) =
                            self.global_symbol(&ident.name)
                        {
                            Ty::Enum(ident.name.clone(), enum_width(info.variants.len()))
                        } else {
                            Ty::Error
                        }
                    }
                    _ => Ty::Error,
                }
            }
            ExprKind::Todo => {
                self.warnings.push(CompileWarning {
                    message: "todo! placeholder will abort at runtime".to_string(),
                    span: expr.span,
                });
                Ty::Todo
            }
            ExprKind::Literal(lit) => match lit {
                LitKind::Dec(v) => {
                    let bits = if *v == 0 { 1 } else { 64 - v.leading_zeros() };
                    Ty::UInt(bits)
                }
                LitKind::Hex(v) => {
                    let bits = if *v == 0 { 1 } else { 64 - v.leading_zeros() };
                    Ty::UInt(bits)
                }
                LitKind::Bin(v) => {
                    let bits = if *v == 0 { 1 } else { 64 - v.leading_zeros() };
                    Ty::UInt(bits)
                }
                LitKind::Sized(w, _) => Ty::UInt(*w),
                LitKind::ParamSized(name, _) => self
                    .resolve_param_sized_literal_width(name, expr, local_types)
                    .map(Ty::UInt)
                    .unwrap_or(Ty::Error),
                // Float literals default to FP32; BF16 values are written via an
                // explicit `.to_bf16()` conversion (no implicit float narrowing)
                // OR by sitting in a known-BF16-type context slot, which the
                // pre-typecheck `coerce_typed_float_literals` pass (arch#622)
                // already rewrote to `LitKind::TypedFloat` below.
                LitKind::Float(_) => Ty::FP32,
                // Already resolved against its context type at compile time
                // (arch#622/#624) — take that type directly.
                LitKind::TypedFloat(FloatLitFmt::Fp32, _) => Ty::FP32,
                LitKind::TypedFloat(FloatLitFmt::Bf16, _) => Ty::BF16,
                LitKind::TypedFloat(FloatLitFmt::E2m1, _) => Ty::FP4E2M1,
                LitKind::TypedFloat(FloatLitFmt::E2m3, _) => Ty::FP6E2M3,
                LitKind::TypedFloat(FloatLitFmt::E3m2, _) => Ty::FP6E3M2,
                LitKind::TypedFloat(FloatLitFmt::E4m3, _) => Ty::FP8E4M3,
                LitKind::TypedFloat(FloatLitFmt::E5m2, _) => Ty::FP8E5M2,
            },
            ExprKind::Bool(_) => Ty::Bool,
            ExprKind::Ident(name) => {
                if let Some(ty) = local_types.get(name) {
                    ty.clone()
                } else if self.package_member_hidden(name) {
                    self.errors.push(CompileError::undefined(name, expr.span));
                    Ty::Error
                } else if self.ident_resolvable_nonlocal(name, module_name) {
                    // A param reference, enum variant, or other in-scope global.
                    // Its width is generic here, so it keeps the historical
                    // `Ty::Error` poison value rather than gaining a concrete
                    // type — this arm is about *resolution*, not typing.
                    Ty::Error
                } else {
                    // #748: the name is not declared anywhere. Before this
                    // check the arm fell through to `Ty::Error`, so `arch check`
                    // reported "OK: no errors" and `arch build` emitted SV
                    // referencing an undeclared net.
                    self.errors.push(CompileError::undefined(name, expr.span));
                    Ty::Error
                }
            }
            ExprKind::Binary(op, lhs, rhs) => {
                if *op == BinOp::ImpliesNext && !self.in_sva_context {
                    self.errors.push(CompileError::general(
                        "`|=>` is only legal inside `assert` / `cover` bodies",
                        expr.span,
                    ));
                    return Ty::Error;
                }
                if *op == BinOp::Implies && !self.in_sva_context {
                    self.errors.push(CompileError::general(
                        "`|->` (and the deprecated `implies` keyword) is only legal inside `assert` / `cover` bodies; use `(!a) || b` for plain Boolean implication",
                        expr.span,
                    ));
                    return Ty::Error;
                }
                // Check for precedence ambiguity between bitwise and comparison ops.
                // ARCH and SV parse these differently — require parentheses to be explicit.
                self.check_precedence_ambiguity(*op, lhs, rhs, expr.span);
                let lt = self.resolve_expr_type(lhs, module_name, local_types);
                let rt = self.resolve_expr_type(rhs, module_name, local_types);
                self.check_operand_latency_alignment(&[lhs.as_ref(), rhs.as_ref()], expr.span);
                // Width boundaries for the non-widening `<<` check (arch#937).
                match op {
                    BinOp::Eq | BinOp::Neq | BinOp::Lt | BinOp::Gt | BinOp::Lte | BinOp::Gte => {
                        if let (Some(lw), Some(rw)) = (lt.width(), rt.width()) {
                            // SV gives an unsized literal 32 bits, which
                            // then sizes the comparison.
                            let unsized_lit =
                                is_unsized_int_literal(lhs) || is_unsized_int_literal(rhs);
                            let demand = if unsized_lit {
                                lw.max(rw).max(32)
                            } else {
                                lw.max(rw)
                            };
                            self.check_shift_demand(lhs, demand);
                            self.check_shift_demand(rhs, demand);
                        }
                    }
                    // A constant shift (`(1 << W) - 1`) is integer
                    // arithmetic, and codegen leaves it unsized.
                    BinOp::Shl | BinOp::Shr
                        if !crate::width::is_const_int_expr(expr, &|n| {
                            self.active_params.iter().any(|p| p.name.name == n)
                                || self.for_iters.iter().any(|v| v == n)
                        }) =>
                    {
                        if let Some(lw) = lt.width() {
                            self.shift_lhs_width
                                .insert((expr.span.start, expr.span.end), lt.clone());
                            self.check_shift_demand(lhs, lw);
                        }
                    }
                    _ => {}
                }
                self.binop_result_type(*op, &lt, &rt, expr.span)
            }
            ExprKind::Unary(op, operand) => {
                let t = self.resolve_expr_type(operand, module_name, local_types);
                match op {
                    UnaryOp::Not => Ty::Bool,
                    UnaryOp::BitNot => t,
                    UnaryOp::Neg => {
                        // Storage-only floats and unsigned scale carriers have
                        // no scalar arithmetic surface (spec §3.9/§3.10). Unary
                        // negation must use the same frontend contract as the
                        // binary arithmetic gates below, rather than silently
                        // passing the packed carrier to a backend.
                        if matches!(t, Ty::E8M0 | Ty::UE4M3) {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "operator `-` is not supported on {} — it is a block SCALE type, not an arithmetic type. Use `.to_fp32()` to obtain the scale value and compute on that",
                                    t.display()
                                ),
                                expr.span,
                            ));
                            Ty::Error
                        } else if t.is_float() && !t.is_float_arith() {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "operator `-` is not supported on {} — it is a storage-only float format (conversions and literals only). Convert with `.to_fp32()`, compute, then convert back",
                                    t.display()
                                ),
                                expr.span,
                            ));
                            Ty::Error
                        } else if let Ty::UInt(w) = t {
                            Ty::SInt(w + 1)
                        } else {
                            t
                        }
                    }
                    UnaryOp::RedAnd | UnaryOp::RedOr | UnaryOp::RedXor => Ty::Bool,
                }
            }
            ExprKind::FieldAccess(base, field) => {
                self.resolve_field_access_type(base, field, expr.span, module_name, local_types)
            }
            ExprKind::MethodCall(base, method, args) => {
                self.resolve_method_call_type(base, method, args, module_name, local_types)
            }
            ExprKind::Cast(inner, ty) => {
                let src_ty = self.resolve_expr_type(inner, module_name, local_types);
                let dst_ty = self.resolve_type_expr(ty, module_name, local_types);
                // Bool/UInt<1> as Clock<Domain> — same as .as_clock<Domain>()
                if let Ty::Clock(_) = &dst_ty {
                    match &src_ty {
                        Ty::Bool | Ty::UInt(1) => {}
                        _ => {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "`as Clock<D>` requires Bool or UInt<1> source, got {}",
                                    src_ty.display()
                                ),
                                inner.span,
                            ));
                        }
                    }
                    return dst_ty;
                }
                // Width check: if both widths are known and differ, emit error
                let src_w = self.type_total_width(&src_ty);
                let dst_w = self.type_total_width(&dst_ty);
                if let (Some(sw), Some(dw)) = (src_w, dst_w) {
                    if sw != dw {
                        self.errors.push(CompileError::general(
                            &format!(
                                "cast width mismatch: source is {} bits ({}), target is {} bits ({})",
                                sw, src_ty.display(), dw, dst_ty.display()
                            ),
                            inner.span,
                        ));
                    }
                }
                dst_ty
            }
            ExprKind::Index(base, _) => {
                let base_ty = self.resolve_expr_type(base, module_name, local_types);
                match base_ty {
                    Ty::Vec(inner, _) => *inner,
                    // Bit-select of a UInt/SInt produces a single bit; treat as Bool
                    // so it can be used directly in boolean expressions.
                    Ty::UInt(_) | Ty::SInt(_) => Ty::Bool,
                    // A block is not an array. Without this arm the `_` below
                    // would silently hand back UInt<1> — a wrong answer, not a
                    // diagnostic. Indexing is deliberately absent: an element
                    // read only has meaning as `X * P_i`, so the scale must be
                    // applied, and `scaled_dequantize` is where that happens.
                    Ty::ScaledVec(..) => {
                        self.errors.push(CompileError::general(
                            &format!(
                                "cannot index a `{}` — a block is one packed value, not an array. \
                                 Use `scaled_dequantize(b)[i]` to read element `i` as FP32.",
                                base_ty.display()
                            ),
                            base.span,
                        ));
                        Ty::Error
                    }
                    // Propagate errors — don't silently produce UInt<1> for unresolved base types.
                    Ty::Error | Ty::Todo => Ty::Error,
                    _ => Ty::UInt(1),
                }
            }
            ExprKind::BitSlice(base, hi, lo) => {
                // No base-kind restriction (arch#813 P1). Any base that
                // SystemVerilog can't select from directly is bound to a
                // compiler-generated temp by codegen's `hoist_slice_base`,
                // including one that reads a runtime `for`-loop iterator
                // (arch#861) — so there is nothing left for the type
                // checker to refuse. See spec §3.2.1.
                let base_ty = self.resolve_expr_type(base, module_name, local_types);
                let hi_val = self.eval_const_expr(hi, local_types);
                let lo_val = self.eval_const_expr(lo, local_types);
                match (hi_val, lo_val) {
                    (Some(h), Some(l)) if h >= l => {
                        let w = (h - l + 1) as u32;
                        if let Ty::SInt(_) = base_ty {
                            Ty::SInt(w)
                        } else {
                            Ty::UInt(w)
                        }
                    }
                    _ => Ty::Error,
                }
            }
            ExprKind::PartSelect(_base, _start, width, _up) => {
                // No base-kind restriction — see the `BitSlice` arm above.
                // width is const; result type is UInt<width>
                match self.eval_const_expr(width, local_types) {
                    Some(w) if w > 0 => Ty::UInt(w as u32),
                    _ => Ty::Error,
                }
            }
            ExprKind::StructLiteral(name, _) => {
                if self.package_member_hidden(&name.name) {
                    self.errors
                        .push(CompileError::undefined(&name.name, name.span));
                    Ty::Error
                } else {
                    Ty::Struct(name.name.clone())
                }
            }
            ExprKind::EnumVariant(name, _) => {
                if let Some((sym, _)) = self.global_symbol(&name.name) {
                    match sym {
                        crate::resolve::Symbol::Enum(info) => {
                            let bits = enum_width(info.variants.len());
                            return Ty::Enum(name.name.clone(), bits);
                        }
                        crate::resolve::Symbol::ExternEnum(_) => {
                            // Opaque extern type — variant values are unchecked.
                            return Ty::Enum(name.name.clone(), 1);
                        }
                        _ => {}
                    }
                } else if self.package_member_hidden(&name.name) {
                    self.errors
                        .push(CompileError::undefined(&name.name, name.span));
                }
                Ty::Error
            }
            ExprKind::Match(scrutinee, arms) => {
                let _ty = self.resolve_expr_type(scrutinee, module_name, local_types);
                if let Some(arm) = arms.first() {
                    if let Some(_stmt) = arm.body.first() {}
                }
                Ty::Error
            }
            ExprKind::ExprMatch(scrutinee, arms) => {
                let patterns: Vec<Pattern> = arms.iter().map(|a| a.pattern.clone()).collect();
                self.check_match_exhaustive(
                    scrutinee,
                    &patterns,
                    expr.span,
                    module_name,
                    local_types,
                );
                // Every arm contributes to the result type.  Resolve all arms so
                // undefined names and incompatible value types cannot hide behind
                // a valid first arm.  A narrower value is still compatible with a
                // wider arm (and with a wider enclosing target), so retain the
                // widest compatible scalar type for the enclosing assignment check.
                let Some(first) = arms.first() else {
                    return Ty::Error;
                };
                let mut result_ty = self.resolve_expr_type(&first.value, module_name, local_types);
                for arm in arms.iter().skip(1) {
                    let arm_ty = self.resolve_expr_type(&arm.value, module_name, local_types);
                    if matches!(arm_ty, Ty::Error | Ty::Todo) {
                        continue;
                    }
                    if result_ty == Ty::Error {
                        continue;
                    }
                    if result_ty == Ty::Todo {
                        result_ty = arm_ty;
                        continue;
                    }
                    if result_ty == arm_ty {
                        continue;
                    }
                    if types_compatible(&result_ty, &arm_ty) {
                        continue;
                    }
                    if types_compatible(&arm_ty, &result_ty) {
                        result_ty = arm_ty;
                        continue;
                    }
                    self.errors.push(CompileError::type_mismatch(
                        &result_ty.display(),
                        &arm_ty.display(),
                        arm.value.span,
                    ));
                }
                result_ty
            }
            ExprKind::Concat(parts) => {
                // Total width = sum of each part's width (Bool=1, UInt<N>=N, else 1)
                let mut total = 0;
                for p in parts {
                    let w = match self.resolve_expr_type(p, module_name, local_types) {
                        Ty::UInt(w) | Ty::SInt(w) => w,
                        Ty::Bool => 1,
                        _ => 1,
                    };
                    // A concatenation operand is self-determined in SV.
                    self.check_shift_demand(p, w);
                    total += w;
                }
                Ty::UInt(total)
            }
            ExprKind::Repeat(count, value) => {
                // {N{expr}} — total width = N * width(expr)
                let val_width = match self.resolve_expr_type(value, module_name, local_types) {
                    Ty::UInt(w) | Ty::SInt(w) => w,
                    Ty::Bool => 1,
                    _ => 1,
                };
                let n = self.eval_const_expr(count, local_types).unwrap_or(1) as u32;
                Ty::UInt(n * val_width)
            }
            ExprKind::Clog2(arg) => {
                // $clog2 returns a compile-time constant width value
                if let Some(v) = self.eval_const_expr(arg, local_types) {
                    let bits = if v == 0 {
                        1
                    } else {
                        64 - v.leading_zeros() as u64
                    };
                    Ty::UInt(bits as u32)
                } else {
                    Ty::UInt(32) // fallback: treat as generic integer
                }
            }
            ExprKind::Onehot(index) => {
                // onehot(index) returns a one-hot value; width = 2^index_width
                // With no assignment context, retain the legacy index-width
                // result where representable, but never perform an unchecked
                // shift (a UInt<32> index used to panic in debug builds).
                let idx_ty = self.resolve_expr_type(index, module_name, local_types);
                match idx_ty {
                    Ty::UInt(w) if w < 32 => Ty::UInt(1u32 << w),
                    _ => Ty::UInt(32),
                }
            }
            ExprKind::Signed(inner) => {
                let inner_ty = self.resolve_expr_type(inner, module_name, local_types);
                match inner_ty {
                    Ty::UInt(w) | Ty::SInt(w) => Ty::SInt(w),
                    Ty::Bool => Ty::SInt(1),
                    Ty::Enum(_, w) => Ty::SInt(w),
                    _ => {
                        self.errors.push(CompileError::general(
                            &format!(
                                "signed() requires UInt, SInt, or Bool operand, got {}",
                                inner_ty.display()
                            ),
                            expr.span,
                        ));
                        Ty::Error
                    }
                }
            }
            ExprKind::Unsigned(inner) => {
                let inner_ty = self.resolve_expr_type(inner, module_name, local_types);
                match inner_ty {
                    Ty::UInt(w) | Ty::SInt(w) => Ty::UInt(w),
                    Ty::Bool => Ty::UInt(1),
                    Ty::Enum(_, w) => Ty::UInt(w),
                    _ => {
                        self.errors.push(CompileError::general(
                            &format!(
                                "unsigned() requires UInt, SInt, or Bool operand, got {}",
                                inner_ty.display()
                            ),
                            expr.span,
                        ));
                        Ty::Error
                    }
                }
            }
            ExprKind::Ternary(..) => {
                self.resolve_ternary_type(expr, module_name, local_types, None)
            }
            ExprKind::Inside(scrutinee, members) => {
                self.resolve_expr_type(scrutinee, module_name, local_types);
                for m in members {
                    match m {
                        InsideMember::Single(e) => {
                            self.resolve_expr_type(e, module_name, local_types);
                        }
                        InsideMember::Range(lo, hi) => {
                            self.resolve_expr_type(lo, module_name, local_types);
                            self.resolve_expr_type(hi, module_name, local_types);
                        }
                    }
                }
                Ty::Bool
            }
            ExprKind::FunctionCall(name, call_args) => {
                // Spec builtins for `assert<bound_err>` error-bound
                // properties: `exact(x)` (the real-valued evaluation of
                // x's cone), `abs(x)`, `ulp(x)`. Typed as their float
                // argument; illegal outside bound_err properties.
                if matches!(name.as_str(), "exact" | "abs" | "ulp") {
                    if !self.in_bound_err {
                        self.errors.push(CompileError::general(
                            &format!(
                                "`{name}()` is a spec builtin, legal only inside `assert<bound_err>` properties"
                            ),
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    if call_args.len() != 1 {
                        self.errors.push(CompileError::general(
                            &format!("`{name}(x)` takes 1 argument"),
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    let t = self.resolve_expr_type(&call_args[0], module_name, local_types);
                    if !t.is_float() && !matches!(t, Ty::Todo | Ty::Error) {
                        self.errors.push(CompileError::general(
                            &format!("`{name}(x)` requires a float operand, got {}", t.display()),
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    return t;
                }
                // `scaled_dequantize(b) -> Vec<FP32, N>` — the whole block,
                // scale already applied (`v_i = X * P_i`). Fully inferable:
                // N comes from the block type. This is also the ONLY way to
                // read an element, which is why indexing a block is refused.
                if name == "scaled_dequantize" {
                    if call_args.len() != 1 {
                        self.errors.push(CompileError::general(
                            "`scaled_dequantize(b)` takes exactly 1 argument (the block)",
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    let bt = self.resolve_expr_type(&call_args[0], module_name, local_types);
                    return match bt {
                        Ty::ScaledVec(_, n, _) => Ty::Vec(Box::new(Ty::FP32), n),
                        Ty::Todo | Ty::Error => Ty::Error,
                        other => {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "`scaled_dequantize(b)` requires a `ScaledVec` operand, got {}",
                                    other.display()
                                ),
                                expr.span,
                            ));
                            Ty::Error
                        }
                    };
                }
                // `scaled_dot(a, b) -> FP32` — the block dot product, the one
                // operation OCP MX §6.2 defines normatively. Needs no type
                // annotation: both operand types are fully known, and the
                // result is always FP32 (the spec's accumulate precision is
                // implementation-defined and ARCH picks FP32).
                if name == "scaled_dot" {
                    if call_args.len() != 2 {
                        self.errors.push(CompileError::general(
                            "`scaled_dot(a, b)` takes exactly 2 arguments (two blocks)",
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    let at = self.resolve_expr_type(&call_args[0], module_name, local_types);
                    let bt = self.resolve_expr_type(&call_args[1], module_name, local_types);
                    if matches!(at, Ty::Todo | Ty::Error) || matches!(bt, Ty::Todo | Ty::Error) {
                        return Ty::Error;
                    }
                    for (t, e) in [(&at, &call_args[0]), (&bt, &call_args[1])] {
                        if !matches!(t, Ty::ScaledVec(..)) {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "`scaled_dot(a, b)` requires `ScaledVec` operands, got {}",
                                    t.display()
                                ),
                                e.span,
                            ));
                            return Ty::Error;
                        }
                    }
                    // Both blocks must be the SAME type. A dot over mismatched
                    // element formats or block sizes has no spec meaning, and
                    // silently widening one side would invent semantics — the
                    // same reason `+` on blocks is refused outright.
                    if at != bt {
                        self.errors.push(CompileError::general(
                            &format!(
                                "`scaled_dot` requires matching block types: left is {}, \
                                 right is {}",
                                at.display(),
                                bt.display()
                            ),
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    return Ty::FP32;
                }
                // A bare `scaled_quantize(v)` reaches the generic call path
                // because the parser only builds `ExprKind::ScaledQuantize`
                // when `<` follows the name. That form has no meaning: the
                // output format is spelled, never inferred, since a
                // `Vec<FP32,N>` operand says nothing about which element
                // format or scale to quantize into — `MXFP4` and `MXFP8` are
                // equally valid results.
                if name == "scaled_quantize" {
                    self.errors.push(CompileError::general(
                        "`scaled_quantize` needs its output format named: \
                         `scaled_quantize<MXFP4>(v)`. The format cannot be inferred from a \
                         `Vec<FP32, N>` operand — every block format holds FP32 inputs. \
                         Optional selectors follow it: \
                         `scaled_quantize<MXFP4, ceil_pow2, rne>(v)`",
                        expr.span,
                    ));
                    return Ty::Error;
                }
                // Built-in float intrinsics. `fma(a, b, c)` is a single-rounded
                // fused multiply-add (a*b + c); all three operands must be the
                // same float type, result is that type. `is_nan(x)` → Bool.
                if name == "fma" {
                    if call_args.len() != 3 {
                        self.errors.push(CompileError::general(
                            &format!("`fma(a, b, c)` takes 3 arguments, got {}", call_args.len()),
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    let ta = self.resolve_expr_type(&call_args[0], module_name, local_types);
                    let tb = self.resolve_expr_type(&call_args[1], module_name, local_types);
                    let tc = self.resolve_expr_type(&call_args[2], module_name, local_types);
                    if ta == Ty::Error || tb == Ty::Error || tc == Ty::Error {
                        return Ty::Error;
                    }
                    // `is_float_arith`, not `is_float`: a storage-only float
                    // is a carrier with no operators, so `fma` on one must be
                    // a clean type error rather than a dangling
                    // `arch_<tag>_fma` reference discovered by a backend.
                    if !ta.is_float_arith() || tb != ta || tc != ta {
                        self.errors.push(CompileError::general(
                            &format!("`fma` requires three operands of the same float type, got {}, {}, {}",
                                ta.display(), tb.display(), tc.display()),
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    self.check_operand_latency_alignment(
                        &[&call_args[0], &call_args[1], &call_args[2]],
                        expr.span,
                    );
                    return ta;
                }
                if name == "is_nan" {
                    if call_args.len() != 1 {
                        self.errors.push(CompileError::general(
                            &format!("`is_nan(x)` takes 1 argument, got {}", call_args.len()),
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    let tx = self.resolve_expr_type(&call_args[0], module_name, local_types);
                    // `is_float_arith` gates this too: a format with no NaN
                    // encoding (OCP E2M1/E2M3/E3M2) cannot answer `is_nan`
                    // meaningfully, and a constant `false` would mislead.
                    // E8M0 is not a float, but it DOES have a NaN code
                    // (0xFF), which is exactly how MX marks a NaN block.
                    // Allow the question there.
                    if tx != Ty::Error && !tx.is_float_arith() && tx != Ty::E8M0 && tx != Ty::UE4M3
                    {
                        // Distinguish "not a float" from "a float with no NaN
                        // encoding". Reporting E2M1 as a non-float would be
                        // actively misleading — it IS a float; the concept of
                        // NaN simply does not exist in it, which is why a
                        // constant `false` would be the wrong answer too.
                        let msg = if tx.is_float() {
                            format!(
                                "`is_nan(x)` is not available on {} — the format has no NaN \
                                 encoding, so the question has no answer. Convert with \
                                 `.to_fp32()` if you need to test a widened value",
                                tx.display()
                            )
                        } else {
                            format!("`is_nan(x)` requires a float operand, got {}", tx.display())
                        };
                        self.errors
                            .push(CompileError::general(&msg, call_args[0].span));
                        return Ty::Error;
                    }
                    return Ty::Bool;
                }
                // Built-in SVA edge sugar: `rose(a)` ≡ `a and not past(a, 1)`,
                // `fell(a)` ≡ `not a and past(a, 1)`. Both Bool-returning,
                // arity 1, SVA-context only.
                if name == "rose" || name == "fell" {
                    if !self.in_sva_context {
                        self.errors.push(CompileError::general(
                            &format!(
                                "`{name}(...)` is only legal inside `assert` / `cover` bodies"
                            ),
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    if call_args.len() != 1 {
                        self.errors.push(CompileError::general(
                            &format!("`{name}(expr)` takes 1 argument, got {}", call_args.len()),
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    let inner = self.resolve_expr_type(&call_args[0], module_name, local_types);
                    if inner != Ty::Bool && inner != Ty::Error && inner != Ty::Todo {
                        self.errors.push(CompileError::general(
                            &format!(
                                "`{name}(expr)` requires Bool argument, got {}",
                                inner.display()
                            ),
                            call_args[0].span,
                        ));
                    }
                    return Ty::Bool;
                }
                // Built-in: `past(expr, N)` — SVA shadow-reg sugar.
                if name == "past" {
                    if !self.in_sva_context {
                        self.errors.push(CompileError::general(
                            "`past(...)` is only legal inside `assert` / `cover` bodies",
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    if call_args.len() != 2 {
                        self.errors.push(CompileError::general(
                            &format!("`past(expr, N)` takes 2 arguments, got {}", call_args.len()),
                            expr.span,
                        ));
                        return Ty::Error;
                    }
                    // N must be a const positive integer.
                    let n_val = match &call_args[1].kind {
                        ExprKind::Literal(LitKind::Dec(n)) => Some(*n),
                        ExprKind::Literal(LitKind::Sized(_, n)) => Some(*n),
                        _ => None,
                    };
                    match n_val {
                        Some(n) if n >= 1 => {}
                        Some(_) => {
                            self.errors.push(CompileError::general(
                                "`past(expr, N)` requires N >= 1 (current cycle is just `expr`)",
                                call_args[1].span,
                            ));
                            return Ty::Error;
                        }
                        None => {
                            self.errors.push(CompileError::general(
                                "`past(expr, N)` requires N to be a compile-time integer literal",
                                call_args[1].span,
                            ));
                            return Ty::Error;
                        }
                    }
                    // Result type matches the inner expression.
                    return self.resolve_expr_type(&call_args[0], module_name, local_types);
                }
                if let Some((Symbol::Function(overloads), _)) = self.global_symbol(name).cloned() {
                    // Resolve argument types first.
                    let arg_tys: Vec<Ty> = call_args
                        .iter()
                        .map(|a| {
                            let mut lt = local_types.clone();
                            self.resolve_expr_type(a, module_name, &mut lt)
                        })
                        .collect();

                    // Find matching overload: same arity, compatible types.
                    let chosen = overloads.iter().enumerate().find(|(_, ov)| {
                        if ov.arg_types.len() != arg_tys.len() {
                            return false;
                        }
                        ov.arg_types
                            .iter()
                            .zip(arg_tys.iter())
                            .all(|(expected_te, actual_ty)| {
                                match (expected_te, actual_ty) {
                                    (TypeExpr::UInt(we), Ty::UInt(wa)) => {
                                        // Compare widths when the expression is a simple literal.
                                        eval_type_width_expr(we).map_or(true, |ew| ew == *wa)
                                    }
                                    (TypeExpr::SInt(we), Ty::SInt(wa)) => {
                                        eval_type_width_expr(we).map_or(true, |ew| ew == *wa)
                                    }
                                    (TypeExpr::Bool, Ty::Bool) => true,
                                    (TypeExpr::Bit, Ty::UInt(1)) => true,
                                    (TypeExpr::UInt(_), Ty::Todo)
                                    | (TypeExpr::SInt(_), Ty::Todo) => true,
                                    _ => false,
                                }
                            })
                    });

                    match chosen {
                        Some((idx, ov)) => {
                            if overloads.len() > 1 {
                                self.overload_map.insert(expr.span.start, idx);
                            }
                            let ret_ty = ov.ret_ty.clone();
                            self.resolve_type_expr(&ret_ty, module_name, local_types)
                        }
                        None => {
                            // No exact type match; try arity-only match as fallback.
                            if let Some(ov) = overloads
                                .iter()
                                .find(|ov| ov.arg_types.len() == call_args.len())
                            {
                                let ret_ty = ov.ret_ty.clone();
                                self.resolve_type_expr(&ret_ty, module_name, local_types)
                            } else {
                                self.errors.push(CompileError::general(
                                    &format!(
                                        "no matching overload for `{name}` with {} argument(s)",
                                        call_args.len()
                                    ),
                                    expr.span,
                                ));
                                Ty::Error
                            }
                        }
                    }
                } else {
                    self.errors.push(CompileError::general(
                        &format!("unknown function `{name}`"),
                        expr.span,
                    ));
                    Ty::Error
                }
            }
        }
    }

    /// Find the port-site `<P=expr>` bus-param overrides for a bus field
    /// access base (`port.sig` or `vec_port[i].sig`) and fold each value to a
    /// literal in the *current* (enclosing-construct) param scope — override
    /// exprs like `initiator BusVr<DATA_W=DATA_W>` reference the enclosing
    /// module's params, not the bus's. Values that don't const-fold are
    /// dropped, falling back to the bus's declared default.
    fn bus_port_param_overrides(
        &self,
        base: &Expr,
        module_name: &str,
        local_types: &HashMap<String, Ty>,
    ) -> Vec<(String, Expr)> {
        let base_name = match &base.kind {
            ExprKind::Ident(n) => n,
            ExprKind::Index(inner, _) => match &inner.kind {
                ExprKind::Ident(n) => n,
                _ => return Vec::new(),
            },
            _ => return Vec::new(),
        };
        // Ports and wires carry the same per-site bus parameter assignments,
        // but wires store them directly on `WireDecl` rather than in
        // `BusPortInfo`. Keep the evaluation path shared so a field read from
        // either spelling sees the same effective bus parameters that codegen
        // uses for flattening.
        let params = self.source.items.iter().find_map(|item| {
            let port_params = |ports: &[PortDecl]| {
                ports
                    .iter()
                    .find(|p| p.name.name == *base_name)
                    .and_then(|p| p.bus_info.as_ref())
                    .map(|bi| bi.params.clone())
            };
            let body_wire_params = |body: &[ModuleBodyItem]| {
                body.iter().find_map(|item| match item {
                    ModuleBodyItem::WireDecl(w) if w.name.name == *base_name => {
                        Some(w.bus_params.clone())
                    }
                    _ => None,
                })
            };
            let fsm_wire_params = |wires: &[WireDecl]| {
                wires
                    .iter()
                    .find(|w| w.name.name == *base_name)
                    .map(|w| w.bus_params.clone())
            };

            match item {
                Item::Module(m) if m.name.name == module_name => {
                    port_params(&m.ports).or_else(|| body_wire_params(&m.body))
                }
                Item::Fsm(f) if f.name.name == module_name => {
                    port_params(&f.ports).or_else(|| fsm_wire_params(&f.wires))
                }
                Item::Pipeline(p) if p.name.name == module_name => {
                    port_params(&p.ports).or_else(|| {
                        p.stages
                            .iter()
                            .find_map(|stage| body_wire_params(&stage.body))
                    })
                }
                _ => None,
            }
        });
        let Some(params) = params else {
            return Vec::new();
        };
        params
            .iter()
            .filter_map(|pa| {
                let v = self.eval_const_expr(&pa.value, local_types)?;
                let lit = Expr::new(ExprKind::Literal(LitKind::Dec(v)), pa.value.span);
                Some((pa.name.name.clone(), lit))
            })
            .collect()
    }

    /// Resolve `ExprKind::FieldAccess(base, field)` — the type of a `.field`
    /// access on a struct, bus, or `Reset.asserted` polarity-abstracted bool.
    /// Extracted from `resolve_expr_type` for readability — the original arm
    /// was 80 lines.
    fn resolve_field_access_type(
        &mut self,
        base: &Expr,
        field: &Ident,
        expr_span: Span,
        module_name: &str,
        local_types: &HashMap<String, Ty>,
    ) -> Ty {
        let base_ty = self.resolve_expr_type(base, module_name, local_types);
        // rst.asserted — polarity-abstracted boolean: true when reset is active
        if field.name == "asserted" {
            if matches!(base_ty, Ty::Reset(_, _)) {
                return Ty::Bool;
            }
            self.errors.push(CompileError::general(
                "`.asserted` is only valid on Reset ports",
                field.span,
            ));
            return Ty::Error;
        }
        if let Ty::Struct(name) = &base_ty {
            // Synthesized find_first result struct: no entry lives in
            // symbols.globals; fields are computed from the name's
            // width suffix.
            if let Some(w_str) = name.strip_prefix("__ArchFindResult_") {
                if let Ok(w) = w_str.parse::<u32>() {
                    return match field.name.as_str() {
                        "found" => Ty::Bool,
                        "index" => Ty::UInt(w),
                        _ => Ty::Error,
                    };
                }
            }
            if let Some((sym, _)) = self.global_symbol(name).cloned() {
                if let crate::resolve::Symbol::Struct(info) = sym {
                    for (fname, fty) in &info.fields {
                        if fname == &field.name {
                            return self.resolve_type_expr(fty, module_name, local_types);
                        }
                    }
                }
            }
        }
        if let Ty::Bus(name) = &base_ty {
            if let Some((sym, _)) = self.global_symbol(name) {
                if let crate::resolve::Symbol::Bus(info) = sym {
                    // Port-site `<P=expr>` overrides, when the base names a
                    // bus port (or a `Vec<Bus,N>` element) of the enclosing
                    // construct. The override exprs were written at the port
                    // site, so they fold in the *enclosing* param scope —
                    // e.g. `initiator BusVr<DATA_W=DATA_W>` binds the bus's
                    // DATA_W to the module's — and are pre-folded to literals
                    // here, while the enclosing scope is still active.
                    let overrides = self.bus_port_param_overrides(base, module_name, local_types);
                    // The signal's declared type folds in the *bus's* param
                    // scope: bus param defaults, with the pre-folded port-site
                    // overrides substituted in. Resolving it in the enclosing
                    // scope instead lets a same-named module param shadow the
                    // bus param — the cross-construct collision class issue
                    // #462 fixed for sibling modules.
                    let mut bus_scope = info.params.clone();
                    for (pname, pval) in &overrides {
                        if let Some(pd) = bus_scope.iter_mut().find(|pd| &pd.name.name == pname) {
                            pd.default = Some(pval.clone());
                        }
                    }
                    let mut pm = info.default_param_map();
                    for (pname, pval) in &overrides {
                        pm.insert(pname.clone(), pval);
                    }
                    let eff = info.effective_signals(&pm);
                    for (sname, _dir, sty) in &eff {
                        if sname == &field.name {
                            let saved = std::mem::replace(&mut self.active_params, bus_scope);
                            let ty = self.resolve_type_expr(sty, module_name, local_types);
                            self.active_params = saved;
                            return ty;
                        }
                    }
                    self.errors.push(CompileError::general(
                        &format!("bus `{}` has no signal `{}`", name, field.name),
                        field.span,
                    ));
                }
            }
        }
        // Check for forbidden hierarchical instance reference (inst_name.port_name)
        if let ExprKind::Ident(base_name) = &base.kind {
            let is_inst = self.source.items.iter().any(|item| {
                if let crate::ast::Item::Module(m) = item {
                    if m.name.name == module_name {
                        return m.body.iter().any(|bi| {
                            if let ModuleBodyItem::Inst(inst) = bi {
                                inst.name.name == *base_name
                            } else {
                                false
                            }
                        });
                    }
                }
                false
            });
            if is_inst {
                self.errors.push(CompileError::general(
                    &format!(
                        "hierarchical reference `{}.{}` is not allowed; \
                         use `connect {} -> wire_name` in the inst block instead",
                        base_name, field.name, field.name
                    ),
                    expr_span,
                ));
            }
        }
        Ty::Error
    }

    /// Resolve `ExprKind::MethodCall(base, method, args)` — width casts
    /// (`trunc` / `zext` / `sext` / `resize`), `Vec` methods (`any` / `all` /
    /// `count` / `find_first` / `reduce_*`), `Option`-style chans, and the rest.
    /// Extracted from `resolve_expr_type` for readability — the original arm
    /// was 230 lines, the largest single arm in the function.
    fn resolve_method_call_type(
        &mut self,
        base: &Expr,
        method: &Ident,
        args: &[Expr],
        module_name: &str,
        local_types: &HashMap<String, Ty>,
    ) -> Ty {
        let base_ty = self.resolve_expr_type(base, module_name, local_types);
        match method.name.as_str() {
            "trunc" | "zext" | "sext" | "resize" => {
                if let Some(width_expr) = args.first() {
                    if let Some(w) = self.eval_const_expr(width_expr, local_types) {
                        let target_w = w as u32;
                        let source_w = match &base_ty {
                            Ty::UInt(sw) | Ty::SInt(sw) => Some(*sw),
                            Ty::Bool => Some(1),
                            _ => None, // param-dependent width — can't verify statically
                        };
                        if let Some(sw) = source_w {
                            if method.name == "trunc" && target_w == sw {
                                self.errors.push(CompileError::general(
                                    &format!(".trunc<{}>() on a {}-bit value is a no-op — remove the cast", target_w, sw),
                                    method.span,
                                ));
                                return Ty::Error;
                            }
                            if method.name == "trunc" && target_w > sw {
                                self.errors.push(CompileError::general(
                                    &format!(".trunc<{}>() on a {}-bit value widens rather than truncates — use .zext<{}>() or .sext<{}>() to extend", target_w, sw, target_w, target_w),
                                    method.span,
                                ));
                                return Ty::Error;
                            }
                            if (method.name == "zext" || method.name == "sext") && target_w == sw {
                                self.errors.push(CompileError::general(
                                    &format!(
                                        ".{}<{}>() on a {}-bit value is a no-op — remove the cast",
                                        method.name, target_w, sw
                                    ),
                                    method.span,
                                ));
                                return Ty::Error;
                            }
                            if (method.name == "zext" || method.name == "sext") && target_w < sw {
                                self.errors.push(CompileError::general(
                                    &format!(".{}<{}>() on a {}-bit value narrows rather than extends — use .trunc<{}>() to narrow", method.name, target_w, sw, target_w),
                                    method.span,
                                ));
                                return Ty::Error;
                            }
                        }
                        // `.trunc<N>()` uses the low N bits of its operand;
                        // the extending casts make the operand self-determined.
                        let demand = if method.name == "trunc" {
                            Some(target_w)
                        } else {
                            source_w
                        };
                        if let Some(demand) = demand {
                            self.check_shift_demand(base, demand);
                        }
                        if method.name == "sext" {
                            Ty::SInt(target_w)
                        } else if let Ty::SInt(_) = base_ty {
                            Ty::SInt(target_w)
                        } else {
                            Ty::UInt(target_w)
                        }
                    } else {
                        Ty::Error
                    }
                } else {
                    Ty::Error
                }
            }
            // Float conversions. `.to_fp32()` / `.to_bf16()` take no args and
            // widen/narrow/convert into the named float type. `.to_uint<N>()` /
            // `.to_sint<N>()` convert a float to an integer (toward-zero,
            // saturating per the RISC-V profile — see doc/archive/plan_fp_types.md §6).
            "to_fp32" | "to_bf16" => {
                let target = if method.name == "to_fp32" {
                    Ty::FP32
                } else {
                    Ty::BF16
                };
                // fp8 -> fp32 widens exactly; fp8 -> bf16 is also EXACT
                // (≤4-bit significands fit bf16's 8, and both fp8 exponent
                // ranges sit inside bf16's) — implemented as widen-to-f32
                // then narrow, both steps exact.
                // FP4E2M1 joins the same family: widening to f32 is exact
                // (a 2-bit significand fits trivially), and E2M1 -> bf16 is
                // exact for the same reason the fp8 cases are.
                // E8M0 joins this family: `.to_fp32()` yields the SCALE
                // VALUE 2^(e-127), exact for every code.
                if matches!(
                    base_ty,
                    Ty::FP8E4M3
                        | Ty::FP8E5M2
                        | Ty::FP4E2M1
                        | Ty::FP6E2M3
                        | Ty::FP6E3M2
                        | Ty::E8M0
                        | Ty::UE4M3
                ) {
                    return target;
                }
                match &base_ty {
                    Ty::FP32 | Ty::BF16 | Ty::UInt(_) | Ty::SInt(_) | Ty::Bool => {
                        if base_ty == target {
                            self.errors.push(CompileError::general(
                                &format!(
                                    ".{}() on a {} value is a no-op — remove the cast",
                                    method.name,
                                    target.display()
                                ),
                                method.span,
                            ));
                            return Ty::Error;
                        }
                        target
                    }
                    Ty::Todo => Ty::Todo,
                    Ty::Error => Ty::Error,
                    _ => {
                        self.errors.push(CompileError::general(
                            &format!(
                                ".{}() requires a float or integer operand, got {}",
                                method.name,
                                base_ty.display()
                            ),
                            method.span,
                        ));
                        Ty::Error
                    }
                }
            }
            // fp8 conversions: FP32/BF16/integer -> fp8. All routes go
            // through f32 and are provably correctly rounded: BF16->f32 and
            // fp8-relevant integers (far below 2^24) are exact in f32, so
            // the final f32->fp8 RNE is the ONLY rounding. Profile-dependent
            // overflow applies (riscv non-saturating / cuda satfinite).
            // Cross-fp8 (e4m3 <-> e5m2) also composes exactly: the widen is
            // exact, one narrow rounds.
            // `.to_e8m0()` extracts the binary exponent as an MX block
            // scale. Not part of the float-narrowing family above: E8M0 is
            // a scale type, so this floors to a power of two rather than
            // rounding a significand.
            "to_e8m0" => match &base_ty {
                Ty::E8M0 => {
                    self.errors.push(CompileError::general(
                        ".to_e8m0() on an E8M0 value is a no-op — remove the cast",
                        method.span,
                    ));
                    Ty::Error
                }
                t if t.is_float() => Ty::E8M0,
                Ty::Todo => Ty::Todo,
                Ty::Error => Ty::Error,
                _ => {
                    self.errors.push(CompileError::general(
                        &format!(
                            ".to_e8m0() requires a float operand, got {} — an MX \
                                 block scale is the binary exponent of a float value",
                            base_ty.display()
                        ),
                        method.span,
                    ));
                    Ty::Error
                }
            },
            // `.to_ue4m3()` — the NVFP4 block scale. Unlike `.to_e8m0()` it
            // rounds a significand rather than extracting an exponent, which
            // is exactly why an NVFP4 scale is not a power of two.
            "to_ue4m3" => match &base_ty {
                Ty::UE4M3 => {
                    self.errors.push(CompileError::general(
                        ".to_ue4m3() on a UE4M3 value is a no-op — remove the cast",
                        method.span,
                    ));
                    Ty::Error
                }
                t if t.is_float() => Ty::UE4M3,
                Ty::Todo => Ty::Todo,
                Ty::Error => Ty::Error,
                _ => {
                    self.errors.push(CompileError::general(
                        &format!(
                            ".to_ue4m3() requires a float operand, got {} — an NVFP4 \
                             block scale is a rounded magnitude of a float value",
                            base_ty.display()
                        ),
                        method.span,
                    ));
                    Ty::Error
                }
            },
            "to_fp8e4m3" | "to_fp8e5m2" | "to_fp4e2m1" | "to_fp6e2m3" | "to_fp6e3m2" => {
                let target = match method.name.as_str() {
                    "to_fp8e4m3" => Ty::FP8E4M3,
                    "to_fp4e2m1" => Ty::FP4E2M1,
                    "to_fp6e2m3" => Ty::FP6E2M3,
                    "to_fp6e3m2" => Ty::FP6E3M2,
                    _ => Ty::FP8E5M2,
                };
                match &base_ty {
                    t if *t == target => {
                        self.errors.push(CompileError::general(
                            &format!(
                                ".{}() on a {} value is a no-op — remove the cast",
                                method.name,
                                target.display()
                            ),
                            method.span,
                        ));
                        Ty::Error
                    }
                    Ty::FP32
                    | Ty::BF16
                    | Ty::FP8E4M3
                    | Ty::FP8E5M2
                    | Ty::FP4E2M1
                    | Ty::FP6E2M3
                    | Ty::FP6E3M2
                    | Ty::UInt(_)
                    | Ty::SInt(_)
                    | Ty::Bool => target,
                    Ty::Todo => Ty::Todo,
                    Ty::Error => Ty::Error,
                    _ => {
                        self.errors.push(CompileError::general(
                            &format!(
                                ".{}() requires a float or integer operand, got {}",
                                method.name,
                                base_ty.display()
                            ),
                            method.span,
                        ));
                        Ty::Error
                    }
                }
            }
            "to_uint" | "to_sint" => {
                if !base_ty.is_float() && !matches!(base_ty, Ty::Todo | Ty::Error) {
                    self.errors.push(CompileError::general(
                        &format!(
                            ".{}<N>() requires a floating-point operand, got {}",
                            method.name,
                            base_ty.display()
                        ),
                        method.span,
                    ));
                    return Ty::Error;
                }
                if let Some(width_expr) = args.first() {
                    if let Some(w) = self.eval_const_expr(width_expr, local_types) {
                        let target_w = w as u32;
                        if method.name == "to_uint" {
                            Ty::UInt(target_w)
                        } else {
                            Ty::SInt(target_w)
                        }
                    } else {
                        Ty::Error
                    }
                } else {
                    self.errors.push(CompileError::general(
                        &format!(
                            ".{}<N>() requires a width type argument, e.g. .{}<32>()",
                            method.name, method.name
                        ),
                        method.span,
                    ));
                    Ty::Error
                }
            }
            "reverse" => {
                if let Some(chunk_expr) = args.first() {
                    if let Some(chunk) = self.eval_const_expr(chunk_expr, local_types) {
                        let chunk = chunk as u32;
                        if chunk == 0 {
                            self.errors.push(CompileError::general(
                                ".reverse(N) chunk size must be > 0",
                                method.span,
                            ));
                            Ty::Error
                        } else {
                            let base_w = match &base_ty {
                                Ty::UInt(w) | Ty::SInt(w) => *w,
                                Ty::Bool => 1,
                                _ => {
                                    self.errors.push(CompileError::general(
                                        &format!(
                                            ".reverse(N) requires UInt/SInt/Bool base, got {}",
                                            base_ty.display()
                                        ),
                                        method.span,
                                    ));
                                    return Ty::Error;
                                }
                            };
                            if base_w % chunk != 0 {
                                self.errors.push(CompileError::general(
                                    &format!(".reverse({chunk}) requires width divisible by {chunk}, got UInt<{base_w}>"),
                                    method.span,
                                ));
                                Ty::Error
                            } else {
                                base_ty
                            }
                        }
                    } else {
                        Ty::Error
                    }
                } else {
                    self.errors.push(CompileError::general(
                        ".reverse(N) requires a chunk size argument",
                        method.span,
                    ));
                    Ty::Error
                }
            }
            // Vec reduction + predicate methods (plan_vec_methods.md v1, PR #1 subset).
            // `item` is the per-iteration element, `index` is the position (UInt<clog2(N)>).
            // Both are injected into the predicate's local scope during checking.
            "any" | "all" | "count" | "contains" | "reduce_or" | "reduce_and" | "reduce_xor"
            | "find_first" => {
                let (elem_ty, n) = match &base_ty {
                    Ty::Vec(inner, count) => ((**inner).clone(), *count),
                    _ => {
                        self.errors.push(CompileError::general(
                            &format!(
                                "`.{}(...)` requires a Vec<T,N> receiver, got {}",
                                method.name,
                                base_ty.display()
                            ),
                            method.span,
                        ));
                        return Ty::Error;
                    }
                };
                if n == 0 {
                    self.errors.push(CompileError::general(
                        &format!(
                            "`.{}(...)` on a zero-length Vec has no meaningful result",
                            method.name
                        ),
                        method.span,
                    ));
                    return Ty::Error;
                }
                let idx_w = crate::width::index_width(n as u64);
                let pred_needed = !matches!(
                    method.name.as_str(),
                    "reduce_or" | "reduce_and" | "reduce_xor" | "contains"
                );

                if pred_needed {
                    if args.len() != 1 {
                        self.errors.push(CompileError::general(
                            &format!(
                                "`.{}(pred)` takes exactly 1 argument (the predicate)",
                                method.name
                            ),
                            method.span,
                        ));
                        return Ty::Error;
                    }
                    // Inject item/index into the predicate's scope.
                    let mut pred_scope = local_types.clone();
                    // Shadow warnings: user-declared signals with these names.
                    for n in ["item", "index"] {
                        if local_types.contains_key(n) {
                            self.warnings.push(CompileWarning {
                                message: format!(
                                    "Vec method predicate binder `{}` shadows an enclosing signal with the same name — rename the outer signal to avoid confusion",
                                    n),
                                span: method.span,
                            });
                        }
                    }
                    pred_scope.insert("item".to_string(), elem_ty.clone());
                    pred_scope.insert("index".to_string(), Ty::UInt(idx_w));
                    let pred_ty = self.resolve_expr_type(&args[0], module_name, &pred_scope);
                    if !matches!(pred_ty, Ty::Bool | Ty::UInt(1)) && pred_ty != Ty::Error {
                        self.errors.push(CompileError::general(
                            &format!(
                                "`.{}` predicate must be Bool, got {}",
                                method.name,
                                pred_ty.display()
                            ),
                            args[0].span,
                        ));
                        return Ty::Error;
                    }
                } else if matches!(method.name.as_str(), "contains") {
                    if args.len() != 1 {
                        self.errors.push(CompileError::general(
                            "`.contains(x)` takes exactly 1 argument",
                            method.span,
                        ));
                        return Ty::Error;
                    }
                    let arg_ty = self.resolve_expr_type(&args[0], module_name, local_types);
                    // Basic element-type compatibility (same kind + width).
                    let compatible = match (&elem_ty, &arg_ty) {
                        (Ty::UInt(a), Ty::UInt(b)) | (Ty::SInt(a), Ty::SInt(b)) => a == b,
                        (Ty::Bool, Ty::Bool) => true,
                        _ => elem_ty == arg_ty,
                    };
                    if !compatible && arg_ty != Ty::Error && elem_ty != Ty::Error {
                        self.errors.push(CompileError::general(
                            &format!("`.contains(x)` argument type `{}` doesn't match Vec element type `{}`",
                                arg_ty.display(), elem_ty.display()),
                            args[0].span,
                        ));
                        return Ty::Error;
                    }
                } else {
                    // reduce_or/and/xor: no argument
                    if !args.is_empty() {
                        self.errors.push(CompileError::general(
                            &format!("`.{}()` takes no arguments", method.name),
                            method.span,
                        ));
                        return Ty::Error;
                    }
                }

                match method.name.as_str() {
                    "any" | "all" | "contains" => Ty::Bool,
                    "find_first" => {
                        // Synthesized struct { found: Bool; index: UInt<idx_w> }.
                        // Name is unique per idx_w; the typechecker's struct-field
                        // lookup has a targeted fallback for this prefix, so no
                        // entry needs to live in symbols.globals.
                        Ty::Struct(format!("__ArchFindResult_{}", idx_w))
                    }
                    "count" => {
                        // clog2(N+1) for popcount result width.
                        let w = crate::width::index_width((n + 1) as u64);
                        Ty::UInt(w)
                    }
                    "reduce_or" | "reduce_and" | "reduce_xor" => {
                        // Returns a value of the element's width (or Bool if element is Bool).
                        match &elem_ty {
                            Ty::Bool => Ty::Bool,
                            Ty::UInt(w) => Ty::UInt(*w),
                            Ty::SInt(w) => Ty::SInt(*w),
                            _ => {
                                self.errors.push(CompileError::general(
                                    &format!(
                                        "`.{}()` requires UInt/SInt/Bool element type, got `{}`",
                                        method.name,
                                        elem_ty.display()
                                    ),
                                    method.span,
                                ));
                                return Ty::Error;
                            }
                        }
                    }
                    _ => unreachable!(),
                }
            }
            _ => Ty::Error,
        }
    }
    /// Detects expressions where ARCH and SV precedence differ and the user
    /// has not added parentheses. Specifically: bitwise ops (`&`, `|`, `^`)
    /// mixed with comparison ops (`==`, `!=`, `<`, `>`, `<=`, `>=`) as children.
    pub(crate) fn check_precedence_ambiguity(
        &mut self,
        op: BinOp,
        lhs: &Expr,
        rhs: &Expr,
        span: Span,
    ) {
        let is_bitwise = matches!(op, BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor);
        let is_comparison = matches!(
            op,
            BinOp::Eq | BinOp::Neq | BinOp::Lt | BinOp::Gt | BinOp::Lte | BinOp::Gte
        );

        // Case 1: comparison with unparenthesized bitwise child
        // e.g. `a & b == c` — ARCH parses as (a & b) == c, SV parses as a & (b == c)
        if is_comparison {
            for child in [lhs, rhs] {
                if let ExprKind::Binary(child_op, _, _) = &child.kind {
                    if matches!(child_op, BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor)
                        && !child.parenthesized
                    {
                        self.errors.push(CompileError::general(
                            &format!(
                                "ambiguous precedence: bitwise '{}' inside comparison '{}' — add parentheses (ARCH and SystemVerilog parse this differently)",
                                child_op, op
                            ),
                            span,
                        ));
                    }
                }
            }
        }

        // Case 2: bitwise with unparenthesized comparison child
        // e.g. `a == b & c` — ARCH parses as a == (b & c), SV parses as (a == b) & c
        if is_bitwise {
            for child in [lhs, rhs] {
                if let ExprKind::Binary(child_op, _, _) = &child.kind {
                    if matches!(
                        child_op,
                        BinOp::Eq | BinOp::Neq | BinOp::Lt | BinOp::Gt | BinOp::Lte | BinOp::Gte
                    ) && !child.parenthesized
                    {
                        self.errors.push(CompileError::general(
                            &format!(
                                "ambiguous precedence: comparison '{}' inside bitwise '{}' — add parentheses (ARCH and SystemVerilog parse this differently)",
                                child_op, op
                            ),
                            span,
                        ));
                    }
                }
            }
        }
    }

    fn binop_result_type(&mut self, op: BinOp, lt: &Ty, rt: &Ty, _span: Span) -> Ty {
        if *lt == Ty::Todo || *rt == Ty::Todo {
            return Ty::Todo;
        }
        if *lt == Ty::Error || *rt == Ty::Error {
            return Ty::Error;
        }

        // A block is not a number. OCP MX §6 defines exactly ONE operation on
        // blocks — the dot product — and no add, multiply, or compare. Without
        // this guard `a + b` would fall through to the INTEGER arms below and
        // silently add two packed {scale, elements} words, which denotes
        // nothing at all: it would carry element overflow into the scale field.
        if matches!(lt, Ty::ScaledVec(..)) || matches!(rt, Ty::ScaledVec(..)) {
            // `==` / `!=` ARE allowed: they are a bit compare on the packed
            // storage word, exactly as they already are for `Vec` and struct
            // (both lower to a plain SV `==`). Without them no formal property
            // or testbench check could mention a block at all.
            //
            // NOTE the semantics, which differ from `Vec<UInt<N>,K>`: this is
            // ENCODING equality, not value equality. Equal bits always mean
            // equal values, but unequal bits do NOT mean unequal values — the
            // same numbers can be encoded with a different (scale, element)
            // split, and a NaN block (scale 0xFF) ignores its element bits on
            // load per the spec's decision #4.
            if matches!(op, BinOp::Eq | BinOp::Neq) {
                if lt != rt {
                    self.errors.push(CompileError::general(
                        &format!(
                            "block comparison `{}` requires matching types, got {} and {}",
                            op,
                            lt.display(),
                            rt.display()
                        ),
                        _span,
                    ));
                    return Ty::Error;
                }
                return Ty::Bool;
            }
            let blk = if matches!(lt, Ty::ScaledVec(..)) {
                lt
            } else {
                rt
            };
            // Everything else — arithmetic and ORDERED compares. Ordered
            // compares are refused for the same reason as arithmetic: `<` on
            // packed {scale, elements} words compares encodings, and an
            // encoding order is not a value order.
            self.errors.push(CompileError::general(
                &format!(
                    "operator `{}` is not supported on {} — a block-scaled vector has no \
                     arithmetic or ordering in the OCP MX spec (only the block dot \
                     product); `==` / `!=` are available as an encoding compare. Use \
                     `scaled_dequantize(...)` to obtain `Vec<FP32, N>`, compute there, \
                     and `scaled_quantize(...)` to come back",
                    op,
                    blk.display()
                ),
                _span,
            ));
            return Ty::Error;
        }

        // Floating-point operands: comparisons → Bool; `+ - *` → the same float
        // type (no widening). The two operands must be the identical float type;
        // there is no implicit float conversion (use `.to_fp32()`/`.to_bf16()`).
        // E8M0 is a SCALE type, not a number you compute with. It is not a
        // float, so without this it would fall through to the INTEGER
        // arithmetic arms below and silently add exponent CODES — e.g.
        // 2^3 + 2^5 becoming "code 130", which denotes nothing. Convert to
        // FP32 to compute.
        if matches!(lt, Ty::E8M0 | Ty::UE4M3) || matches!(rt, Ty::E8M0 | Ty::UE4M3) {
            let (name, value) = if matches!(lt, Ty::UE4M3) || matches!(rt, Ty::UE4M3) {
                ("UE4M3", "the scale value")
            } else {
                ("E8M0", "the scale value 2^(e-127)")
            };
            self.errors.push(CompileError::general(
                &format!(
                    "operator `{}` is not supported on {} — it is a block \
                     SCALE type, not an arithmetic type. Use `.to_fp32()` to \
                     obtain {} and compute on that",
                    op, name, value
                ),
                _span,
            ));
            return Ty::Error;
        }
        if lt.is_float() || rt.is_float() {
            // Render the real operator (`/`, `%`, `<<`, …) for the diagnostics
            // below, including the unsupported-op arm — never a `<op>` placeholder.
            let sym = op.to_string();
            match op {
                BinOp::Eq | BinOp::Neq | BinOp::Lt | BinOp::Gt | BinOp::Lte | BinOp::Gte => {
                    // Inside `assert<bound_err>` the comparison is over ℝ
                    // (spec-level), so cross-format compares are fine.
                    if lt != rt && !self.in_bound_err {
                        self.errors.push(CompileError::general(
                            &format!(
                                "floating-point comparison `{sym}` requires matching types, got {} and {}",
                                lt.display(), rt.display()
                            ),
                            _span,
                        ));
                        return Ty::Error;
                    }
                    // Storage-only formats are carriers with no operators —
                    // spec §3.9. Refuse a compare here, with a span, rather
                    // than letting each backend interpolate an `arch_<tag>_lt`
                    // / `arch_<tag>_eq` that nothing defines — those failures
                    // surface in Verilator / z3 / g++ with no source location.
                    // (E8M0 is already caught by the gate above, so this arm
                    // only reaches genuine storage-only floats here.)
                    let carrier = if lt.is_float() { &lt } else { &rt };
                    if !carrier.is_float_arith() {
                        self.errors.push(CompileError::general(
                            &format!(
                                "operator `{sym}` is not supported on {} — it is a storage-only \
                                 float format (conversions and literals only). Convert with \
                                 `.to_fp32()`, compute, then convert back",
                                carrier.display()
                            ),
                            _span,
                        ));
                        return Ty::Error;
                    }
                    return Ty::Bool;
                }
                BinOp::Add | BinOp::Sub | BinOp::Mul => {
                    if lt != rt && !self.in_bound_err {
                        self.errors.push(CompileError::general(
                            &format!(
                                "type mismatch in floating-point `{sym}`: {} vs {} (no implicit float conversion; use .to_fp32()/.to_bf16())",
                                lt.display(), rt.display()
                            ),
                            _span,
                        ));
                        return Ty::Error;
                    }
                    // Storage-only formats are carriers with no operators.
                    // Refuse here, with a span, rather than letting each
                    // backend interpolate an `arch_<tag>_add` that nothing
                    // defines — those failures surface in Verilator / z3 /
                    // g++ with no source location at all.
                    let carrier = if lt.is_float() { &lt } else { &rt };
                    if !carrier.is_float_arith() {
                        self.errors.push(CompileError::general(
                            &format!(
                                "operator `{sym}` is not supported on {} — it is a storage-only \
                                 float format (conversions and literals only). Convert with \
                                 `.to_fp32()`, compute, then convert back",
                                carrier.display()
                            ),
                            _span,
                        ));
                        return Ty::Error;
                    }
                    return lt.clone();
                }
                _ => {
                    self.errors.push(CompileError::general(
                        &format!(
                            "operator `{sym}` is not supported on floating-point type {} (v1 supports + - * and comparisons; use fma() for fused multiply-add)",
                            if lt.is_float() { lt.display() } else { rt.display() }
                        ),
                        _span,
                    ));
                    return Ty::Error;
                }
            }
        }

        match op {
            BinOp::Eq | BinOp::Neq | BinOp::Lt | BinOp::Gt | BinOp::Lte | BinOp::Gte => Ty::Bool,
            BinOp::And | BinOp::Or | BinOp::Implies | BinOp::ImpliesNext => Ty::Bool,
            BinOp::Add | BinOp::Sub => {
                let lw = lt.width().unwrap_or(1);
                let rw = rt.width().unwrap_or(1);
                let w = lw.max(rw) + 1;
                if matches!(lt, Ty::SInt(_)) || matches!(rt, Ty::SInt(_)) {
                    Ty::SInt(w)
                } else {
                    Ty::UInt(w)
                }
            }
            BinOp::AddWrap | BinOp::SubWrap => {
                let lw = lt.width().unwrap_or(1);
                let rw = rt.width().unwrap_or(1);
                let w = lw.max(rw);
                if matches!(lt, Ty::SInt(_)) || matches!(rt, Ty::SInt(_)) {
                    Ty::SInt(w)
                } else {
                    Ty::UInt(w)
                }
            }
            BinOp::Mul => {
                let lw = lt.width().unwrap_or(1);
                let rw = rt.width().unwrap_or(1);
                if matches!(lt, Ty::SInt(_)) || matches!(rt, Ty::SInt(_)) {
                    Ty::SInt(lw + rw)
                } else {
                    Ty::UInt(lw + rw)
                }
            }
            BinOp::MulWrap => {
                let lw = lt.width().unwrap_or(1);
                let rw = rt.width().unwrap_or(1);
                let w = lw.max(rw);
                if matches!(lt, Ty::SInt(_)) || matches!(rt, Ty::SInt(_)) {
                    Ty::SInt(w)
                } else {
                    Ty::UInt(w)
                }
            }
            BinOp::Div | BinOp::Mod => lt.clone(),
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
                // Bool is UInt<1>; bitwise ops on two 1-bit types stay Bool.
                let lw = lt.width().unwrap_or(1);
                let rw = rt.width().unwrap_or(1);
                if lw.max(rw) == 1 {
                    Ty::Bool
                } else {
                    Ty::UInt(lw.max(rw))
                }
            }
            BinOp::Shl | BinOp::Shr => lt.clone(),
        }
    }

    fn eval_const_expr(&self, expr: &Expr, local_types: &HashMap<String, Ty>) -> Option<u64> {
        match &expr.kind {
            ExprKind::Literal(LitKind::Dec(v)) => Some(*v),
            ExprKind::Literal(LitKind::Hex(v)) => Some(*v),
            ExprKind::Literal(LitKind::Bin(v)) => Some(*v),
            ExprKind::Literal(LitKind::Sized(_, v)) => Some(*v),
            ExprKind::Ident(name) => {
                // Resolve local params in the current construct before
                // consulting the whole source. Multiple unrelated modules can
                // legitimately use the same local-param name with different
                // values.
                if let Some(p) = self.active_params.iter().find(|p| p.name.name == *name) {
                    if let Some(default) = &p.default {
                        return self.eval_const_expr(default, local_types);
                    }
                }

                // Legacy fallback for contexts that do not enter a construct
                // scope, such as package-level scans.
                for item in &self.source.items {
                    if let Item::Module(m) = item {
                        for p in &m.params {
                            if p.name.name == *name {
                                if let Some(default) = &p.default {
                                    return self.eval_const_expr(default, local_types);
                                }
                            }
                        }
                    }
                }
                None
            }
            ExprKind::Binary(BinOp::Add, lhs, rhs) => {
                let l = self.eval_const_expr(lhs, local_types)?;
                let r = self.eval_const_expr(rhs, local_types)?;
                Some(l + r)
            }
            ExprKind::Binary(BinOp::Sub, lhs, rhs) => {
                let l = self.eval_const_expr(lhs, local_types)?;
                let r = self.eval_const_expr(rhs, local_types)?;
                Some(l.wrapping_sub(r))
            }
            ExprKind::Binary(BinOp::Mul, lhs, rhs) => {
                let l = self.eval_const_expr(lhs, local_types)?;
                let r = self.eval_const_expr(rhs, local_types)?;
                Some(l * r)
            }
            ExprKind::Binary(BinOp::Div, lhs, rhs) => {
                let l = self.eval_const_expr(lhs, local_types)?;
                let r = self.eval_const_expr(rhs, local_types)?;
                if r == 0 {
                    None
                } else {
                    Some(l / r)
                }
            }
            ExprKind::Binary(BinOp::Mod, lhs, rhs) => {
                let l = self.eval_const_expr(lhs, local_types)?;
                let r = self.eval_const_expr(rhs, local_types)?;
                if r == 0 {
                    None
                } else {
                    Some(l % r)
                }
            }
            ExprKind::Clog2(arg) => {
                let v = self.eval_const_expr(arg, local_types)?;
                if v <= 1 {
                    Some(1)
                } else {
                    Some(64 - (v - 1).leading_zeros() as u64)
                }
            }
            _ => None,
        }
    }

    fn eval_const_expr_i64(&self, expr: &Expr, local_types: &HashMap<String, Ty>) -> Option<i64> {
        match &expr.kind {
            ExprKind::Literal(LitKind::Dec(v))
            | ExprKind::Literal(LitKind::Hex(v))
            | ExprKind::Literal(LitKind::Bin(v))
            | ExprKind::Literal(LitKind::Sized(_, v)) => i64::try_from(*v).ok(),
            ExprKind::Ident(name) => {
                if let Some(p) = self.active_params.iter().find(|p| p.name.name == *name) {
                    if let Some(default) = &p.default {
                        return self.eval_const_expr_i64(default, local_types);
                    }
                }

                for item in &self.source.items {
                    if let Item::Module(m) = item {
                        for p in &m.params {
                            if p.name.name == *name {
                                if let Some(default) = &p.default {
                                    return self.eval_const_expr_i64(default, local_types);
                                }
                            }
                        }
                    }
                }
                None
            }
            ExprKind::Unary(UnaryOp::Neg, inner) => {
                self.eval_const_expr_i64(inner, local_types)?.checked_neg()
            }
            ExprKind::Binary(BinOp::Add, lhs, rhs) => self
                .eval_const_expr_i64(lhs, local_types)?
                .checked_add(self.eval_const_expr_i64(rhs, local_types)?),
            ExprKind::Binary(BinOp::Sub, lhs, rhs) => self
                .eval_const_expr_i64(lhs, local_types)?
                .checked_sub(self.eval_const_expr_i64(rhs, local_types)?),
            ExprKind::Binary(BinOp::Mul, lhs, rhs) => self
                .eval_const_expr_i64(lhs, local_types)?
                .checked_mul(self.eval_const_expr_i64(rhs, local_types)?),
            ExprKind::Binary(BinOp::Div, lhs, rhs) => {
                let l = self.eval_const_expr_i64(lhs, local_types)?;
                let r = self.eval_const_expr_i64(rhs, local_types)?;
                if r == 0 {
                    None
                } else {
                    l.checked_div(r)
                }
            }
            ExprKind::Binary(BinOp::Mod, lhs, rhs) => {
                let l = self.eval_const_expr_i64(lhs, local_types)?;
                let r = self.eval_const_expr_i64(rhs, local_types)?;
                if r == 0 {
                    None
                } else {
                    l.checked_rem(r)
                }
            }
            ExprKind::Clog2(arg) => {
                let v = self.eval_const_expr_i64(arg, local_types)?;
                if v <= 1 {
                    Some(1)
                } else {
                    Some((64 - ((v as u64) - 1).leading_zeros()) as i64)
                }
            }
            _ => None,
        }
    }

    fn resolve_param_sized_literal_width(
        &mut self,
        name: &str,
        expr: &Expr,
        local_types: &HashMap<String, Ty>,
    ) -> Option<u32> {
        match self.eval_const_expr_i64(
            &Expr::new(ExprKind::Ident(name.to_string()), expr.span),
            local_types,
        ) {
            Some(width) if width > 0 => Some(width as u32),
            Some(width) => {
                self.errors.push(CompileError::General {
                    message: format!(
                        "sized literal width param `{name}` must be greater than zero, got {width}"
                    ),
                    span: crate::diagnostics::span_to_source_span(expr.span),
                });
                None
            }
            None => {
                self.errors.push(CompileError::General {
                    message: format!(
                        "sized literal width param `{name}` must resolve to a positive integer constant"
                    ),
                    span: crate::diagnostics::span_to_source_span(expr.span),
                });
                None
            }
        }
    }

    // ── CDC helpers ────────────────────────────────────────────────────────

    /// Check CDC violations across an instance boundary.
    /// Phase 2a RDC: data-path reset-domain crossing detection.
    ///
    /// Sync and reset-none flops are *transparent* for propagation
    /// (originate no domain, just forward whatever async domains reach
    /// their data input). The strict textbook rule: a flop downstream
    /// of an async-reset flop must itself be async-reset by the SAME
    /// signal — sync and reset-none flops can't gate their data input
    /// on the source's async reset event, so they capture mid-deassert
    /// transients and propagate metastability downstream.
    ///
    ///   reach[f] = { f.reset } if f.reset_kind == Async
    ///            = ⋃ reach[srcs] over data-flow sources otherwise
    ///   violation:
    ///     f.Async        and any reach[src] contains a domain ≠ f.reset
    ///     f.Sync         and reach[f] is non-empty
    ///     f.None         and reach[f] is non-empty
    pub(crate) fn check_rdc_phase2a(&mut self, m: &ModuleDecl) {
        use std::collections::HashSet;

        // 1. Build flop info (reset signal name + kind) for every flop in
        //    the module. Both inline `reg` decls and `port reg` decls
        //    participate. Flops carry a span we point at on violation.
        //    `guard_sig` is the optional `guard <NAME>` annotation (issue
        //    #260) — recognized as a flop-granular RDC waiver when the
        //    guard signal is itself async-reset on the same domain whose
        //    crossing would otherwise be flagged.
        struct FlopInfo {
            reset_sig: Option<String>,
            reset_kind: Option<ResetKind>,
            decl_span: crate::lexer::Span,
            guard_sig: Option<String>,
        }

        let async_resets: HashSet<String> = m
            .ports
            .iter()
            .filter_map(|p| {
                if let TypeExpr::Reset(ResetKind::Async, _) = &p.ty {
                    Some(p.name.name.clone())
                } else {
                    None
                }
            })
            .collect();
        let sync_resets: HashSet<String> = m
            .ports
            .iter()
            .filter_map(|p| {
                if let TypeExpr::Reset(ResetKind::Sync, _) = &p.ty {
                    Some(p.name.name.clone())
                } else {
                    None
                }
            })
            .collect();
        let kind_of_reset = |sig: &str| -> Option<ResetKind> {
            if async_resets.contains(sig) {
                Some(ResetKind::Async)
            } else if sync_resets.contains(sig) {
                Some(ResetKind::Sync)
            } else {
                None
            }
        };

        let mut flop_info: HashMap<String, FlopInfo> = HashMap::new();
        let extract_reset_sig = |r: &RegReset| -> Option<String> {
            match r {
                RegReset::None => None,
                RegReset::Explicit(s, _, _, _) => Some(s.name.clone()),
                RegReset::Inherit(s, _) => Some(s.name.clone()),
            }
        };
        for item in &m.body {
            if let ModuleBodyItem::RegDecl(rd) = item {
                let sig = extract_reset_sig(&rd.reset);
                let kind = sig.as_deref().and_then(kind_of_reset);
                flop_info.insert(
                    rd.name.name.clone(),
                    FlopInfo {
                        reset_sig: sig,
                        reset_kind: kind,
                        decl_span: rd.name.span,
                        guard_sig: rd.guard.as_ref().map(|g| g.name.clone()),
                    },
                );
            }
        }
        for p in &m.ports {
            if let Some(ri) = &p.reg_info {
                let sig = extract_reset_sig(&ri.reset);
                let kind = sig.as_deref().and_then(kind_of_reset);
                flop_info.insert(
                    p.name.name.clone(),
                    FlopInfo {
                        reset_sig: sig,
                        reset_kind: kind,
                        decl_span: p.name.span,
                        guard_sig: ri.guard.as_ref().map(|g| g.name.clone()),
                    },
                );
            }
        }
        // Fast path: if no async-reset flops exist, no domain originated,
        // no violation possible. Skip the heavier work.
        let any_async = flop_info
            .values()
            .any(|fi| matches!(fi.reset_kind, Some(ResetKind::Async)));
        if !any_async {
            return;
        }

        let flop_set: HashSet<String> = flop_info.keys().cloned().collect();

        // 2. Build let-binding transitive flop reads. A `let x = expr;` is
        //    a combinational wire; if `expr` reads flop r, then any
        //    consumer reading `x` is effectively reading r.
        let lets: Vec<&LetBinding> = m
            .body
            .iter()
            .filter_map(|i| {
                if let ModuleBodyItem::LetBinding(l) = i {
                    Some(l)
                } else {
                    None
                }
            })
            .collect();
        let let_names: HashSet<String> = lets.iter().map(|l| l.name.name.clone()).collect();
        let mut let_deps: HashMap<String, HashSet<String>> = HashMap::new();
        for l in &lets {
            let mut reads = HashSet::new();
            Self::collect_expr_reads(&l.value, &mut reads);
            let direct: HashSet<String> = reads.intersection(&flop_set).cloned().collect();
            let_deps.insert(l.name.name.clone(), direct);
        }
        // Fixpoint: expand let-of-let.
        let mut changed = true;
        while changed {
            changed = false;
            for l in &lets {
                let mut reads = HashSet::new();
                Self::collect_expr_reads(&l.value, &mut reads);
                let mut to_add: HashSet<String> = HashSet::new();
                for r in &reads {
                    if let_names.contains(r) {
                        if let Some(deps) = let_deps.get(r) {
                            to_add.extend(deps.iter().cloned());
                        }
                    }
                }
                let entry = let_deps.get_mut(&l.name.name).unwrap();
                let before = entry.len();
                entry.extend(to_add);
                if entry.len() != before {
                    changed = true;
                }
            }
        }

        // 3. Build per-flop data-flow deps: for each `dst <= rhs` in any
        //    seq block, collect rhs reads; flops feed directly, lets feed
        //    transitively via let_deps.
        let mut flop_deps: HashMap<String, HashSet<String>> = HashMap::new();
        for f in &flop_set {
            flop_deps.insert(f.clone(), HashSet::new());
        }

        fn walk_seq_assigns(
            stmts: &[Stmt],
            flop_set: &HashSet<String>,
            let_names: &HashSet<String>,
            let_deps: &HashMap<String, HashSet<String>>,
            flop_deps: &mut HashMap<String, HashSet<String>>,
        ) {
            for s in stmts {
                match s {
                    Stmt::Assign(a) => {
                        if let ExprKind::Ident(target) = &a.target.kind {
                            if flop_set.contains(target) {
                                let mut reads = HashSet::new();
                                TypeChecker::collect_expr_reads(&a.value, &mut reads);
                                let entry = flop_deps.get_mut(target).unwrap();
                                for r in reads {
                                    if flop_set.contains(&r) {
                                        entry.insert(r);
                                    } else if let_names.contains(&r) {
                                        if let Some(d) = let_deps.get(&r) {
                                            entry.extend(d.iter().cloned());
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Stmt::IfElse(ie) => {
                        walk_seq_assigns(&ie.then_stmts, flop_set, let_names, let_deps, flop_deps);
                        walk_seq_assigns(&ie.else_stmts, flop_set, let_names, let_deps, flop_deps);
                    }
                    Stmt::Match(mm) => {
                        for arm in &mm.arms {
                            walk_seq_assigns(&arm.body, flop_set, let_names, let_deps, flop_deps);
                        }
                    }
                    Stmt::For(f) => {
                        walk_seq_assigns(&f.body, flop_set, let_names, let_deps, flop_deps);
                    }
                    _ => {}
                }
            }
        }
        for item in &m.body {
            if let ModuleBodyItem::RegBlock(rb) = item {
                walk_seq_assigns(&rb.stmts, &flop_set, &let_names, &let_deps, &mut flop_deps);
            }
        }

        // 4. Compute reach via fixpoint.
        //    - Async flops: reach is fixed at { self.reset }.
        //    - Sync/None flops: reach = ⋃ reach[deps].
        let mut reach: HashMap<String, HashSet<String>> = HashMap::new();
        for (name, info) in &flop_info {
            let mut s = HashSet::new();
            if matches!(info.reset_kind, Some(ResetKind::Async)) {
                if let Some(sig) = &info.reset_sig {
                    s.insert(sig.clone());
                }
            }
            reach.insert(name.clone(), s);
        }
        let mut changed = true;
        while changed {
            changed = false;
            for (name, info) in &flop_info {
                if matches!(info.reset_kind, Some(ResetKind::Async)) {
                    continue;
                }
                let deps = flop_deps.get(name).cloned().unwrap_or_default();
                let mut new_reach: HashSet<String> = HashSet::new();
                for src in &deps {
                    if let Some(r) = reach.get(src) {
                        new_reach.extend(r.iter().cloned());
                    }
                }
                let cur = reach.get_mut(name).unwrap();
                if cur != &new_reach {
                    *cur = new_reach;
                    changed = true;
                }
            }
        }

        // 5. Detect violations and emit diagnostics. Sort domain names in
        //    error messages for deterministic output across HashSet iteration.
        let mut sorted_flops: Vec<&String> = flop_info.keys().collect();
        sorted_flops.sort();
        for name in sorted_flops {
            let info = &flop_info[name];
            let deps = flop_deps.get(name).cloned().unwrap_or_default();
            match (&info.reset_sig, info.reset_kind) {
                (Some(my_reset), Some(ResetKind::Async)) => {
                    // Async flop: any source reaching a foreign domain is a violation.
                    let mut foreign: Vec<String> = Vec::new();
                    for src in &deps {
                        if let Some(r) = reach.get(src) {
                            for d in r {
                                if d != my_reset && !foreign.contains(d) {
                                    foreign.push(d.clone());
                                }
                            }
                        }
                    }
                    if !foreign.is_empty() {
                        foreign.sort();
                        self.errors.push(CompileError::general(
                            &format!(
                                "RDC violation: register `{name}` is reset by async signal \
                                 `{my_reset}` but its data input transitively reads from \
                                 register(s) reset by async signal(s) {} — async reset \
                                 domains cannot be crossed without a `synchronizer kind reset`.",
                                foreign
                                    .iter()
                                    .map(|d| format!("`{d}`"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                            info.decl_span,
                        ));
                    }
                }
                _ => {
                    // Sync / None flop: any async reach is a violation.
                    // The clock-edge capture isn't gated on the upstream's
                    // async reset event, so mid-deassert transients land
                    // in this flop and metastability propagates downstream.
                    let r = reach.get(name).cloned().unwrap_or_default();
                    if !r.is_empty() {
                        // Issue #260: `guard VALID_SIG` waiver — when the
                        // flop carries a guard annotation AND the guard
                        // signal is itself async-reset, downstream readers
                        // structurally gate the data on the guard, so the
                        // metastability hazard is contained without
                        // requiring this flop to be reset. The guard's
                        // async-reset domain must cover all reach domains
                        // for the waiver to apply (the guard goes off in
                        // those domains, gating the unreset data).
                        let waived_by_guard = info.guard_sig.as_ref().and_then(|g| {
                            let gi = flop_info.get(g)?;
                            if !matches!(gi.reset_kind, Some(ResetKind::Async)) {
                                return None;
                            }
                            let g_reset = gi.reset_sig.as_ref()?;
                            // Every reach domain must equal the guard's
                            // reset signal — otherwise the guard doesn't
                            // protect the foreign domain(s) we cross.
                            if r.iter().all(|d| d == g_reset) {
                                Some((g.clone(), g_reset.clone()))
                            } else {
                                None
                            }
                        });
                        if waived_by_guard.is_some() {
                            continue;
                        }

                        let mut domains: Vec<String> = r.into_iter().collect();
                        domains.sort();
                        let kind_label = match info.reset_kind {
                            Some(ResetKind::Sync) => "sync-reset",
                            None => "reset-none",
                            Some(ResetKind::Async) => unreachable!(),
                        };
                        let domain_phrase = if domains.len() == 1 {
                            format!("async reset domain `{}`", domains[0])
                        } else {
                            format!(
                                "multiple async reset domains ({})",
                                domains
                                    .iter()
                                    .map(|d| format!("`{d}`"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        };
                        // Hint about the issue-#260 waiver path when the
                        // user has a guard but it doesn't qualify (so they
                        // can fix the guard's reset rather than reaching
                        // for `pragma rdc_safe`).
                        let guard_hint = match (
                            &info.guard_sig,
                            info.guard_sig.as_ref().and_then(|g| flop_info.get(g)),
                        ) {
                            (Some(g), Some(gi))
                                if !matches!(gi.reset_kind, Some(ResetKind::Async)) =>
                            {
                                format!(" (Note: `guard {g}` is present but `{g}` is not async-reset, so the guard waiver does not apply.)")
                            }
                            (Some(g), None) => {
                                format!(" (Note: `guard {g}` is present but `{g}` is not a register in this module, so the guard waiver does not apply.)")
                            }
                            _ => String::new(),
                        };
                        self.errors.push(CompileError::general(
                            &format!(
                                "RDC violation: {kind_label} register `{name}` captures data \
                                 reaching from {domain_phrase}. The clock-edge capture is not \
                                 gated on the upstream's async reset event, so mid-deassert \
                                 transients metastabilise and propagate downstream. Either \
                                 reset `{name}` async-by the same signal, or insert a \
                                 `synchronizer kind reset` upstream, or annotate `{name}` \
                                 with `guard <VALID_SIG>` where `<VALID_SIG>` is async-reset.{guard_hint}"
                            ),
                            info.decl_span,
                        ));
                    }
                }
            }
        }

        // ── Phase 2b: clock-gating cell enable must not see async reach ──
        // Per article-3 hazard: an async-reset flop driving a `clkgate`
        // enable (or any logic that derives the enable) causes the gate
        // to glitch on async reset events, producing partial/glitchy
        // clock pulses on `clk_out`. Walk every inst whose target
        // construct is a `clkgate` and compute reach for the parent-side
        // signal driving its `enable` port. Non-empty → violation.
        let clkgate_constructs: HashSet<String> = self
            .source
            .items
            .iter()
            .filter_map(|it| {
                if let Item::Clkgate(c) = it {
                    Some(c.name.name.clone())
                } else {
                    None
                }
            })
            .collect();
        if !clkgate_constructs.is_empty() {
            let reach_for_signal = |sig: &Expr| -> HashSet<String> {
                let mut reads = HashSet::new();
                Self::collect_expr_reads(sig, &mut reads);
                let mut acc: HashSet<String> = HashSet::new();
                for r in &reads {
                    if let Some(rr) = reach.get(r) {
                        acc.extend(rr.iter().cloned());
                    }
                    if let Some(ld) = let_deps.get(r) {
                        for f in ld {
                            if let Some(rr) = reach.get(f) {
                                acc.extend(rr.iter().cloned());
                            }
                        }
                    }
                }
                acc
            };
            for item in &m.body {
                if let ModuleBodyItem::Inst(inst) = item {
                    if !clkgate_constructs.contains(&inst.module_name.name) {
                        continue;
                    }
                    for conn in &inst.connections {
                        if conn.port_name.name != "enable" {
                            continue;
                        }
                        let domains = reach_for_signal(&conn.signal);
                        if !domains.is_empty() {
                            let mut sorted: Vec<String> = domains.into_iter().collect();
                            sorted.sort();
                            let domain_phrase = if sorted.len() == 1 {
                                format!("async reset domain `{}`", sorted[0])
                            } else {
                                format!(
                                    "async reset domains ({})",
                                    sorted
                                        .iter()
                                        .map(|d| format!("`{d}`"))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                )
                            };
                            self.errors.push(CompileError::general(
                                &format!(
                                    "RDC violation: clkgate `{}` (instance of `{}`) has its \
                                     `enable` driven by logic in {domain_phrase}. The async \
                                     reset event causes `enable` to glitch, producing partial \
                                     clock pulses on the gated output. Drive `enable` from a \
                                     synchronously-clean source (a flop reset by the gated \
                                     clock's domain reset, or via a `synchronizer kind reset`).",
                                    inst.name.name, inst.module_name.name
                                ),
                                conn.span,
                            ));
                        }
                    }
                }
            }
        }

        // (Phase 2c — reconvergent RDC — runs as its own method called
        // from check_module so it isn't gated on this module having any
        // async-reset flops. The hazard lives at the synchronizer inst
        // boundary, not at the receiving flops.)
    }

    /// Reconvergent synchronisers — "loss of functional correlation".
    /// One source signal routed through two or more `synchronizer`
    /// instances (any kind) all targeting the same destination clock
    /// domain produces multiple synced outputs that can settle on
    /// different cycles in that domain. Logic consuming both outputs
    /// ends up in inconsistent state during the convergence window.
    ///
    /// The hazard's shape is identical for reset synchronisers (RDC
    /// variant — phase 2c) and data synchronisers (CDC variant — the
    /// reconvergent CDC class also listed in spec §5.2a). One method
    /// handles both; the diagnostic reports "RDC" for `kind reset` and
    /// "CDC" for the rest.
    ///
    /// Detection: walk every `inst x: Y` where Y is a synchroniser
    /// construct, read the `data_in` connection's parent-side ident
    /// (source signal) and the `dst_clk` connection's ident (look up
    /// its clock domain). Group by `(source, dest_domain)`. Any group
    /// with ≥ 2 insts is a violation. Same-source / different-domain
    /// is the legitimate fan-out pattern (one sync per receiving
    /// domain) and is not flagged.
    pub(crate) fn check_reconvergent_syncs(&mut self, m: &ModuleDecl) {
        // Map synchroniser construct name → its kind, so we can
        // classify each violating group as RDC vs CDC for the
        // diagnostic. A heterogeneous group (some reset, some data
        // synchronisers off the same source) gets the more general
        // "RDC/CDC" wording.
        let sync_kinds: HashMap<String, SyncKind> = self
            .source
            .items
            .iter()
            .filter_map(|it| {
                if let Item::Synchronizer(s) = it {
                    Some((s.name.name.clone(), s.kind))
                } else {
                    None
                }
            })
            .collect();
        if sync_kinds.is_empty() {
            return;
        }
        // Per-port clock domain map (rebuilt locally — independent of
        // phase 1's CDC gate so a single-clock module with reconvergent
        // syncs into that one domain still trips).
        let clk_domain: HashMap<String, String> = m
            .ports
            .iter()
            .filter_map(|p| {
                if let TypeExpr::Clock(domain) = &p.ty {
                    Some((p.name.name.clone(), domain.name.clone()))
                } else {
                    None
                }
            })
            .collect();
        // Build let-binding indirection map: `let x = expr;` lets the
        // source-tracing pass walk through `x` to its underlying source
        // registers, catching common-source-via-comb cases (Aldec article
        // 2140's bit-slice / common-source-register patterns).
        let let_map: HashMap<String, &Expr> = m
            .body
            .iter()
            .filter_map(|i| {
                if let ModuleBodyItem::LetBinding(l) = i {
                    Some((l.name.name.clone(), &l.value))
                } else {
                    None
                }
            })
            .collect();
        // Per-sync-instance terminal source-register set (after walking
        // through bit-slice, concat, unary/binary, let bindings). For
        // each terminal source ident, group by (ident, dest_domain).
        #[allow(clippy::type_complexity)]
        let mut groups: HashMap<
            (String, String),
            Vec<(String, SyncKind, crate::lexer::Span)>,
        > = HashMap::new();
        for item in &m.body {
            let ModuleBodyItem::Inst(inst) = item else {
                continue;
            };
            let Some(kind) = sync_kinds.get(&inst.module_name.name) else {
                continue;
            };
            let mut src_set: HashSet<String> = HashSet::new();
            let mut dst_clk_sig: Option<String> = None;
            for conn in &inst.connections {
                match conn.port_name.name.as_str() {
                    "data_in" => {
                        let mut visited = HashSet::new();
                        Self::collect_source_idents(
                            &conn.signal,
                            &let_map,
                            &mut visited,
                            &mut src_set,
                        );
                    }
                    "dst_clk" => {
                        if let ExprKind::Ident(n) = &conn.signal.kind {
                            dst_clk_sig = Some(n.clone());
                        }
                    }
                    _ => {}
                }
            }
            if src_set.is_empty() {
                continue;
            }
            let Some(clk) = dst_clk_sig else {
                continue;
            };
            let Some(dom) = clk_domain.get(&clk) else {
                continue;
            };
            for src in &src_set {
                groups.entry((src.clone(), dom.clone())).or_default().push((
                    inst.name.name.clone(),
                    *kind,
                    inst.span,
                ));
            }
        }
        // Sort for deterministic diagnostics across HashMap iteration.
        let mut sorted_keys: Vec<_> = groups.keys().cloned().collect();
        sorted_keys.sort();
        // Two syncs that share *multiple* terminal sources (e.g. both
        // read `data[0]` and `data[1]` after tracing through bit-slice)
        // would otherwise emit one error per shared source. Dedup by the
        // sorted set of inst names involved.
        let mut reported_inst_sets: HashSet<Vec<String>> = HashSet::new();
        for key in sorted_keys {
            let users = &groups[&key];
            if users.len() < 2 {
                continue;
            }
            let mut inst_set: Vec<String> = users.iter().map(|(n, _, _)| n.clone()).collect();
            inst_set.sort();
            inst_set.dedup();
            if inst_set.len() < 2 {
                continue;
            }
            if !reported_inst_sets.insert(inst_set.clone()) {
                continue;
            }
            let (source, domain) = key;
            let inst_list = inst_set
                .iter()
                .map(|n| format!("`{n}`"))
                .collect::<Vec<_>>()
                .join(", ");
            let report_span = users[1].2;
            // Classify the hazard: pure-reset → RDC, no-reset → CDC,
            // mixed → RDC/CDC. Mixed is rare but not impossible (e.g.
            // a Bool gate signal fed into both a kind-ff sync and a
            // kind-reset sync).
            let any_reset = users.iter().any(|(_, k, _)| *k == SyncKind::Reset);
            let any_data = users.iter().any(|(_, k, _)| *k != SyncKind::Reset);
            let (label, sync_word, settle_word) = match (any_reset, any_data) {
                (true, false) => ("RDC", "reset synchronisers", "deassert"),
                (false, true) => ("CDC", "synchronisers", "settle"),
                _ => ("RDC/CDC", "synchronisers", "settle"),
            };
            self.errors.push(CompileError::general(
                &format!(
                    "{label} violation: source signal `{source}` is fed into multiple \
                     {sync_word} ({inst_list}) all targeting clock domain `{domain}`. \
                     The independent synchronisers can {settle_word} on different cycles in \
                     that domain, leaving downstream logic that consumes both outputs in \
                     inconsistent state (loss of functional correlation, reconvergent \
                     {label}). Use a single synchroniser per destination clock domain and \
                     fan out its output."
                ),
                report_span,
            ));
        }
    }

    /// Walk `expr` and collect the set of *terminal* source identifiers
    /// it ultimately reads — descending through bit-slice (`x[i]`,
    /// `x[hi:lo]`, `x[s +: w]`), field access, concat, unary/binary
    /// operators, ternaries, function/method calls, and let-binding
    /// indirection. A "terminal" ident is one that is *not* the LHS of
    /// any module-scope `let` (i.e. a port, register, wire, or sync
    /// output). Used by `check_reconvergent_syncs` to recognise the
    /// Aldec-2140 patterns where two synchronisers share a source after
    /// being split via combinational logic.
    fn collect_source_idents(
        expr: &Expr,
        let_map: &HashMap<String, &Expr>,
        visited: &mut HashSet<String>,
        out: &mut HashSet<String>,
    ) {
        match &expr.kind {
            ExprKind::Ident(name) | ExprKind::SynthIdent(name, _) => {
                if let Some(rhs) = let_map.get(name) {
                    if visited.insert(name.clone()) {
                        Self::collect_source_idents(rhs, let_map, visited, out);
                        visited.remove(name);
                    }
                } else {
                    out.insert(name.clone());
                }
            }
            ExprKind::Binary(_, l, r) => {
                Self::collect_source_idents(l, let_map, visited, out);
                Self::collect_source_idents(r, let_map, visited, out);
            }
            ExprKind::Unary(_, e) => Self::collect_source_idents(e, let_map, visited, out),
            ExprKind::Index(base, idx) => {
                Self::collect_source_idents(base, let_map, visited, out);
                Self::collect_source_idents(idx, let_map, visited, out);
            }
            ExprKind::BitSlice(base, _, _) => {
                Self::collect_source_idents(base, let_map, visited, out)
            }
            ExprKind::PartSelect(base, _, _, _) => {
                Self::collect_source_idents(base, let_map, visited, out)
            }
            ExprKind::FieldAccess(base, _) => {
                Self::collect_source_idents(base, let_map, visited, out)
            }
            ExprKind::Cast(e, _) => Self::collect_source_idents(e, let_map, visited, out),
            ExprKind::Signed(e) | ExprKind::Unsigned(e) => {
                Self::collect_source_idents(e, let_map, visited, out)
            }
            ExprKind::Concat(parts) => {
                for p in parts {
                    Self::collect_source_idents(p, let_map, visited, out);
                }
            }
            ExprKind::Repeat(n, e) => {
                Self::collect_source_idents(n, let_map, visited, out);
                Self::collect_source_idents(e, let_map, visited, out);
            }
            ExprKind::Ternary(c, t, e) => {
                Self::collect_source_idents(c, let_map, visited, out);
                Self::collect_source_idents(t, let_map, visited, out);
                Self::collect_source_idents(e, let_map, visited, out);
            }
            ExprKind::FunctionCall(_, args) => {
                for a in args {
                    Self::collect_source_idents(a, let_map, visited, out);
                }
            }
            ExprKind::MethodCall(base, _, args) => {
                Self::collect_source_idents(base, let_map, visited, out);
                for a in args {
                    Self::collect_source_idents(a, let_map, visited, out);
                }
            }
            ExprKind::Clog2(e) | ExprKind::Onehot(e) => {
                Self::collect_source_idents(e, let_map, visited, out)
            }
            _ => {}
        }
    }

    /// Phase 2d RDC: combiner-derived reset glitches at inst boundaries.
    ///
    /// A sub-module's `Reset<...>` input port wired by a combinational
    /// expression (e.g. `rst <- rst_a | rst_b`) sees transient pulses
    /// on edge skew between the inputs. The async-reset glitch can
    /// trigger partial flop resets in the sub-module — exactly the
    /// hazard mainstream RDC literature flags as "glitches from
    /// multi-source combiners". The ARCH type system prevents writing
    /// `let combined: Reset = ...` inside a module, but inst
    /// connections currently accept any Expr in the signal slot, so
    /// the gate is open at the boundary.
    ///
    /// Detection: walk every inst, look up the sub-module's port list,
    /// for each connection whose target port has type `Reset<...>`,
    /// inspect the parent-side signal's expression. If it's anything
    /// other than a simple `Ident` (which refers to a parent port,
    /// wire, or synchroniser output), flag. Idents are trusted —
    /// they're the legal direct routings; combinational shapes are
    /// the violators.
    ///
    /// Note: this check fires regardless of whether the parent signal
    /// is wired to two different reset domains or just one. A single-
    /// source negation (`rst <- !rst_a`) is also a glitch source on
    /// the boundary because the inverter has its own propagation
    /// delay relative to the original signal.
    pub(crate) fn check_rdc_combiner_at_inst(&mut self, m: &ModuleDecl) {
        // Look up the sub-construct's port list across every construct
        // kind that can be `inst`-ed (matches the lookup in mod.rs's
        // sim_codegen helper of the same name).
        let lookup_ports = |name: &str| -> Vec<PortDecl> {
            for item in &self.source.items {
                let ports = match item {
                    Item::Module(m) if m.name.name == name => Some(&m.ports),
                    Item::Fsm(f) if f.name.name == name => Some(&f.ports),
                    Item::Fifo(f) if f.name.name == name => Some(&f.ports),
                    Item::Ram(r) if r.name.name == name => Some(&r.ports),
                    Item::Cam(c) if c.name.name == name => Some(&c.ports),
                    Item::Counter(c) if c.name.name == name => Some(&c.ports),
                    Item::Arbiter(a) if a.name.name == name => Some(&a.ports),
                    Item::Regfile(r) if r.name.name == name => Some(&r.ports),
                    Item::Pipeline(p) if p.name.name == name => Some(&p.ports),
                    Item::Linklist(l) if l.name.name == name => Some(&l.ports),
                    Item::Synchronizer(s) if s.name.name == name => Some(&s.ports),
                    Item::Clkgate(c) if c.name.name == name => Some(&c.ports),
                    _ => None,
                };
                if let Some(p) = ports {
                    return p.clone();
                }
            }
            Vec::new()
        };
        for item in &m.body {
            let ModuleBodyItem::Inst(inst) = item else {
                continue;
            };
            let sub_ports = lookup_ports(&inst.module_name.name);
            for conn in &inst.connections {
                let port = sub_ports
                    .iter()
                    .find(|p| p.name.name == conn.port_name.name);
                let Some(port) = port else {
                    continue;
                };
                if !matches!(&port.ty, TypeExpr::Reset(_, _)) {
                    continue;
                }
                if conn.direction != ConnectDir::Input {
                    continue;
                }
                // Direct reset source → trust. A reset-type cast such as
                // `rst as Reset<Async, Low>` is an instantiation-time reset
                // annotation, not reset-combining logic; peel through it so
                // legacy reset-override examples stay legal. Real logic under
                // the cast, e.g. `(rst_a | rst_b) as Reset<Async>`, remains a
                // combiner and is still rejected.
                if Self::is_direct_reset_inst_signal(&conn.signal) {
                    continue;
                }
                self.errors.push(CompileError::general(
                    &format!(
                        "RDC violation: inst `{inst_name}` (instance of `{sub}`) has its \
                         `Reset`-typed port `{port_name}` driven by a combinational \
                         expression in the parent. Reset combiners (e.g. `rst_a | rst_b`) \
                         glitch on edge skew between their inputs and can trigger partial \
                         flop resets in the sub-module. Drive `{port_name}` from a single \
                         `Reset` source port (or a `synchronizer kind reset` output) and \
                         do any combination upstream through dedicated reset-merging logic.",
                        inst_name = inst.name.name,
                        sub = inst.module_name.name,
                        port_name = conn.port_name.name,
                    ),
                    conn.span,
                ));
            }
        }
    }

    fn is_direct_reset_inst_signal(expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Ident(_) | ExprKind::SynthIdent(_, _) => true,
            ExprKind::Cast(inner, ty) if matches!(ty.as_ref(), TypeExpr::Reset(_, _)) => {
                Self::is_direct_reset_inst_signal(inner)
            }
            _ => false,
        }
    }

    /// For each data connection, verify that the signal's clock domain in the
    /// parent matches the port's clock domain in the child module.
    pub(crate) fn check_inst_cdc(
        &mut self,
        inst: &InstDecl,
        parent_clk_domain: &HashMap<String, String>,
        parent_reg_domain: &HashMap<String, String>,
        parent_module: &ModuleDecl,
    ) {
        // Find the instantiated module's definition
        let child_module = self.source.items.iter().find_map(|item| {
            if let Item::Module(m) = item {
                if m.name.name == inst.module_name.name {
                    Some(m)
                } else {
                    None
                }
            } else {
                None
            }
        });
        let child_module = match child_module {
            Some(m) => m,
            None => return, // Module not found in this file; skip
        };

        // Build child module's clock port → domain map
        let child_clk_domain: HashMap<String, String> = child_module
            .ports
            .iter()
            .filter_map(|p| {
                if let TypeExpr::Clock(domain) = &p.ty {
                    Some((p.name.name.clone(), domain.name.clone()))
                } else {
                    None
                }
            })
            .collect();

        if child_clk_domain.is_empty() {
            return; // Single-clock or no-clock child; no CDC concern
        }

        // Build the child module's port → domains map: the set of clock
        // clock PORTS each port carries data on. We key by the child's clock
        // *port name*, not its domain: two clock ports can share a declared
        // domain yet be bound to different parent domains at the inst, so the
        // domain alone cannot name a unique parent clock to map through (see
        // #1064 — resolving a shared domain back to a parent clock was a
        // `HashMap` coin-flip). Sets, not a single value, so a port used on
        // two clocks keeps both — a single-valued map keeps whichever `insert`
        // ran last, which makes detection depend on the order of seq blocks.
        let mut child_port_clk: HashMap<String, BTreeSet<String>> = HashMap::new();

        // A clock port's own data clock is itself.
        for clk_name in child_clk_domain.keys() {
            child_port_clk
                .entry(clk_name.clone())
                .or_default()
                .insert(clk_name.clone());
        }

        // Registers → the clock port of the seq block that assigns them.
        let mut child_reg_clk: HashMap<String, String> = HashMap::new();
        for body_item in &child_module.body {
            if let ModuleBodyItem::RegBlock(rb) = body_item {
                if child_clk_domain.contains_key(&rb.clock.name) {
                    let mut assigned = HashSet::new();
                    Self::collect_stmt_targets(&rb.stmts, &mut assigned);
                    for name in assigned {
                        child_reg_clk.insert(name, rb.clock.name.clone());
                    }
                }
            }
        }

        // Comb-driven ports: the clock ports of the registers in the port's
        // OWN transitive fan-in — not of everything its comb block reads.
        let child_deps = Self::module_comb_deps(child_module);
        for p in &child_module.ports {
            if !child_deps.contains_key(&p.name.name) {
                continue;
            }
            for reg in Self::comb_reg_fanin(&p.name.name, &child_deps, &child_reg_clk) {
                child_port_clk
                    .entry(p.name.name.clone())
                    .or_default()
                    .insert(child_reg_clk[&reg].clone());
            }
        }

        // Reset ports: if there's only one, it's shared; skip domain assignment.
        // Input ports read in a seq block belong to that block's clock
        // (every such clock, when several seq blocks read the port).
        for body_item in &child_module.body {
            if let ModuleBodyItem::RegBlock(rb) = body_item {
                if child_clk_domain.contains_key(&rb.clock.name) {
                    let mut reads = HashSet::new();
                    Self::collect_stmt_reads(&rb.stmts, &mut reads);
                    for read_name in &reads {
                        if child_module
                            .ports
                            .iter()
                            .any(|p| p.name.name == *read_name && p.direction == Direction::In)
                        {
                            child_port_clk
                                .entry(read_name.clone())
                                .or_default()
                                .insert(rb.clock.name.clone());
                        }
                    }
                }
            }
        }

        // Now build the parent signal → domains map
        // Include: registers, clocks, and comb signals (comb targets and
        // `let`s) by the domains of their own transitive register fan-in.
        let mut parent_signal_domain: HashMap<String, BTreeSet<String>> = HashMap::new();
        for (name, domain) in parent_reg_domain {
            parent_signal_domain
                .entry(name.clone())
                .or_default()
                .insert(domain.clone());
        }
        for (clk_name, domain) in parent_clk_domain {
            parent_signal_domain
                .entry(clk_name.clone())
                .or_default()
                .insert(domain.clone());
        }
        let parent_deps = Self::module_comb_deps(parent_module);
        for target in parent_deps.keys() {
            if parent_reg_domain.contains_key(target) {
                continue;
            }
            for reg in Self::comb_reg_fanin(target, &parent_deps, parent_reg_domain) {
                parent_signal_domain
                    .entry(target.clone())
                    .or_default()
                    .insert(parent_reg_domain[&reg].clone());
            }
        }

        // Build connection map: inst port name → connected signal name
        let conn_signal: HashMap<String, String> = inst
            .connections
            .iter()
            .filter_map(|c| {
                if let ExprKind::Ident(sig_name) = &c.signal.kind {
                    Some((c.port_name.name.clone(), sig_name.clone()))
                } else {
                    None
                }
            })
            .collect();

        // Find which clock domain each inst clock port is connected to
        let inst_clk_mapping: HashMap<String, String> = inst
            .connections
            .iter()
            .filter_map(|c| {
                let child_port = child_module
                    .ports
                    .iter()
                    .find(|p| p.name.name == c.port_name.name)?;
                if let TypeExpr::Clock(_) = &child_port.ty {
                    if let ExprKind::Ident(sig_name) = &c.signal.kind {
                        parent_clk_domain
                            .get(sig_name)
                            .map(|d| (c.port_name.name.clone(), d.clone()))
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
            .collect();

        // For each data connection, check domain compatibility
        for conn in &inst.connections {
            let port_name = &conn.port_name.name;

            // Skip clock and reset ports
            if let Some(child_port) = child_module
                .ports
                .iter()
                .find(|p| p.name.name == *port_name)
            {
                if matches!(&child_port.ty, TypeExpr::Clock(_) | TypeExpr::Reset(..)) {
                    continue;
                }
            }

            // Get the child port's sampling clock ports (sorted — BTreeSet).
            let child_clks = match child_port_clk.get(port_name) {
                Some(c) => c,
                None => continue, // Can't determine port's clock; skip
            };

            // Get the connected signal's domains in the parent
            let Some(sig_name) = conn_signal.get(port_name) else {
                continue;
            };
            let Some(sig_domains) = parent_signal_domain.get(sig_name) else {
                continue;
            };

            // Resolve each sampling clock port to its (declared child domain,
            // parent domain) directly — a single `get`, no iteration over the
            // clock map, so the verdict is stable when two child clocks share
            // a domain but bind to different parent domains (#1064). Collect
            // the pairs into a sorted set so two distinct clock ports that map
            // to the same parent domain do not emit a duplicate diagnostic.
            let clk_pairs: BTreeSet<(&str, &str)> = child_clks
                .iter()
                .filter_map(|child_clk| {
                    let child_domain = child_clk_domain.get(child_clk)?.as_str();
                    let parent_domain = inst_clk_mapping.get(child_clk)?.as_str();
                    Some((child_domain, parent_domain))
                })
                .collect();

            // Conservative for multi-clock ports and signals: every
            // (signal domain, port clock) pair that disagrees is a crossing
            // and is reported; none is dropped because another pair agrees.
            for (child_domain, expected_parent_domain) in &clk_pairs {
                for sig_domain in sig_domains {
                    if sig_domain != expected_parent_domain {
                        self.errors.push(CompileError::general(
                            &format!(
                                "CDC violation at instance `{}`: signal `{}` (domain `{}`) \
                                 connected to port `{}` which operates in domain `{}` (mapped to parent domain `{}`). \
                                 Use a `synchronizer` or async `fifo` to cross clock domains",
                                inst.name.name, sig_name, sig_domain,
                                port_name, child_domain, expected_parent_domain
                            ),
                            conn.span,
                        ));
                    }
                }
            }
        }
    }

    /// Collect all register names assigned (targets) in a list of seq stmts.
    fn collect_stmt_targets(stmts: &[Stmt], out: &mut HashSet<String>) {
        for stmt in stmts {
            match stmt {
                Stmt::Assign(a) => {
                    if let ExprKind::Ident(name) = &a.target.kind {
                        out.insert(name.clone());
                    }
                }
                Stmt::IfElse(ie) => {
                    Self::collect_stmt_targets(&ie.then_stmts, out);
                    Self::collect_stmt_targets(&ie.else_stmts, out);
                }
                Stmt::Match(m) => {
                    for arm in &m.arms {
                        Self::collect_stmt_targets(&arm.body, out);
                    }
                }
                Stmt::Log(_) => {}
                Stmt::For(f) => {
                    Self::collect_stmt_targets(&f.body, out);
                }
                Stmt::Init(ib) => {
                    Self::collect_stmt_targets(&ib.body, out);
                }
                Stmt::WaitUntil(_, _) => {}
                Stmt::DoUntil { body, .. } => {
                    Self::collect_stmt_targets(body, out);
                }
            }
        }
    }

    /// Collect all identifier names read (RHS) in a list of seq stmts.
    fn collect_stmt_reads(stmts: &[Stmt], out: &mut HashSet<String>) {
        for stmt in stmts {
            match stmt {
                Stmt::Assign(a) => {
                    Self::collect_expr_reads(&a.value, out);
                }
                Stmt::IfElse(ie) => {
                    Self::collect_expr_reads(&ie.cond, out);
                    Self::collect_stmt_reads(&ie.then_stmts, out);
                    Self::collect_stmt_reads(&ie.else_stmts, out);
                }
                Stmt::Match(m) => {
                    Self::collect_expr_reads(&m.scrutinee, out);
                    for arm in &m.arms {
                        Self::collect_stmt_reads(&arm.body, out);
                    }
                }
                Stmt::Log(l) => {
                    for arg in &l.args {
                        Self::collect_expr_reads(arg, out);
                    }
                }
                Stmt::For(f) => {
                    Self::collect_stmt_reads(&f.body, out);
                }
                Stmt::Init(ib) => {
                    Self::collect_stmt_reads(&ib.body, out);
                }
                Stmt::WaitUntil(expr, _) => {
                    Self::collect_expr_reads(expr, out);
                }
                Stmt::DoUntil { body, cond, .. } => {
                    Self::collect_stmt_reads(body, out);
                    Self::collect_expr_reads(cond, out);
                }
            }
        }
    }

    fn collect_expr_reads(expr: &Expr, out: &mut HashSet<String>) {
        match &expr.kind {
            ExprKind::Ident(name) => {
                out.insert(name.clone());
            }
            ExprKind::Binary(_, lhs, rhs) => {
                Self::collect_expr_reads(lhs, out);
                Self::collect_expr_reads(rhs, out);
            }
            ExprKind::Unary(_, e) => Self::collect_expr_reads(e, out),
            ExprKind::Index(base, idx) => {
                Self::collect_expr_reads(base, out);
                Self::collect_expr_reads(idx, out);
            }
            ExprKind::BitSlice(base, hi, lo) => {
                Self::collect_expr_reads(base, out);
                Self::collect_expr_reads(hi, out);
                Self::collect_expr_reads(lo, out);
            }
            ExprKind::PartSelect(base, start, width, _) => {
                Self::collect_expr_reads(base, out);
                Self::collect_expr_reads(start, out);
                Self::collect_expr_reads(width, out);
            }
            ExprKind::FieldAccess(base, _) => Self::collect_expr_reads(base, out),
            ExprKind::MethodCall(base, _, args) => {
                Self::collect_expr_reads(base, out);
                for a in args {
                    Self::collect_expr_reads(a, out);
                }
            }
            ExprKind::FunctionCall(_, args) => {
                for a in args {
                    Self::collect_expr_reads(a, out);
                }
            }
            ExprKind::Ternary(cond, then_e, else_e) => {
                Self::collect_expr_reads(cond, out);
                Self::collect_expr_reads(then_e, out);
                Self::collect_expr_reads(else_e, out);
            }
            ExprKind::Match(scrut, arms) => {
                Self::collect_expr_reads(scrut, out);
                for arm in arms {
                    Self::collect_stmt_reads(&arm.body, out);
                }
            }
            ExprKind::ExprMatch(scrut, arms) => {
                Self::collect_expr_reads(scrut, out);
                for arm in arms {
                    Self::collect_expr_reads(&arm.value, out);
                }
            }
            ExprKind::Inside(scrut, members) => {
                Self::collect_expr_reads(scrut, out);
                for m in members {
                    match m {
                        InsideMember::Single(e) => Self::collect_expr_reads(e, out),
                        InsideMember::Range(lo, hi) => {
                            Self::collect_expr_reads(lo, out);
                            Self::collect_expr_reads(hi, out);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Module-wide direct combinational dependency map: each comb-block
    /// target and each `let` name → the identifiers its value reads,
    /// including the enclosing `if` conditions / `match` scrutinees that
    /// select the assignment and any index expressions on the LHS
    /// (`out[idx] = …` reads `idx`). Multiple assignments to one target
    /// union their reads. Expression reads go through `collect_expr_reads`,
    /// the same walker the seq-side CDC checks use.
    fn module_comb_deps(m: &ModuleDecl) -> HashMap<String, HashSet<String>> {
        let mut deps: HashMap<String, HashSet<String>> = HashMap::new();
        for item in &m.body {
            match item {
                ModuleBodyItem::CombBlock(cb) => {
                    Self::collect_comb_stmt_deps(&cb.stmts, &mut Vec::new(), &mut deps);
                }
                ModuleBodyItem::LetBinding(lb) => {
                    let mut reads = HashSet::new();
                    Self::collect_expr_reads(&lb.value, &mut reads);
                    if lb.destructure_fields.is_empty() {
                        deps.entry(lb.name.name.clone()).or_default().extend(reads);
                    } else {
                        for f in &lb.destructure_fields {
                            deps.entry(f.name.clone())
                                .or_default()
                                .extend(reads.iter().cloned());
                        }
                    }
                }
                _ => {}
            }
        }
        deps
    }

    fn collect_comb_stmt_deps(
        stmts: &[Stmt],
        cond_stack: &mut Vec<HashSet<String>>,
        deps: &mut HashMap<String, HashSet<String>>,
    ) {
        for stmt in stmts {
            match stmt {
                Stmt::Assign(a) => {
                    let target = Self::expr_root_name_tc(&a.target);
                    if target.is_empty() {
                        continue;
                    }
                    let mut reads = HashSet::new();
                    Self::collect_expr_reads(&a.value, &mut reads);
                    Self::collect_lhs_index_reads_tc(&a.target, &mut reads);
                    for conds in cond_stack.iter() {
                        reads.extend(conds.iter().cloned());
                    }
                    deps.entry(target).or_default().extend(reads);
                }
                Stmt::IfElse(ie) => {
                    let mut cond = HashSet::new();
                    Self::collect_expr_reads(&ie.cond, &mut cond);
                    cond_stack.push(cond);
                    Self::collect_comb_stmt_deps(&ie.then_stmts, cond_stack, deps);
                    Self::collect_comb_stmt_deps(&ie.else_stmts, cond_stack, deps);
                    cond_stack.pop();
                }
                Stmt::Match(mt) => {
                    let mut scrut = HashSet::new();
                    Self::collect_expr_reads(&mt.scrutinee, &mut scrut);
                    cond_stack.push(scrut);
                    for arm in &mt.arms {
                        Self::collect_comb_stmt_deps(&arm.body, cond_stack, deps);
                    }
                    cond_stack.pop();
                }
                Stmt::For(f) => Self::collect_comb_stmt_deps(&f.body, cond_stack, deps),
                // `log` arguments are observation, not dataflow.
                Stmt::Log(_) => {}
                Stmt::Init(_) | Stmt::WaitUntil(..) | Stmt::DoUntil { .. } => {
                    unreachable!("seq-only Stmt variant inside comb-context walker")
                }
            }
        }
    }

    /// Identifiers read by the index / slice expressions of an assignment
    /// target (`v[i] = …` reads `i`), excluding the root name itself.
    fn collect_lhs_index_reads_tc(target: &Expr, out: &mut HashSet<String>) {
        match &target.kind {
            ExprKind::Index(base, idx) => {
                Self::collect_expr_reads(idx, out);
                Self::collect_lhs_index_reads_tc(base, out);
            }
            ExprKind::BitSlice(base, hi, lo) => {
                Self::collect_expr_reads(hi, out);
                Self::collect_expr_reads(lo, out);
                Self::collect_lhs_index_reads_tc(base, out);
            }
            ExprKind::PartSelect(base, start, width, _) => {
                Self::collect_expr_reads(start, out);
                Self::collect_expr_reads(width, out);
                Self::collect_lhs_index_reads_tc(base, out);
            }
            ExprKind::FieldAccess(base, _) => Self::collect_lhs_index_reads_tc(base, out),
            _ => {}
        }
    }

    /// The registers (keys of `reg_domain`) that transitively feed comb
    /// signal `target` through `deps` (see `module_comb_deps`), sorted for
    /// deterministic diagnostics.
    fn comb_reg_fanin(
        target: &str,
        deps: &HashMap<String, HashSet<String>>,
        reg_domain: &HashMap<String, String>,
    ) -> Vec<String> {
        let mut regs = std::collections::BTreeSet::new();
        let mut visited: HashSet<&str> = HashSet::new();
        let mut stack: Vec<&str> = vec![target];
        while let Some(cur) = stack.pop() {
            if !visited.insert(cur) {
                continue;
            }
            let Some(reads) = deps.get(cur) else { continue };
            for r in reads {
                if reg_domain.contains_key(r) {
                    regs.insert(r.clone());
                } else if deps.contains_key(r) {
                    stack.push(r);
                }
            }
        }
        regs.into_iter().collect()
    }

    /// Collect all target names assigned in comb statements.
    fn collect_comb_stmt_targets(stmts: &[Stmt], out: &mut HashSet<String>) {
        for stmt in stmts {
            match stmt {
                Stmt::Assign(a) => {
                    let name = Self::expr_root_name_tc(&a.target);
                    if !name.is_empty() {
                        out.insert(name);
                    }
                }
                Stmt::IfElse(ie) => {
                    Self::collect_comb_stmt_targets(&ie.then_stmts, out);
                    Self::collect_comb_stmt_targets(&ie.else_stmts, out);
                }
                Stmt::Match(m) => {
                    for arm in &m.arms {
                        Self::collect_comb_stmt_targets(&arm.body, out);
                    }
                }
                Stmt::Log(_) => {}
                Stmt::For(f) => {
                    Self::collect_comb_stmt_targets(&f.body, out);
                }
                Stmt::Init(_) | Stmt::WaitUntil(..) | Stmt::DoUntil { .. } => {
                    unreachable!("seq-only Stmt variant inside comb-context walker")
                }
            }
        }
    }

    // Naming convention checks removed — style is a convention (LLM defaults
    // to snake_case), not a compiler-enforced rule. All three still funnel
    // through `check_not_sv_reserved`, which is *not* a style check: every
    // declared ARCH name reaches one of these three calls (module/construct
    // names -> pascal, ports/signals/insts -> snake, params -> upper_snake),
    // so this is the one place that sees the full set of names the compiler
    // is about to emit verbatim as SV identifiers.
    pub(crate) fn check_pascal_case(&mut self, ident: &Ident) {
        self.check_not_sv_reserved(ident);
    }
    pub(crate) fn check_snake_case(&mut self, ident: &Ident) {
        self.check_not_sv_reserved(ident);
    }
    pub(crate) fn check_upper_snake(&mut self, ident: &Ident) {
        self.check_not_sv_reserved(ident);
    }

    /// Reject an ARCH identifier that collides with an IEEE 1800-2017
    /// SystemVerilog reserved word. ARCH performs no renaming pass — a
    /// declared name is emitted as an SV identifier of the same spelling —
    /// so an SV keyword used as an ARCH name produces SV that no frontend
    /// can parse, regardless of how well-typed the ARCH source is. Mirrors
    /// `Parser::expect_ident`'s ARCH-keyword-collision diagnostic
    /// (parser.rs) in both severity (hard error) and message shape, but
    /// necessarily lives here instead: ARCH's own keywords get a dedicated
    /// lexer `TokenKind` and so never reach `expect_ident`'s `Ident` arm at
    /// all, while SV keywords are ordinary ARCH `Ident` tokens — some of
    /// which are legitimately used ARCH *value* tokens in non-declaration
    /// position (e.g. `policy priority;`, where `priority` is an SV
    /// keyword but is matched and discarded, never stored as a declared
    /// name). Gating on the naming-convention call sites — which by
    /// construction only ever see identifiers already stored as a
    /// declared name in the AST — keeps the check scoped to names that
    /// actually reach codegen, without flagging value-position tokens.
    /// (arch#827 P4.2: `reg table: ...` in `examples/reset_init_on.arch`
    /// reached codegen untouched and emitted `logic [3:0][7:0] table;`,
    /// rejected by both Verilator and Icarus — `table`/`endtable` are the
    /// SV user-defined-primitive keywords.)
    pub(crate) fn check_not_sv_reserved(&mut self, ident: &Ident) {
        if is_sv_reserved_word(&ident.name) {
            self.errors.push(CompileError::general(
                &format!(
                    "'{}' is a reserved SystemVerilog keyword (IEEE 1800-2017) and cannot be \
                     used as an identifier here — ARCH emits it verbatim as an SV identifier. \
                     Rename it (e.g. '{}_', 's_{}', or 'my_{}').",
                    ident.name, ident.name, ident.name, ident.name
                ),
                ident.span,
            ));
        }
    }

    /// Same check as `check_not_sv_reserved`, but for a `ports[N] array_name
    /// ... sig: dir Type; ... end ports array_name` sub-signal (arbiter/
    /// regfile/RAM/template port groups). The sub-signal's own name is
    /// never emitted as a standalone SV identifier — codegen always
    /// flattens it with the array's own name first (`{array}_{signal}`,
    /// e.g. `emit_arbiter`/`emit_regfile`/`emit_ram`: `request` + `release`
    /// -> `request_release`), so checking the bare sub-name against the SV
    /// reserved-word list produces false positives on names that are
    /// perfectly safe once flattened. Concretely: `synthesize_lock_arbiter`
    /// (elaborate/threads.rs) generates a `release` sub-signal for every
    /// `mutex`/`semaphore` lowering — bare `release` collides with SV's
    /// `release` keyword, but the emitted `request_release` does not, and
    /// all 29 lock/mutex/semaphore fixtures in the corpus already sit at
    /// iverilog+verilator `OK` in `tests/portability_baseline.tsv` (arch#827
    /// P4.2 sweep caught this as 29 false-positive regressions before this
    /// flattened-name check replaced the bare one).
    pub(crate) fn check_array_signal_not_sv_reserved(&mut self, array_name: &Ident, sig: &Ident) {
        let flattened = format!("{}_{}", array_name.name, sig.name);
        if is_sv_reserved_word(&flattened) {
            self.errors.push(CompileError::general(
                &format!(
                    "'{}' (ports[] signal `{}` in array `{}`) is a reserved SystemVerilog \
                     keyword (IEEE 1800-2017) once flattened to its emitted SV name — ARCH \
                     emits it verbatim as an SV identifier. Rename the array or the signal \
                     (e.g. '{}_evt', 's_{}', or 'my_{}').",
                    flattened, sig.name, array_name.name, sig.name, sig.name, sig.name
                ),
                sig.span,
            ));
        }
    }

    /// Check that a WidthConst param's default value fits in the declared width.
    pub(crate) fn check_width_const_overflow(&mut self, p: &ParamDecl) {
        if let ParamKind::WidthConst(hi, lo) = &p.kind {
            let empty = std::collections::HashMap::new();
            if let (Some(h), Some(l), Some(default)) = (
                crate::elaborate::try_eval_i64(hi, &empty),
                crate::elaborate::try_eval_i64(lo, &empty),
                p.default
                    .as_ref()
                    .and_then(|d| crate::elaborate::try_eval_i64(d, &empty)),
            ) {
                let width = (h - l + 1).max(0) as u32;
                if width < 64 && default as u64 >= (1u64 << width) {
                    self.errors.push(CompileError::general(
                        &format!(
                            "param `{}` default value {} does not fit in declared width [{}:{}] ({} bits)",
                            p.name.name, default, h, l, width
                        ),
                        p.name.span,
                    ));
                }
            }
        }
    }

    /// Definition-site `where` clause check (issue #600). Called once per
    /// `ParamDecl` while `self.active_params` holds the full param list of
    /// the enclosing construct (module/fsm/fifo/ram/arbiter/pipeline/bus/...).
    /// Only `const`/`WidthConst` params can carry a constraint — the parser
    /// already rejects `where` on other kinds, so this is a defensive
    /// no-op elsewhere (e.g. hand-written `.archi` text).
    pub(crate) fn check_param_where_default(&mut self, p: &ParamDecl) {
        let Some(constraint) = &p.constraint else {
            return;
        };

        // Build a local type env + const value map from this construct's
        // params, in declaration order, up to and including `p` itself —
        // matches "may reference the declared param itself and any earlier
        // const params in the same block" from the spec.
        let mut local_types: HashMap<String, Ty> = HashMap::new();
        let mut param_vals: HashMap<String, i64> = HashMap::new();
        for ap in self.active_params.clone().iter() {
            if let Some(def) = &ap.default {
                let ty = self.resolve_expr_type(def, "<param>", &local_types);
                local_types.insert(ap.name.name.clone(), ty);
                if let Some(v) = crate::elaborate::try_eval_i64(def, &param_vals) {
                    param_vals.insert(ap.name.name.clone(), v);
                }
            }
            if ap.name.name == p.name.name {
                break;
            }
        }

        // Must type-check as Bool.
        let cty = self.resolve_expr_type(constraint, "<param>", &local_types);
        if cty != Ty::Bool {
            self.errors.push(CompileError::general(
                &format!(
                    "param `{}` where clause must be a Bool expression, found {:?}",
                    p.name.name, cty
                ),
                constraint.span,
            ));
            return;
        }

        let Some(default_v) = param_vals.get(&p.name.name).copied() else {
            // Default isn't a compile-time-reducible constant — nothing to
            // validate here (a non-const default on a `const` param is
            // rejected elsewhere).
            return;
        };

        match crate::elaborate::try_eval_i64(constraint, &param_vals) {
            Some(0) => {
                self.errors.push(CompileError::general(
                    &format!(
                        "default value {}={} violates constraint: {}",
                        p.name.name,
                        default_v,
                        crate::interface::expr_str(constraint)
                    ),
                    p.span,
                ));
            }
            Some(_) => {}
            None => {
                self.errors.push(CompileError::general(
                    &format!(
                        "param `{}` where clause is not a compile-time-reducible constant expression (only literals, earlier const params, and compile-time intrinsics like $clog2 are allowed)",
                        p.name.name
                    ),
                    constraint.span,
                ));
            }
        }
    }

    /// Find the top-level construct item declaring `name` (module, fsm,
    /// fifo, ram, arbiter, pipeline, bus, ...). Used by the instantiation-
    /// site `where` check to look up the target's `ParamDecl` list.
    fn find_item_by_name(&self, name: &str) -> Option<&'a Item> {
        self.source.items.iter().find(|item| match item {
            Item::Module(m) => m.name.name == name,
            Item::Fsm(f) => f.name.name == name,
            Item::Fifo(f) => f.name.name == name,
            Item::Ram(r) => r.name.name == name,
            Item::Cam(c) => c.name.name == name,
            Item::Counter(c) => c.name.name == name,
            Item::Arbiter(a) => a.name.name == name,
            Item::Regfile(r) => r.name.name == name,
            Item::Pipeline(p) => p.name.name == name,
            Item::Linklist(l) => l.name.name == name,
            Item::Bus(b) => b.name.name == name,
            Item::Synchronizer(s) => s.name.name == name,
            Item::Clkgate(c) => c.name.name == name,
            Item::Template(t) => t.name.name == name,
            _ => false,
        })
    }

    fn child_ports(&self, child_name: &str) -> Option<&'a [PortDecl]> {
        let item = self.find_item_by_name(child_name)?;
        match item {
            Item::Module(m) => Some(&m.ports),
            Item::Fsm(f) => Some(&f.ports),
            Item::Pipeline(p) => Some(&p.ports),
            Item::Fifo(f) => Some(&f.ports),
            Item::Ram(r) => Some(&r.ports),
            Item::Cam(c) => Some(&c.ports),
            Item::Counter(c) => Some(&c.ports),
            Item::Arbiter(a) => Some(&a.ports),
            Item::Regfile(r) => Some(&r.ports),
            Item::Linklist(l) => Some(&l.ports),
            _ => None,
        }
    }

    fn levenshtein(a: &str, b: &str) -> usize {
        let a_chars: Vec<char> = a.chars().collect();
        let b_chars: Vec<char> = b.chars().collect();
        let n = a_chars.len();
        let m = b_chars.len();
        // Two rolling rows rather than the full (n+1)x(m+1) matrix.
        let mut prev: Vec<usize> = (0..=m).collect();
        let mut cur = vec![0usize; m + 1];
        for i in 1..=n {
            cur[0] = i;
            for j in 1..=m {
                let cost = usize::from(a_chars[i - 1] != b_chars[j - 1]);
                cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            }
            std::mem::swap(&mut prev, &mut cur);
        }
        prev[m]
    }

    /// Closest candidate within edit distance 3, or None.
    ///
    /// Ties resolve to the lexicographically smallest candidate so the rendered
    /// diagnostic is byte-identical across runs — `candidates` is built from
    /// `BTreeSet`s for the same reason. See #756 for the class of bug this
    /// avoids.
    fn did_you_mean(target: &str, candidates: &[String]) -> Option<String> {
        candidates
            .iter()
            .map(|c| (Self::levenshtein(target, c), c))
            .filter(|(d, _)| *d > 0 && *d <= 3)
            .min_by(|(da, ca), (db, cb)| da.cmp(db).then_with(|| ca.cmp(cb)))
            .map(|(_, c)| c.clone())
    }

    /// `cname.strip_prefix(&format!("{base}_"))` without building the prefix.
    ///
    /// `validate_inst_ports` runs this per (connection x candidate base) across
    /// several passes, and children like `e203_biu` carry 124 ports, so the
    /// throwaway `String` per comparison is worth avoiding.
    fn strip_base_prefix<'s>(cname: &'s str, base: &str) -> Option<&'s str> {
        cname.strip_prefix(base)?.strip_prefix('_')
    }

    /// Split `"<idx>_<signal>"` for the flattened per-element bus shapes:
    /// `chans_0_valid` -> `(0, "valid")`. Signal names contain underscores of
    /// their own, so only the first one splits. The index is returned so
    /// callers can bounds-check it against the element count.
    fn split_idx_signal(rest: &str) -> Option<(u32, &str)> {
        let (idx, signal) = rest.split_once('_')?;
        Some((idx.parse::<u32>().ok()?, signal))
    }

    fn validate_inst_ports(&mut self, inst: &InstDecl) {
        let Some(ports) = self.child_ports(&inst.module_name.name) else {
            return;
        };

        // Build lookups.
        let base_names: BTreeSet<String> = ports.iter().map(|p| p.name.name.clone()).collect();

        let mut bus_map: BTreeMap<String, (Vec<String>, bool)> = BTreeMap::new();
        for p in ports {
            if let Some(bi) = &p.bus_info {
                let bus_name = &bi.bus_name.name;
                if let Some((Symbol::Bus(info), _)) = self.global_symbol(bus_name) {
                    let mut param_map = info.default_param_map();
                    for pa in &bi.params {
                        param_map.insert(pa.name.name.clone(), &pa.value);
                    }
                    let eff = info.effective_signals(&param_map);
                    let signals: Vec<String> = eff.into_iter().map(|(s, _, _)| s).collect();
                    let permissive = !info.handshakes.is_empty()
                        || !info.credit_channels.is_empty()
                        || !info.tlm_methods.is_empty()
                        || signals.is_empty();
                    bus_map.insert(p.name.name.clone(), (signals, permissive));
                } else {
                    bus_map.insert(p.name.name.clone(), (Vec::new(), true));
                }
            }
        }

        let mut vec_scalar_bases: BTreeMap<String, Option<u32>> = BTreeMap::new();
        for p in ports {
            if p.bus_info.is_none() {
                if let TypeExpr::Vec(_, size_expr) = &p.ty {
                    let count = self
                        .eval_const_expr(size_expr, &HashMap::new())
                        .map(|v| v as u32);
                    vec_scalar_bases.insert(p.name.name.clone(), count);
                }
            }
        }

        let mut vob_bases: BTreeMap<String, (Option<u32>, Vec<String>, bool)> = BTreeMap::new();
        for p in ports {
            if let Some(bi) = &p.bus_info {
                if let Some(count_expr) = &bi.count {
                    let count = self
                        .eval_const_expr(count_expr, &HashMap::new())
                        .map(|v| v as u32);
                    let (signals, permissive) = bus_map
                        .get(&p.name.name)
                        .cloned()
                        .unwrap_or((Vec::new(), true));
                    vob_bases.insert(p.name.name.clone(), (count, signals, permissive));
                }
            }
        }

        // Port-array bases for Arbiter / Regfile `ports[N]` style: `request[N] valid/ready` → `request0_valid`.
        // These are not `Vec` nor `Bus` but `PortArrayDecl`.
        let mut port_array_bases: BTreeMap<String, (Option<u32>, Vec<String>)> = BTreeMap::new();
        if let Some(item) = self.find_item_by_name(&inst.module_name.name) {
            match item {
                Item::Arbiter(a) => {
                    for pa in &a.port_arrays {
                        let count = self
                            .eval_const_expr(&pa.count_expr, &HashMap::new())
                            .map(|v| v as u32);
                        let sigs: Vec<String> =
                            pa.signals.iter().map(|s| s.name.name.clone()).collect();
                        port_array_bases.insert(pa.name.name.clone(), (count, sigs));
                    }
                }
                Item::Regfile(r) => {
                    for pa_opt in [&r.read_ports, &r.write_ports] {
                        if let Some(pa) = pa_opt {
                            let count = self
                                .eval_const_expr(&pa.count_expr, &HashMap::new())
                                .map(|v| v as u32);
                            let sigs: Vec<String> =
                                pa.signals.iter().map(|s| s.name.name.clone()).collect();
                            port_array_bases.insert(pa.name.name.clone(), (count, sigs));
                        }
                    }
                }
                _ => {}
            }
        }

        // Linklist op ports: `op insert_tail { port req_valid }` → `insert_tail_req_valid`.
        let mut linklist_op_ports: BTreeSet<String> = BTreeSet::new();
        if let Some(Item::Linklist(l)) = self.find_item_by_name(&inst.module_name.name) {
            for op in &l.ops {
                for p in &op.ports {
                    linklist_op_ports.insert(format!("{}_{}", op.name.name, p.name.name));
                }
            }
        }

        // Ram port groups: `ports rd_port ... end ports rd_port` → `rd_port_addr`.
        let mut ram_port_groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
        if let Some(Item::Ram(r)) = self.find_item_by_name(&inst.module_name.name) {
            // A `.archi` ram stub loses its `ports` groups — `arch build` does
            // not round-trip them — so every group pin (`rd_addr`, `rd_en`, …)
            // would look unknown. Skipping the whole instance is deliberate:
            // narrowing this to "leave ram_port_groups empty" would stack one
            // bogus error per group pin.
            //
            // Unreachable without an existing error, since a ram with no port
            // groups is already rejected outright ("ram `X` has no port
            // groups"); this only keeps that diagnostic from being buried.
            if r.is_interface && r.port_groups.is_empty() {
                return;
            }
            for pg in &r.port_groups {
                let sigs: Vec<String> = pg.signals.iter().map(|s| s.name.name.clone()).collect();
                ram_port_groups.insert(pg.name.name.clone(), sigs);
            }
        }

        // Candidate pool for did_you_mean: base names + flattened bus signals (scalar, non-permissive).
        let mut candidates_set: BTreeSet<String> = base_names.clone();
        candidates_set.extend(linklist_op_ports.iter().cloned());
        for (base, signals) in &ram_port_groups {
            for sig in signals {
                candidates_set.insert(format!("{}_{}", base, sig));
            }
        }
        for (base, (signals, permissive)) in &bus_map {
            if *permissive {
                continue;
            }
            if vob_bases.contains_key(base) {
                continue;
            }
            for sig in signals {
                candidates_set.insert(format!("{}_{}", base, sig));
            }
        }
        let candidates: Vec<String> = candidates_set.into_iter().collect();

        for conn in &inst.connections {
            let cname = conn.port_name.name.as_str();
            let mut is_valid = false;
            if base_names.contains(cname) || linklist_op_ports.contains(cname) {
                is_valid = true;
            } else {
                // Scalar bus per-field.
                for (base, (signals, permissive)) in &bus_map {
                    if vob_bases.contains_key(base) {
                        continue;
                    }
                    if let Some(suffix) = Self::strip_base_prefix(cname, base) {
                        if *permissive || signals.iter().any(|s| s == suffix) {
                            is_valid = true;
                            break;
                        }
                    }
                }
                // Vec scalar per-element: `data_0` for `port data: Vec<T, N>`.
                // When N is a compile-time constant the index is bounds-checked
                // here — `data_9` into a `Vec<T, 4>` names no port, and nothing
                // downstream catches it (verified: it reaches Verilator as a
                // bogus pin). When N is not const-evaluable, accept any numeric
                // index rather than risk a false positive.
                if !is_valid {
                    for (base, count_opt) in &vec_scalar_bases {
                        let Some(suffix) = Self::strip_base_prefix(cname, base) else {
                            continue;
                        };
                        let Ok(idx) = suffix.parse::<u32>() else {
                            continue;
                        };
                        if (*count_opt).is_none_or(|n| idx < n) {
                            is_valid = true;
                            break;
                        }
                    }
                }
                // Vec<Bus>, in all three flattened shapes:
                //   `mm_0`            whole element
                //   `mm_0_cmd_valid`  element + signal
                //   `mm_cmd_valid`    whole vector, one signal
                // Element indices are bounds-checked on the same terms as the
                // scalar-Vec case above: strict when the count is const,
                // permissive otherwise.
                if !is_valid {
                    for (base, (count_opt, signals, permissive)) in &vob_bases {
                        let known = |sig: &str| *permissive || signals.iter().any(|s| s == sig);
                        let in_range = |idx: u32| count_opt.is_none_or(|n| idx < n);
                        if let Some(rest) = Self::strip_base_prefix(cname, base) {
                            let whole_element = rest.parse::<u32>().is_ok_and(in_range);
                            let element_signal = Self::split_idx_signal(rest)
                                .is_some_and(|(idx, sig)| in_range(idx) && known(sig));
                            if whole_element || element_signal || known(rest) {
                                is_valid = true;
                                break;
                            }
                        }
                        // `mm0_cmd_valid` — no underscore before the index, as
                        // produced by `chans[0].valid`.
                        if cname
                            .strip_prefix(base)
                            .and_then(Self::split_idx_signal)
                            .is_some_and(|(idx, sig)| in_range(idx) && known(sig))
                        {
                            is_valid = true;
                            break;
                        }
                    }
                }
                // Arbiter / Regfile `ports[N]` groups: `request_valid` (whole
                // vector) and `request0_valid` (indexed).
                if !is_valid {
                    for (base, (_count_opt, signals)) in &port_array_bases {
                        let known = |sig: &str| signals.iter().any(|s| s == sig);
                        if Self::strip_base_prefix(cname, base).is_some_and(known)
                            || cname
                                .strip_prefix(base)
                                .and_then(Self::split_idx_signal)
                                .is_some_and(|(_, sig)| known(sig))
                        {
                            is_valid = true;
                            break;
                        }
                    }
                }
                // Ram port groups: `rd_port_addr`.
                if !is_valid {
                    for (base, signals) in &ram_port_groups {
                        if Self::strip_base_prefix(cname, base)
                            .is_some_and(|sig| signals.iter().any(|s| s == sig))
                        {
                            is_valid = true;
                            break;
                        }
                    }
                }
            }
            if !is_valid {
                let span = if conn.port_name.span.start != 0 || conn.port_name.span.end != 0 {
                    conn.port_name.span
                } else {
                    conn.span
                };
                let mut msg = format!(
                    "inst `{}` connects `{}`, which is not a port of `{}`",
                    inst.name.name, conn.port_name.name, inst.module_name.name
                );
                if let Some(sugg) = Self::did_you_mean(cname, &candidates) {
                    msg.push_str(&format!(" (did you mean `{}`?)", sugg));
                }
                self.errors.push(CompileError::general(&msg, span));
            }
        }
    }

    /// Instantiation-site `where` clause check (issue #600). Evaluates
    /// every constrained param of the target construct with the concrete
    /// override (or derived-default) value in effect at this `inst` site
    /// and reports a violation with the offending value + constraint
    /// source. Runs for both plain `inst` statements and instances nested
    /// in `generate` blocks that survive elaboration (param-dependent
    /// ranges) — unresolvable values are silently skipped rather than
    /// flagged, since elaboration will re-check the fully-resolved variant.
    pub(crate) fn check_inst_param_constraints(&mut self, inst: &InstDecl) {
        let Some(target_item) = self.find_item_by_name(&inst.module_name.name) else {
            return;
        };
        let target_params = Self::item_params(target_item);
        if target_params.iter().all(|p| p.constraint.is_none()) {
            return;
        }

        // Caller-side (enclosing) const param values, for evaluating
        // override RHS expressions that reference the caller's own params
        // (e.g. `inst l1d: Cache param SIZE = OUTER_SIZE;`).
        let mut enclosing_vals: HashMap<String, i64> = HashMap::new();
        for ap in &self.active_params {
            if let Some(def) = &ap.default {
                if let Some(v) = crate::elaborate::try_eval_i64(def, &enclosing_vals) {
                    enclosing_vals.insert(ap.name.name.clone(), v);
                }
            }
        }

        // Effective (post-override) values of the target's params, built up
        // in declaration order so derived params (`param B: const = A*2
        // where B <= 64;`) see the already-resolved value of `A` — whether
        // `A` came from an override or its own default.
        let mut target_vals: HashMap<String, i64> = HashMap::new();
        for tp in &target_params {
            let override_assign = inst
                .param_assigns
                .iter()
                .find(|pa| pa.name.name == tp.name.name && pa.ty.is_none());
            let effective = if let Some(pa) = override_assign {
                crate::elaborate::try_eval_i64(&pa.value, &enclosing_vals)
            } else {
                tp.default
                    .as_ref()
                    .and_then(|d| crate::elaborate::try_eval_i64(d, &target_vals))
            };
            let Some(v) = effective else {
                continue;
            };
            target_vals.insert(tp.name.name.clone(), v);

            let Some(constraint) = &tp.constraint else {
                continue;
            };
            if let Some(0) = crate::elaborate::try_eval_i64(constraint, &target_vals) {
                let site_span = override_assign.map(|pa| pa.value.span).unwrap_or(inst.span);
                self.errors.push(CompileError::general(
                    &format!(
                        "param `{}`={} in inst `{}` violates constraint declared on `{}`: {}",
                        tp.name.name,
                        v,
                        inst.name.name,
                        inst.module_name.name,
                        crate::interface::expr_str(constraint)
                    ),
                    site_span,
                ));
            }
        }
    }

    /// Effective const values of an inst target's params: inst-site
    /// overrides (evaluated against the enclosing construct's params), else
    /// the target's own defaults, resolved in declaration order so derived
    /// params see earlier values. Unresolvable params are left out.
    fn inst_target_param_vals(&self, inst: &InstDecl) -> HashMap<String, i64> {
        let mut target_vals: HashMap<String, i64> = HashMap::new();
        let Some(target_item) = self.find_item_by_name(&inst.module_name.name) else {
            return target_vals;
        };
        let mut enclosing_vals: HashMap<String, i64> = HashMap::new();
        for ap in &self.active_params {
            if let Some(def) = &ap.default {
                if let Some(v) = crate::elaborate::try_eval_i64(def, &enclosing_vals) {
                    enclosing_vals.insert(ap.name.name.clone(), v);
                }
            }
        }
        for tp in Self::item_params(target_item) {
            let effective = match inst
                .param_assigns
                .iter()
                .find(|pa| pa.name.name == tp.name.name && pa.ty.is_none())
            {
                Some(pa) => crate::elaborate::try_eval_i64(&pa.value, &enclosing_vals),
                None => tp
                    .default
                    .as_ref()
                    .and_then(|d| crate::elaborate::try_eval_i64(d, &target_vals)),
            };
            if let Some(v) = effective {
                target_vals.insert(tp.name.name.clone(), v);
            }
        }
        target_vals
    }

    /// A child port's type with its widths evaluated under the inst's
    /// effective params, for the shapes the connection check compares.
    /// `None` = not comparable here (param-dependent width, bus, named
    /// type, ...): the check then stays silent rather than guess.
    fn inst_port_ty(ty: &TypeExpr, vals: &HashMap<String, i64>) -> Option<Ty> {
        let width = |w: &Expr| {
            crate::elaborate::try_eval_i64(w, vals)
                .filter(|n| *n > 0)
                .map(|n| n as u32)
        };
        Some(match ty {
            TypeExpr::UInt(w) => Ty::UInt(width(w)?),
            TypeExpr::SInt(w) => Ty::SInt(width(w)?),
            TypeExpr::Bool | TypeExpr::Bit => Ty::Bool,
            TypeExpr::Reset(k, l) => Ty::Reset(*k, *l),
            TypeExpr::Vec(t, n) => Ty::Vec(Box::new(Self::inst_port_ty(t, vals)?), width(n)?),
            _ => return None,
        })
    }

    /// The definite mismatch between a child port type and the parent-side
    /// signal type, if any, as a short reason. Same rule as `auto;`
    /// (spec §"auto-connect": width, signedness, `Vec` length, reset kind or
    /// polarity), except clock domains: an explicit clock connection rebinds
    /// the child's domain (spec "Clock domain rebind is not a crossing").
    fn inst_conn_mismatch(port: &Ty, sig: &Ty) -> Option<&'static str> {
        match (port, sig) {
            (Ty::Reset(k1, l1), Ty::Reset(k2, l2)) if k1 != k2 || l1 != l2 => {
                Some("reset kind/polarity differs")
            }
            (Ty::UInt(a), Ty::UInt(b)) | (Ty::SInt(a), Ty::SInt(b)) if a != b => {
                Some("widths differ")
            }
            (Ty::UInt(_), Ty::SInt(_)) | (Ty::SInt(_), Ty::UInt(_)) => Some("signedness differs"),
            (Ty::UInt(w), Ty::Bool) | (Ty::Bool, Ty::UInt(w)) if *w != 1 => Some("widths differ"),
            (Ty::Vec(t1, n1), Ty::Vec(t2, n2)) => {
                if n1 != n2 {
                    Some("`Vec` lengths differ")
                } else {
                    Self::inst_conn_mismatch(t1, t2)
                }
            }
            _ => None,
        }
    }

    /// Type conformance of explicit `inst` port connections (#737, #738).
    /// Spec: "Every assignment, port connection, and arithmetic result is
    /// width-checked at compile time. There is no implicit truncation,
    /// zero-extension, or sign-extension anywhere in the language." A
    /// reset-typed port additionally keeps its kind and polarity: re-typing
    /// a reset at a boundary is written `rst <- r as Reset<K, P>`, the form
    /// `auto;` already demands. Only definite mismatches are reported: a
    /// param-dependent or otherwise unresolvable type on either side is
    /// skipped. Input expressions are resolved even when the child port type
    /// is unknown, so undefined names cannot become implicit SV nets (#1074).
    /// Output connections may bind new nets, so their speculative type
    /// resolution still discards diagnostics.
    /// Compiler-generated insts (`_<Mod>_threads`, `_arb_*` from thread/TLM
    /// lowering) are checked like any other: since #1094 (arbiter reset
    /// kind) and the thread reset-level rule, lowering wires them
    /// type-correctly, so a mismatch reported there is a lowering bug.
    pub(crate) fn check_inst_connection_types(
        &mut self,
        inst: &InstDecl,
        module_name: &str,
        local_types: &HashMap<String, Ty>,
    ) {
        let ports = self.child_ports(&inst.module_name.name);
        let vals = self.inst_target_param_vals(inst);
        for conn in &inst.connections {
            // Whole-bus connections bind a bundle even with `<-` (both
            // initiator and target drive fields). Backends infer that bundle
            // from the child's bus signature, including credit-channel links.
            let binds_bus = matches!(&conn.signal.kind, ExprKind::Ident(_))
                && ports
                    .into_iter()
                    .flatten()
                    .any(|p| p.name.name == conn.port_name.name && p.bus_info.is_some());
            if binds_bus {
                continue;
            }
            let input_ty = (conn.direction == ConnectDir::Input)
                .then(|| self.resolve_expr_type(&conn.signal, module_name, local_types));
            // A compile-time constant (literals and params only, e.g. `1`,
            // `HEAD_DIM`, `DEPTH - 1`) is context-typed, as everywhere else
            // (`q <= 0;`): it takes the port's width. Whether its value fits
            // is the sized-literal-fit question (#1052), not conformance.
            let mut idents = HashSet::new();
            crate::comb_graph::collect_expr_idents(&conn.signal, &mut idents);
            if idents
                .iter()
                .all(|n| self.active_params.iter().any(|p| &p.name.name == n))
            {
                continue;
            }
            let Some(port) = ports
                .into_iter()
                .flatten()
                .find(|p| p.name.name == conn.port_name.name && p.bus_info.is_none())
            else {
                continue;
            };
            let Some(port_ty) = Self::inst_port_ty(&port.ty, &vals) else {
                continue;
            };
            let (n_err, n_warn) = (self.errors.len(), self.warnings.len());
            let sig_ty = input_ty
                .unwrap_or_else(|| self.resolve_expr_type(&conn.signal, module_name, local_types));
            let clean = self.errors.len() == n_err;
            self.errors.truncate(n_err);
            self.warnings.truncate(n_warn);
            if !clean || matches!(sig_ty, Ty::Error | Ty::Todo) {
                continue;
            }
            let Some(reason) = Self::inst_conn_mismatch(&port_ty, &sig_ty) else {
                continue;
            };
            let hint = match &port_ty {
                Ty::Reset(..) => format!(
                    "; if the reset really is re-typed here, say so: `{} <- {} as {}`",
                    conn.port_name.name,
                    crate::interface::expr_str(&conn.signal),
                    port_ty.display()
                ),
                Ty::UInt(w) | Ty::SInt(w) => format!(
                    "; there is no implicit extension or truncation — convert explicitly \
                     (`.zext<{w}>()`, `.sext<{w}>()`, `.trunc<{w}>()` or `.resize<{w}>()`)"
                ),
                _ => String::new(),
            };
            self.errors.push(CompileError::general(
                &format!(
                    "inst `{}`: {} on port `{}` of `{}`: port is {}, connected `{}` is {}{}",
                    inst.name.name,
                    reason,
                    conn.port_name.name,
                    inst.module_name.name,
                    port_ty.display(),
                    crate::interface::expr_str(&conn.signal),
                    sig_ty.display(),
                    hint
                ),
                conn.span,
            ));
        }
    }

    /// Bus-port param-override `where` check (issue #600). Bus params are
    /// overridden at port declarations (`port axi: initiator
    /// BusAxi4<DATA_W=64>;`), not at inst sites — this is the bus analogue
    /// of `check_inst_param_constraints`. Override RHS expressions are
    /// evaluated against the enclosing construct's params; unresolvable
    /// values are skipped (elaboration re-checks the resolved variant).
    pub(crate) fn check_bus_port_param_constraints(
        &mut self,
        port: &PortDecl,
        bi: &crate::ast::BusPortInfo,
    ) {
        let Some(Item::Bus(bus)) = self.find_item_by_name(&bi.bus_name.name) else {
            return;
        };
        if bus.params.iter().all(|p| p.constraint.is_none()) {
            return;
        }
        let bus_params = bus.params.clone();

        // Enclosing construct's const param values, for override RHS
        // expressions like `<DATA_W=DATA_W>` referencing the module's params.
        let mut enclosing_vals: HashMap<String, i64> = HashMap::new();
        for ap in &self.active_params {
            if let Some(def) = &ap.default {
                if let Some(v) = crate::elaborate::try_eval_i64(def, &enclosing_vals) {
                    enclosing_vals.insert(ap.name.name.clone(), v);
                }
            }
        }

        let mut bus_vals: HashMap<String, i64> = HashMap::new();
        for bp in &bus_params {
            let override_assign = bi
                .params
                .iter()
                .find(|pa| pa.name.name == bp.name.name && pa.ty.is_none());
            let effective = if let Some(pa) = override_assign {
                crate::elaborate::try_eval_i64(&pa.value, &enclosing_vals)
            } else {
                bp.default
                    .as_ref()
                    .and_then(|d| crate::elaborate::try_eval_i64(d, &bus_vals))
            };
            let Some(v) = effective else {
                continue;
            };
            bus_vals.insert(bp.name.name.clone(), v);

            let Some(constraint) = &bp.constraint else {
                continue;
            };
            if let Some(0) = crate::elaborate::try_eval_i64(constraint, &bus_vals) {
                let site_span = override_assign.map(|pa| pa.value.span).unwrap_or(port.span);
                self.errors.push(CompileError::general(
                    &format!(
                        "param `{}`={} on bus port `{}` violates constraint declared on `{}`: {}",
                        bp.name.name,
                        v,
                        port.name.name,
                        bi.bus_name.name,
                        crate::interface::expr_str(constraint)
                    ),
                    site_span,
                ));
            }
        }
    }

    // ── FSM ───────────────────────────────────────────────────────────────────

    pub(crate) fn check_fsm(&mut self, f: &FsmDecl) {
        self.check_pascal_case(&f.name);
        for p in &f.params {
            self.check_upper_snake(&p.name);
            self.check_param_where_default(p);
        }
        for p in &f.ports {
            self.check_snake_case(&p.name);
        }

        // Interface stub from a `.archi` file — body is empty by
        // construction. Skip body-driven checks (state coverage,
        // transition validation, output-driven, etc.) entirely; the
        // stub exists only to expose the port signature to parent-side
        // instantiation typechecking. Mirrors the same short-circuit in
        // `check_module`.
        if f.common.is_interface {
            return;
        }

        // `state` is reserved — the codegen maps it to the internal
        // `state_r` register via ident_subst. `state_r` is also reserved:
        // SV/native codegen expose that compiler-owned state register name
        // directly to support white-box probes. User declarations using either
        // name would collide with generated state storage.
        for p in &f.ports {
            if p.name.name == "state" {
                self.errors.push(CompileError::general(
                    "'state' is reserved in fsm (the codegen maps it to the internal state_r register). Rename the port (e.g. 'state_o').",
                    p.name.span,
                ));
            }
            if p.name.name == "state_r" {
                self.errors.push(CompileError::general(
                    "'state_r' is reserved in fsm for compiler-generated state storage. Rename the port (e.g. 'state_o').",
                    p.name.span,
                ));
            }
        }
        for r in &f.regs {
            if r.name.name == "state" {
                self.errors.push(CompileError::general(
                    "'state' is reserved in fsm. Rename the signal (e.g. 'state_r').",
                    r.name.span,
                ));
            }
            if r.name.name == "state_r" {
                self.errors.push(CompileError::general(
                    "'state_r' is reserved in fsm for compiler-generated state storage. Rename the signal.",
                    r.name.span,
                ));
            }
        }
        for w in &f.wires {
            if w.name.name == "state" {
                self.errors.push(CompileError::general(
                    "'state' is reserved in fsm. Rename the signal.",
                    w.name.span,
                ));
            }
            if w.name.name == "state_r" {
                self.errors.push(CompileError::general(
                    "'state_r' is reserved in fsm for compiler-generated state storage. Rename the signal.",
                    w.name.span,
                ));
            }
        }
        for l in &f.lets {
            if l.name.name == "state" {
                self.errors.push(CompileError::general(
                    "'state' is reserved in fsm. Rename the binding.",
                    l.name.span,
                ));
            }
            if l.name.name == "state_r" {
                self.errors.push(CompileError::general(
                    "'state_r' is reserved in fsm for compiler-generated state storage. Rename the binding.",
                    l.name.span,
                ));
            }
        }

        let _state_names: Vec<&str> = f.state_names.iter().map(|s| s.name.as_str()).collect();

        // Every declared state must have a state body
        for sn in &f.state_names {
            if !f.states.iter().any(|sb| sb.name.name == sn.name) {
                self.errors.push(CompileError::general(
                    &format!("state `{}` has no body", sn.name),
                    sn.span,
                ));
            }
        }

        // Every state must have at least one transition (a state with zero
        // transitions is a dead end — the FSM can never leave it).
        // However, a catch-all `transition to Self when true` is NOT required;
        // the codegen emits `state_next = state_r` as the default hold.
        for sb in &f.states {
            if sb.transitions.is_empty() {
                self.errors.push(CompileError::general(
                    &format!(
                        "state `{}` has no transitions (dead-end state)",
                        sb.name.name
                    ),
                    sb.name.span,
                ));
            }
            // All output ports must be driven in each state, unless they have
            // a `default` value declared (in which case the FSM codegen emits
            // the default and the per-state block only needs to override it).
        }
    }

    // ── RAM ───────────────────────────────────────────────────────────────────

    pub(crate) fn check_cam(&mut self, c: &CamDecl) {
        // Phase A: minimal naming check + presence of required params/ports.
        // Full validation (port widths from $clog2(DEPTH), $clog2(KEY_W),
        // exact port name list) deferred to Phase A continuation.
        // v2 (cam-dual-write): if any of write2_{valid,idx,key,set} is
        // declared, all four must be present (all-or-nothing).
        self.check_pascal_case(&c.name);
        for p in &c.params {
            self.check_upper_snake(&p.name);
            self.check_param_where_default(p);
        }
        for p in &c.ports {
            self.check_snake_case(&p.name);
        }
        let has_depth = c.params.iter().any(|p| p.name.name == "DEPTH");
        let has_key_w = c.params.iter().any(|p| p.name.name == "KEY_W");
        if !has_depth {
            self.errors.push(CompileError::general(
                "cam: missing required `param DEPTH: const = N;`",
                c.name.span,
            ));
        }
        if !has_key_w {
            self.errors.push(CompileError::general(
                "cam: missing required `param KEY_W: const = N;`",
                c.name.span,
            ));
        }
        // v2: optional dual-write port. If any write2_* port is present,
        // all four must be, so codegen can assume the full bundle.
        let w2_names = ["write2_valid", "write2_idx", "write2_key", "write2_set"];
        let w2_present: Vec<bool> = w2_names
            .iter()
            .map(|n| c.ports.iter().any(|p| p.name.name == *n))
            .collect();
        let has_w2 = w2_present.iter().any(|b| *b);
        if has_w2 && !w2_present.iter().all(|b| *b) {
            let missing: Vec<&str> = w2_names
                .iter()
                .zip(&w2_present)
                .filter(|(_, present)| !**present)
                .map(|(name, _)| *name)
                .collect();
            self.errors.push(CompileError::general(
                &format!(
                    "cam: dual-write port is all-or-nothing — missing port(s): {}",
                    missing.join(", ")
                ),
                c.name.span,
            ));
        }
        // v3: optional value payload. Activation = VAL_W param + write_value
        // + read_value (and write2_value if dual-write is enabled).
        let has_val_w = c.params.iter().any(|p| p.name.name == "VAL_W");
        let has_write_val = c.ports.iter().any(|p| p.name.name == "write_value");
        let has_read_val = c.ports.iter().any(|p| p.name.name == "read_value");
        let has_w2_val = c.ports.iter().any(|p| p.name.name == "write2_value");
        if has_val_w || has_write_val || has_read_val || has_w2_val {
            // Any one present → all required (matched to the active write port set).
            let mut missing: Vec<&str> = Vec::new();
            if !has_val_w {
                missing.push("param VAL_W");
            }
            if !has_write_val {
                missing.push("port write_value");
            }
            if !has_read_val {
                missing.push("port read_value");
            }
            if has_w2 && !has_w2_val {
                missing.push("port write2_value");
            }
            if !missing.is_empty() {
                self.errors.push(CompileError::general(
                    &format!(
                        "cam: value-type bundle is all-or-nothing — missing: {}",
                        missing.join(", ")
                    ),
                    c.name.span,
                ));
            }
        }
        // Reject value-side ports declared without VAL_W (caught above when
        // VAL_W is missing) or write2_value without dual-write.
        if has_w2_val && !has_w2 {
            self.errors.push(CompileError::general(
                "cam: `write2_value` requires the full dual-write port set (write2_{valid,idx,key,set})",
                c.name.span,
            ));
        }
    }

    pub(crate) fn check_ram(&mut self, r: &RamDecl) {
        self.check_pascal_case(&r.name);
        for p in &r.params {
            self.check_upper_snake(&p.name);
            self.check_param_where_default(p);
        }
        for p in &r.ports {
            self.check_snake_case(&p.name);
        }
        for pg in &r.port_groups {
            self.check_snake_case(&pg.name);
            for s in &pg.signals {
                self.check_array_signal_not_sv_reserved(&pg.name, &s.name);
            }
        }
        // Require at least one port group
        if r.port_groups.is_empty() {
            self.errors.push(CompileError::general(
                &format!("ram `{}` has no port groups", r.name.name),
                r.name.span,
            ));
        }
        // latency must be 0 (async), 1 (sync), or 2 (sync_out). Higher
        // values are unsupported by codegen — the SV/sim emitters only
        // handle 0/1/2 and would otherwise silently leave `rdata` outputs
        // undriven. Reject loudly instead.
        if r.latency > 2 {
            self.errors.push(CompileError::general(
                &format!(
                    "ram `{}`: latency {} is out of range — must be 0 (async), 1 (sync), or 2 (sync_out)",
                    r.name.name, r.latency
                ),
                r.name.span,
            ));
        }
        // true_dual requires exactly 2 port groups
        if r.kind == crate::ast::RamKind::TrueDual && r.port_groups.len() != 2 {
            self.errors.push(CompileError::general(
                &format!(
                    "true_dual ram `{}` must have exactly 2 port groups",
                    r.name.name
                ),
                r.name.span,
            ));
        }
        // A true-dual RAM supports either one shared clock or one clock per
        // physical port. With two clocks, port group `g` must map explicitly
        // to `clk_g`; declaration order is not a hardware contract.
        if r.kind == crate::ast::RamKind::TrueDual {
            let clock_names: Vec<&str> = r
                .ports
                .iter()
                .filter(|p| matches!(&p.ty, TypeExpr::Clock(_)))
                .map(|p| p.name.name.as_str())
                .collect();
            let clock_count = clock_names.len();
            if !(1..=2).contains(&clock_count) {
                self.errors.push(CompileError::general(
                    &format!(
                        "true_dual ram `{}` must have 1 shared clock or 2 per-port clocks, found {clock_count}",
                        r.name.name
                    ),
                    r.name.span,
                ));
            } else if clock_count == 2 {
                for group in &r.port_groups {
                    let expected = format!("clk_{}", group.name.name);
                    if !clock_names.contains(&expected.as_str()) {
                        self.errors.push(CompileError::general(
                            &format!(
                                "true_dual ram `{}` with 2 clocks requires clock port `{expected}` for port group `{}`; clock declaration order is not used",
                                r.name.name, group.name.name
                            ),
                            group.name.span,
                        ));
                    }
                }
            }
        }
        // simple_dual requires exactly 2 port groups
        if r.kind == crate::ast::RamKind::SimpleDual && r.port_groups.len() != 2 {
            self.errors.push(CompileError::general(
                &format!(
                    "simple_dual ram `{}` must have exactly 2 port groups",
                    r.name.name
                ),
                r.name.span,
            ));
        }
        // ROM validation
        if r.kind == crate::ast::RamKind::Rom {
            // ROM must have init — but the contents are implementation data,
            // not interface. An `.archi` stub deliberately omits them (a
            // `file(...)` path would not even resolve from the consumer's
            // directory), so requiring one here made every rom unusable
            // through separate compilation.
            if r.init.is_none() && !r.common.is_interface {
                self.errors.push(CompileError::general(
                    &format!("rom `{}` must have an init clause", r.name.name),
                    r.name.span,
                ));
            }
            // ROM must not have write signals
            for pg in &r.port_groups {
                for s in &pg.signals {
                    if s.name.name == "wen" || s.name.name == "wdata" {
                        self.errors.push(CompileError::general(
                            &format!(
                                "rom `{}` must not have write signal `{}`",
                                r.name.name, s.name.name
                            ),
                            s.name.span,
                        ));
                    }
                }
            }
        }
    }

    // ── FIFO ──────────────────────────────────────────────────────────────────

    pub(crate) fn check_fifo(&mut self, f: &FifoDecl) {
        self.check_pascal_case(&f.name);
        for p in &f.params {
            self.check_upper_snake(&p.name);
            self.check_param_where_default(p);
        }
        for p in &f.ports {
            self.check_snake_case(&p.name);
        }

        // Required port names
        let required = [
            "push_valid",
            "push_ready",
            "push_data",
            "pop_valid",
            "pop_ready",
            "pop_data",
        ];
        let present: Vec<&str> = f.ports.iter().map(|p| p.name.name.as_str()).collect();
        for req in &required {
            if !present.contains(req) {
                self.errors.push(CompileError::general(
                    &format!("fifo `{}` is missing required port `{req}`", f.name.name),
                    f.name.span,
                ));
            }
        }

        // Require a type parameter for memory element width.
        // Without it, push_data/pop_data widths won't propagate to the
        // internal memory array, producing silently wrong codegen.
        let has_type_param = f
            .params
            .iter()
            .any(|p| matches!(p.kind, crate::ast::ParamKind::Type(_)));
        if !has_type_param {
            self.errors.push(CompileError::general(
                &format!(
                    "fifo `{}` requires a `param NAME: type = UInt<N>;` to set memory element width.\n  \
                     push_data and pop_data ports must use this type parameter, e.g. `in WIDTH`.",
                    f.name.name
                ),
                f.name.span,
            ));
        }

        if f.latency > 1 {
            self.errors.push(CompileError::general(
                &format!(
                    "fifo `{}`: latency {} is out of range — must be 0 (combinational) or 1 (registered FWFT)",
                    f.name.name, f.latency
                ),
                f.name.span,
            ));
        }

        // LIFO must be single-clock (synchronous)
        if f.kind == FifoKind::Lifo {
            let is_async = crate::resolve::detect_async_fifo(&f.ports);
            if is_async {
                self.errors.push(CompileError::general(
                    &format!("lifo `{}` must be single-clock (synchronous); dual-clock lifo is not supported", f.name.name),
                    f.name.span,
                ));
            }
            if f.latency != 0 {
                self.errors.push(CompileError::general(
                    &format!(
                        "lifo `{}` supports only latency 0; registered FWFT is currently available for fifo kind only",
                        f.name.name
                    ),
                    f.name.span,
                ));
            }
        }
    }

    // ── Synchronizer ─────────────────────────────────────────────────────────

    pub(crate) fn check_synchronizer(&mut self, s: &SynchronizerDecl) {
        self.check_pascal_case(&s.name);
        for p in &s.params {
            self.check_upper_snake(&p.name);
            self.check_param_where_default(p);
        }
        for p in &s.ports {
            self.check_snake_case(&p.name);
        }

        // Must have exactly two clock ports from different domains
        let clk_ports: Vec<(&Ident, &Ident)> = s
            .ports
            .iter()
            .filter_map(|p| {
                if let TypeExpr::Clock(domain) = &p.ty {
                    Some((&p.name, domain))
                } else {
                    None
                }
            })
            .collect();
        if clk_ports.len() != 2 {
            self.errors.push(CompileError::general(
                &format!("synchronizer `{}` must have exactly 2 Clock<Domain> ports (source and destination)", s.name.name),
                s.name.span,
            ));
        } else if clk_ports[0].1.name == clk_ports[1].1.name {
            self.errors.push(CompileError::general(
                &format!("synchronizer `{}` has two clock ports in the same domain `{}`; use different domains", s.name.name, clk_ports[0].1.name),
                s.name.span,
            ));
        }

        // Must have data_in and data_out ports
        let port_names: Vec<&str> = s.ports.iter().map(|p| p.name.name.as_str()).collect();
        for req in &["data_in", "data_out"] {
            if !port_names.contains(req) {
                self.errors.push(CompileError::general(
                    &format!(
                        "synchronizer `{}` is missing required port `{req}`",
                        s.name.name
                    ),
                    s.name.span,
                ));
            }
        }

        // STAGES param must be >= 2
        if let Some(stages_param) = s.params.iter().find(|p| p.name.name == "STAGES") {
            if let Some(ref default) = stages_param.default {
                if let ExprKind::Literal(LitKind::Dec(v)) = &default.kind {
                    if *v < 2 {
                        self.errors.push(CompileError::general(
                            &format!(
                                "synchronizer `{}`: STAGES must be >= 2 (got {})",
                                s.name.name, v
                            ),
                            stages_param.name.span,
                        ));
                    }
                }
            }
        }

        // Kind-specific checks
        if let Some(data_in) = s.ports.iter().find(|p| p.name.name == "data_in") {
            let is_single_bit = match &data_in.ty {
                TypeExpr::Bool | TypeExpr::Bit => true,
                _ => false,
            };

            match s.kind {
                SyncKind::Ff if !is_single_bit => {
                    self.warnings.push(CompileWarning {
                        message: format!(
                            "synchronizer `{}`: `kind ff` on multi-bit data is unsafe — \
                             consider `kind gray` (for counters) or `kind handshake` (for arbitrary data)",
                            s.name.name
                        ),
                        span: s.name.span,
                    });
                }
                SyncKind::Reset if !is_single_bit => {
                    self.errors.push(CompileError::general(
                        &format!(
                            "synchronizer `{}`: `kind reset` requires single-bit (Bool) data ports",
                            s.name.name
                        ),
                        data_in.span,
                    ));
                }
                SyncKind::Pulse if !is_single_bit => {
                    self.errors.push(CompileError::general(
                        &format!(
                            "synchronizer `{}`: `kind pulse` requires single-bit (Bool) data ports",
                            s.name.name
                        ),
                        data_in.span,
                    ));
                }
                _ => {}
            }
        }
    }

    // ── Clock Gate ─────────────────────────────────────────────────────────────

    pub(crate) fn check_clkgate(&mut self, c: &crate::ast::ClkGateDecl) {
        self.check_pascal_case(&c.name);
        for p in &c.params {
            self.check_upper_snake(&p.name);
            self.check_param_where_default(p);
        }
        for p in &c.ports {
            self.check_snake_case(&p.name);
        }

        // Must have exactly one Clock input and one Clock output with matching domain
        let clk_in_ports: Vec<&crate::ast::PortDecl> = c
            .ports
            .iter()
            .filter(|p| matches!(&p.ty, TypeExpr::Clock(_)) && p.direction == Direction::In)
            .collect();
        let clk_out_ports: Vec<&crate::ast::PortDecl> = c
            .ports
            .iter()
            .filter(|p| matches!(&p.ty, TypeExpr::Clock(_)) && p.direction == Direction::Out)
            .collect();

        if clk_in_ports.len() != 1 {
            self.errors.push(CompileError::general(
                &format!(
                    "clkgate `{}` must have exactly 1 Clock input port",
                    c.name.name
                ),
                c.name.span,
            ));
        }
        if clk_out_ports.len() != 1 {
            self.errors.push(CompileError::general(
                &format!(
                    "clkgate `{}` must have exactly 1 Clock output port",
                    c.name.name
                ),
                c.name.span,
            ));
        }

        // Check domains match
        if clk_in_ports.len() == 1 && clk_out_ports.len() == 1 {
            if let (TypeExpr::Clock(d_in), TypeExpr::Clock(d_out)) =
                (&clk_in_ports[0].ty, &clk_out_ports[0].ty)
            {
                if d_in.name != d_out.name {
                    self.errors.push(CompileError::general(
                        &format!("clkgate `{}`: input clock domain `{}` must match output clock domain `{}`",
                                 c.name.name, d_in.name, d_out.name),
                        c.name.span,
                    ));
                }
            }
        }

        // Must have enable port (Bool input)
        let has_enable = c
            .ports
            .iter()
            .any(|p| p.name.name == "enable" && p.direction == Direction::In);
        if !has_enable {
            self.errors.push(CompileError::general(
                &format!(
                    "clkgate `{}` is missing required `enable: in Bool` port",
                    c.name.name
                ),
                c.name.span,
            ));
        }
    }

    // ── Counter ───────────────────────────────────────────────────────────────

    pub(crate) fn check_counter(&mut self, c: &crate::ast::CounterDecl) {
        self.check_pascal_case(&c.name);
        for p in &c.params {
            self.check_upper_snake(&p.name);
            self.check_param_where_default(p);
        }
        for p in &c.ports {
            self.check_snake_case(&p.name);
        }
    }

    // ── Arbiter ───────────────────────────────────────────────────────────────

    pub(crate) fn check_arbiter(&mut self, a: &crate::ast::ArbiterDecl) {
        use crate::ast::ArbiterPolicy;
        self.check_pascal_case(&a.name);
        for p in &a.params {
            self.check_upper_snake(&p.name);
            self.check_param_where_default(p);
        }
        for p in &a.ports {
            self.check_snake_case(&p.name);
        }
        for pa in &a.port_arrays {
            self.check_snake_case(&pa.name);
            for s in &pa.signals {
                self.check_array_signal_not_sv_reserved(&pa.name, &s.name);
            }
        }
        // Validate latency
        if a.latency < 1 {
            self.errors.push(CompileError::general(
                "arbiter latency must be >= 1",
                a.name.span,
            ));
        }
        // Validate hook for custom policy
        if let ArbiterPolicy::Custom(ref fn_ident) = a.policy {
            // The hook binds a policy function defined alongside the arbiter
            // body; an `.archi` stub carries neither, and emitting the hook
            // would only move the failure to "unknown function".
            let Some(hook) = a.hook.as_ref() else {
                if !a.common.is_interface {
                    self.errors.push(CompileError::general(
                        &format!(
                            "custom policy `{}` requires a `hook grant_select` declaration",
                            fn_ident.name
                        ),
                        fn_ident.span,
                    ));
                }
                return;
            };
            // Verify the hook's bound function name matches the policy name
            if hook.fn_name.name != fn_ident.name {
                self.errors.push(CompileError::general(
                    &format!(
                        "hook function `{}` does not match policy name `{}`",
                        hook.fn_name.name, fn_ident.name
                    ),
                    hook.fn_name.span,
                ));
            }
            // Verify the function exists in the compilation unit
            let fn_exists = self.source.items.iter().any(|item| {
                if let crate::ast::Item::Function(f) = item {
                    f.name.name == fn_ident.name
                } else {
                    false
                }
            });
            if !fn_exists {
                self.errors.push(CompileError::general(
                    &format!("function `{}` not found", fn_ident.name),
                    fn_ident.span,
                ));
            }
            // Verify hook argument bindings reference declared ports or params
            let port_names: Vec<&str> = a.ports.iter().map(|p| p.name.name.as_str()).collect();
            let param_names: Vec<&str> = a.params.iter().map(|p| p.name.name.as_str()).collect();
            let hook_param_names: Vec<&str> =
                hook.params.iter().map(|p| p.name.name.as_str()).collect();
            // Hook parameter names must not shadow arbiter port names — the
            // codegen emits the function inside the module, so a name collision
            // produces SV VARHIDDEN warnings.
            for hp in &hook.params {
                if port_names.contains(&hp.name.name.as_str()) {
                    self.errors.push(CompileError::general(
                        &format!(
                            "hook parameter `{}` shadows arbiter port of the same name. \
                             Rename the hook parameter (e.g. `{}s`) or the port.",
                            hp.name.name, hp.name.name,
                        ),
                        hp.name.span,
                    ));
                }
            }
            // Codegen only ever substitutes two hook-parameter names with a
            // real signal: `req_mask` -> the requester valid vector, and
            // `last_grant` -> the fairness state register (see
            // `emit_arbiter_custom` in codegen/arbiter.rs). Any other
            // argument in the `= FnName(...)` binding is emitted into the
            // generated SV *verbatim* as a bare identifier, so it must
            // already be the name of a real signal — an arbiter port or
            // param — not the hook's own declared parameter name. The hook
            // parameter list is only the expected signature; echoing one of
            // its (non-req_mask/last_grant) names back in the binding
            // produces an identifier with no SV declaration anywhere
            // (arch#827 P4.3: `examples/arbiter_custom_hook.arch` did
            // exactly this with a hook-only `qos_in` instead of its actual
            // `qos` port — undetected by `arch check`, a Verilator/iverilog
            // "can't find definition" downstream).
            for arg in &hook.fn_args {
                let is_reserved_internal = arg.name == "req_mask" || arg.name == "last_grant";
                if is_reserved_internal
                    || port_names.contains(&arg.name.as_str())
                    || param_names.contains(&arg.name.as_str())
                {
                    continue;
                }
                if hook_param_names.contains(&arg.name.as_str()) {
                    self.errors.push(CompileError::general(
                        &format!(
                            "hook argument `{}` names a hook parameter, not a signal — hook \
                             parameters other than `req_mask`/`last_grant` only declare the \
                             expected signature and have no SV net of their own. Pass the \
                             arbiter port or param that supplies the value instead (its own \
                             name, not the hook parameter name).",
                            arg.name
                        ),
                        arg.span,
                    ));
                } else {
                    self.errors.push(CompileError::general(
                        &format!(
                            "hook argument `{}` is not `req_mask`, `last_grant`, or a declared \
                             arbiter port/param",
                            arg.name
                        ),
                        arg.span,
                    ));
                }
            }
        } else if a.hook.is_some() {
            self.warnings.push(CompileWarning {
                message: "hook is ignored for built-in arbiter policies".to_string(),
                span: a.hook.as_ref().unwrap().span,
            });
        }
    }

    // ── Regfile ───────────────────────────────────────────────────────────────

    pub(crate) fn check_regfile(&mut self, r: &crate::ast::RegfileDecl) {
        self.check_pascal_case(&r.name);
        for p in &r.params {
            self.check_upper_snake(&p.name);
            self.check_param_where_default(p);
        }
        for p in &r.ports {
            self.check_snake_case(&p.name);
        }
        if let Some(rp) = &r.read_ports {
            self.check_snake_case(&rp.name);
            for s in &rp.signals {
                self.check_array_signal_not_sv_reserved(&rp.name, &s.name);
            }
        }
        if let Some(wp) = &r.write_ports {
            self.check_snake_case(&wp.name);
            for s in &wp.signals {
                self.check_array_signal_not_sv_reserved(&wp.name, &s.name);
            }
        }
    }
    // ── Pipeline ──────────────────────────────────────────────────────────────

    /// Walk a body item and report any `<Stage>.<field>` reference
    /// whose target stage is more than one hop from the owning stage.
    /// Stall conditions, flush directives, and forward directives are
    /// hazard signals and live outside the body — they're intentionally
    /// exempt from this check.
    fn collect_pipeline_cross_stage_refs(
        &mut self,
        item: &ModuleBodyItem,
        cur_idx: usize,
        stage_idx: &HashMap<&str, usize>,
        cur_name: &str,
    ) {
        match item {
            ModuleBodyItem::CombBlock(cb) => {
                for s in &cb.stmts {
                    self.walk_pipeline_comb_stmt(s, cur_idx, stage_idx, cur_name);
                }
            }
            ModuleBodyItem::RegBlock(rb) => {
                for s in &rb.stmts {
                    self.walk_pipeline_stmt(s, cur_idx, stage_idx, cur_name);
                }
            }
            ModuleBodyItem::LetBinding(lb) => {
                self.check_pipeline_cross_stage_expr(&lb.value, cur_idx, stage_idx, cur_name);
            }
            ModuleBodyItem::RegDecl(rd) => {
                if let Some(init) = &rd.init {
                    self.check_pipeline_cross_stage_expr(init, cur_idx, stage_idx, cur_name);
                }
                if let RegReset::Inherit(_, val) | RegReset::Explicit(_, _, _, val) = &rd.reset {
                    self.check_pipeline_cross_stage_expr(val, cur_idx, stage_idx, cur_name);
                }
            }
            _ => {}
        }
    }

    fn walk_pipeline_comb_stmt(
        &mut self,
        s: &Stmt,
        cur_idx: usize,
        stage_idx: &HashMap<&str, usize>,
        cur_name: &str,
    ) {
        match s {
            Stmt::Assign(a) => {
                self.check_pipeline_cross_stage_expr(&a.value, cur_idx, stage_idx, cur_name);
            }
            Stmt::IfElse(ie) => {
                self.check_pipeline_cross_stage_expr(&ie.cond, cur_idx, stage_idx, cur_name);
                for s in &ie.then_stmts {
                    self.walk_pipeline_comb_stmt(s, cur_idx, stage_idx, cur_name);
                }
                for s in &ie.else_stmts {
                    self.walk_pipeline_comb_stmt(s, cur_idx, stage_idx, cur_name);
                }
            }
            _ => {}
        }
    }

    fn walk_pipeline_stmt(
        &mut self,
        s: &Stmt,
        cur_idx: usize,
        stage_idx: &HashMap<&str, usize>,
        cur_name: &str,
    ) {
        match s {
            Stmt::Assign(a) => {
                self.check_pipeline_cross_stage_expr(&a.value, cur_idx, stage_idx, cur_name);
            }
            Stmt::IfElse(ie) => {
                self.check_pipeline_cross_stage_expr(&ie.cond, cur_idx, stage_idx, cur_name);
                for s in &ie.then_stmts {
                    self.walk_pipeline_stmt(s, cur_idx, stage_idx, cur_name);
                }
                for s in &ie.else_stmts {
                    self.walk_pipeline_stmt(s, cur_idx, stage_idx, cur_name);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn check_pipeline_cross_stage_expr(
        &mut self,
        expr: &Expr,
        cur_idx: usize,
        stage_idx: &HashMap<&str, usize>,
        cur_name: &str,
    ) {
        match &expr.kind {
            ExprKind::FieldAccess(base, _field) => {
                if let ExprKind::Ident(name) = &base.kind {
                    if let Some(&j) = stage_idx.get(name.as_str()) {
                        // Only flag backward references that *skip* a stage,
                        // i.e. j < cur_idx - 1. These bypass the intermediate
                        // stages' registers and emit a direct combinational
                        // path. Self (j == cur_idx) and previous-stage
                        // (j + 1 == cur_idx) reads are the canonical data-flow
                        // patterns. Forward references (j > cur_idx) are
                        // hazard reads — Decode reading Execute for forwarding
                        // / load-use stall — and are intentional.
                        if j + 1 < cur_idx {
                            let hops = cur_idx - j;
                            self.errors.push(CompileError::general(
                                &format!(
                                    "pipeline stage `{cur_name}` references stage `{name}` ({hops} stages back), bypassing the intermediate stages' registers. This emits a direct combinational path that silently breaks timing. Pass the value forward through stage registers (one register per intermediate stage). Forward references (Decode reading Execute, etc.) are allowed because they're hazard reads, but backward references must go through registered pipeline state.",
                                ),
                                expr.span,
                            ));
                        }
                    }
                }
                // Recurse to catch nested cases like `Stage.field.bit`.
                self.check_pipeline_cross_stage_expr(base, cur_idx, stage_idx, cur_name);
            }
            ExprKind::Binary(_, l, r) => {
                self.check_pipeline_cross_stage_expr(l, cur_idx, stage_idx, cur_name);
                self.check_pipeline_cross_stage_expr(r, cur_idx, stage_idx, cur_name);
            }
            ExprKind::Unary(_, e)
            | ExprKind::Cast(e, _)
            | ExprKind::Clog2(e)
            | ExprKind::Onehot(e)
            | ExprKind::Signed(e)
            | ExprKind::Unsigned(e)
            | ExprKind::LatencyAt(e, _)
            | ExprKind::SvaNext(_, e) => {
                self.check_pipeline_cross_stage_expr(e, cur_idx, stage_idx, cur_name);
            }
            ExprKind::Index(b, i) => {
                self.check_pipeline_cross_stage_expr(b, cur_idx, stage_idx, cur_name);
                self.check_pipeline_cross_stage_expr(i, cur_idx, stage_idx, cur_name);
            }
            ExprKind::BitSlice(b, hi, lo) => {
                self.check_pipeline_cross_stage_expr(b, cur_idx, stage_idx, cur_name);
                self.check_pipeline_cross_stage_expr(hi, cur_idx, stage_idx, cur_name);
                self.check_pipeline_cross_stage_expr(lo, cur_idx, stage_idx, cur_name);
            }
            ExprKind::PartSelect(b, s, w, _) => {
                self.check_pipeline_cross_stage_expr(b, cur_idx, stage_idx, cur_name);
                self.check_pipeline_cross_stage_expr(s, cur_idx, stage_idx, cur_name);
                self.check_pipeline_cross_stage_expr(w, cur_idx, stage_idx, cur_name);
            }
            ExprKind::Ternary(c, t, e) => {
                self.check_pipeline_cross_stage_expr(c, cur_idx, stage_idx, cur_name);
                self.check_pipeline_cross_stage_expr(t, cur_idx, stage_idx, cur_name);
                self.check_pipeline_cross_stage_expr(e, cur_idx, stage_idx, cur_name);
            }
            ExprKind::Concat(xs) | ExprKind::FunctionCall(_, xs) => {
                for x in xs {
                    self.check_pipeline_cross_stage_expr(x, cur_idx, stage_idx, cur_name);
                }
            }
            ExprKind::Repeat(n, x) => {
                self.check_pipeline_cross_stage_expr(n, cur_idx, stage_idx, cur_name);
                self.check_pipeline_cross_stage_expr(x, cur_idx, stage_idx, cur_name);
            }
            ExprKind::MethodCall(recv, _, args) => {
                self.check_pipeline_cross_stage_expr(recv, cur_idx, stage_idx, cur_name);
                for a in args {
                    self.check_pipeline_cross_stage_expr(a, cur_idx, stage_idx, cur_name);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn check_pipeline(&mut self, p: &PipelineDecl) {
        self.check_pascal_case(&p.name);

        // An `.archi` stub has no stages, so the body-driven checks below
        // (every output driven, every stage registered) would reject a
        // perfectly good interface. Same short-circuit as `check_module` and
        // `check_fsm`; the port signature is still recorded for parent-side
        // instantiation checking.
        if p.common.is_interface {
            return;
        }

        for param in &p.params {
            self.check_upper_snake(&param.name);
            self.check_param_where_default(param);
        }
        for port in &p.ports {
            self.check_snake_case(&port.name);
        }

        let stage_names: Vec<&str> = p.stages.iter().map(|s| s.name.name.as_str()).collect();

        for stage in &p.stages {
            self.check_pascal_case(&stage.name);

            // Every stage must have at least one RegDecl + RegBlock (always on)
            let has_reg = stage
                .body
                .iter()
                .any(|i| matches!(i, ModuleBodyItem::RegDecl(_)));
            let has_always = stage
                .body
                .iter()
                .any(|i| matches!(i, ModuleBodyItem::RegBlock(_)));

            if !has_reg || !has_always {
                self.errors.push(CompileError::general(
                    &format!(
                        "pipeline stage `{}` has no registers; every stage must capture data into at least one register",
                        stage.name.name
                    ),
                    stage.name.span,
                ));
            }

            // Check naming within stage body
            for item in &stage.body {
                match item {
                    ModuleBodyItem::RegDecl(r) => self.check_snake_case(&r.name),
                    ModuleBodyItem::LetBinding(l) => self.check_snake_case(&l.name),
                    ModuleBodyItem::PipeRegDecl(p) => self.check_snake_case(&p.name),
                    ModuleBodyItem::Inst(inst) => self.check_snake_case(&inst.name),
                    _ => {}
                }
                // Reject bare-ident `<=` inside `for` loops in stage seq blocks.
                if let ModuleBodyItem::RegBlock(rb) = item {
                    for s in &rb.stmts {
                        Self::reject_bare_assign_in_for(s, false, &mut self.errors);
                    }
                }
            }
        }

        // Cross-stage span check: in a stage's body (data path),
        // `<Stage>.<field>` references are allowed only for self
        // (`<Stage_i>.<field>`) and the immediately preceding stage
        // (`<Stage_{i-1}>.<field>`). References that span more than one
        // hop emit a direct combinational path through the pipeline,
        // bypassing the intermediate stages' registers — silently
        // breaks timing. Hazard expressions (stall_cond / flush /
        // forward) live outside `stage.body` and are intentionally
        // exempt.
        let stage_idx: HashMap<&str, usize> = stage_names
            .iter()
            .enumerate()
            .map(|(i, n)| (*n, i))
            .collect();
        for (i, stage) in p.stages.iter().enumerate() {
            for item in &stage.body {
                self.collect_pipeline_cross_stage_refs(item, i, &stage_idx, &stage.name.name);
            }
        }

        // Validate flush targets are declared stages
        for flush in &p.flush_directives {
            if !stage_names.contains(&flush.target_stage.name.as_str()) {
                self.errors.push(CompileError::general(
                    &format!(
                        "flush target `{}` is not a declared stage in pipeline `{}`",
                        flush.target_stage.name, p.name.name
                    ),
                    flush.target_stage.span,
                ));
            }
        }

        // Check output ports are driven (at least one comb block in some stage assigns them)
        let mut driven: HashSet<String> = HashSet::new();
        for stage in &p.stages {
            for item in &stage.body {
                if let ModuleBodyItem::CombBlock(cb) = item {
                    Self::collect_comb_stmt_targets(&cb.stmts, &mut driven);
                    // `collect_comb_stmt_targets` above only tells us a target
                    // is assigned on SOME path (e.g. one arm of an if/else) —
                    // it doesn't confirm every control path assigns it. Since
                    // `wire` isn't legal in a stage and `reg` can't be
                    // assigned in `comb`, an output port is the only
                    // comb-assignable target here, so `check_comb_latch`
                    // (the same no-implicit-latch analysis module bodies
                    // use) doubles as the pipeline stage's latch guard: a
                    // partial if/match with no covering else/wildcard arm is
                    // reported as "infers a latch" instead of being silently
                    // accepted or mis-reported as "not driven". See #557.
                    self.check_comb_latch(&cb.stmts, cb.span);
                }
                if let ModuleBodyItem::Inst(inst) = item {
                    for conn in &inst.connections {
                        if conn.direction == ConnectDir::Output {
                            if let ExprKind::Ident(name) = &conn.signal.kind {
                                driven.insert(name.clone());
                            }
                        }
                    }
                }
            }
        }
        for port in &p.ports {
            if port.direction == Direction::Out && !driven.contains(&port.name.name) {
                self.errors.push(CompileError::UndriveOutput {
                    name: port.name.name.clone(),
                    span: crate::diagnostics::span_to_source_span(port.name.span),
                });
            }
        }

        // A `pipeline` exists to stage a datapath: every output must come from
        // a stage register, never from a combinational path through an input
        // port. A comb passthrough (`comb out = in`, or `out = f(in)`, possibly
        // via a `let`/`wire`) defeats the construct's purpose AND breaks a
        // soundness assumption downstream — the whole-design comb-loop detector
        // models a pipeline inst as having registered (PURE) outputs, so a real
        // comb input→output path inside one would let a feedback loop routed
        // through the pipeline go undetected (Verilator flags it `UNOPTFLAT`).
        // Reject it here; the combinational logic belongs in a wrapping
        // `module` whose result the pipeline then registers.
        self.check_pipeline_no_comb_input_to_output(p);

        // Warn when a wait-stage's idle fast-path can collapse an
        // inter-wait assignment into the same cycle as the assignment that
        // follows the next wait boundary (see #590 — fixed by emitting the
        // next group's pre-assigns on the fast-path edge, but if the wait
        // condition is already true at dispatch, both writes still land on
        // the same clock edge and the pre-wait value is never observable).
        for stage in &p.stages {
            self.check_pipeline_wait_stage_collapse(stage);
        }
    }

    /// See #590. Partition a wait-stage's `seq` statements into the same
    /// [pre-assigns, wait, pre-assigns, wait, ..., trailing] groups the
    /// codegen (`emit_pipeline_wait_stage_ff` in `src/codegen/pipeline.rs`)
    /// and sim codegen (`emit_pipeline_sim_wait_stage` in
    /// `src/sim_codegen/pipeline.rs`) use, and warn on any register that is
    /// assigned in both the group before the first wait and the group that
    /// runs immediately after it — those two groups can now execute back to
    /// back in a single cycle via the idle fast-path (state 0), in which
    /// case the second write silently wins.
    fn check_pipeline_wait_stage_collapse(&mut self, stage: &StageDecl) {
        let mut seq_stmts: &[Stmt] = &[];
        for item in &stage.body {
            if let ModuleBodyItem::RegBlock(rb) = item {
                seq_stmts = &rb.stmts;
                break;
            }
        }
        if seq_stmts.is_empty() {
            return;
        }

        struct WaitGroup<'a> {
            pre_assigns: Vec<&'a Stmt>,
            wait_span: Span,
        }

        let mut groups: Vec<WaitGroup> = Vec::new();
        let mut cur_assigns: Vec<&Stmt> = Vec::new();
        for stmt in seq_stmts {
            match stmt {
                Stmt::WaitUntil(_, span) => {
                    groups.push(WaitGroup {
                        pre_assigns: std::mem::take(&mut cur_assigns),
                        wait_span: *span,
                    });
                }
                Stmt::DoUntil { span, .. } => {
                    groups.push(WaitGroup {
                        pre_assigns: std::mem::take(&mut cur_assigns),
                        wait_span: *span,
                    });
                }
                other => cur_assigns.push(other),
            }
        }
        let trailing = std::mem::take(&mut cur_assigns);

        if groups.is_empty() {
            return;
        }

        // The two groups that the idle-state fast path can now run back to
        // back on the same clock edge: group[0].pre_assigns, followed by
        // either group[1].pre_assigns (2+ waits) or `trailing` (exactly 1
        // wait — see the `if (cond) { trailing }` fast-path arm in codegen).
        let second: &[&Stmt] = if groups.len() > 1 {
            &groups[1].pre_assigns
        } else {
            &trailing
        };
        if second.is_empty() {
            return;
        }

        let mut first_targets: HashSet<String> = HashSet::new();
        for s in &groups[0].pre_assigns {
            Self::collect_stmt_targets(std::slice::from_ref(*s), &mut first_targets);
        }
        if first_targets.is_empty() {
            return;
        }

        let mut second_targets: HashSet<String> = HashSet::new();
        for s in second {
            Self::collect_stmt_targets(std::slice::from_ref(*s), &mut second_targets);
        }

        let wait_span = groups[0].wait_span;
        let mut names: Vec<&String> = first_targets.intersection(&second_targets).collect();
        names.sort();
        for name in names {
            self.warnings.push(CompileWarning {
                message: format!(
                    "register '{name}' is assigned both before and after a `wait` in stage `{}`; when the wait condition is already true at dispatch both assignments execute in the same cycle and the last write wins — the pre-wait value is never observable on the fast path",
                    stage.name.name
                ),
                span: wait_span,
            });
        }
    }

    /// Reject any `pipeline` output port that combinationally depends on an
    /// input port (directly, or transitively through `let`/`wire`/comb
    /// intermediates, including `if`/`match` guards). Reading a register —
    /// local (`result`) or cross-stage (`Fetch.captured`) — is safe: that
    /// breaks the comb path. See the call site for the rationale.
    fn check_pipeline_no_comb_input_to_output(&mut self, p: &PipelineDecl) {
        use std::collections::HashSet;
        let input_ports: HashSet<String> = p
            .ports
            .iter()
            .filter(|pt| pt.direction == Direction::In)
            .map(|pt| pt.name.name.clone())
            .collect();
        let output_ports: HashSet<String> = p
            .ports
            .iter()
            .filter(|pt| pt.direction == Direction::Out)
            .map(|pt| pt.name.name.clone())
            .collect();
        if input_ports.is_empty() || output_ports.is_empty() {
            return;
        }

        // Registers across all stages — reading one breaks the comb path, so a
        // register name is never tainted (`Stage.reg` surfaces as the stage
        // ident via `collect_expr_idents`, so cross-stage reg reads are safe
        // too).
        let mut reg_names: HashSet<String> = HashSet::new();
        for stage in &p.stages {
            for item in &stage.body {
                match item {
                    ModuleBodyItem::RegDecl(r) => {
                        reg_names.insert(r.name.name.clone());
                    }
                    ModuleBodyItem::PipeRegDecl(pr) => {
                        reg_names.insert(pr.name.name.clone());
                    }
                    _ => {}
                }
            }
        }

        // Every combinational driver: (target-base-name, idents-read, span).
        // `idents-read` folds in the value plus any enclosing if/match guards.
        let mut drivers: Vec<(String, HashSet<String>, crate::lexer::Span)> = Vec::new();
        for stage in &p.stages {
            for item in &stage.body {
                match item {
                    ModuleBodyItem::LetBinding(lb) => {
                        let mut reads = HashSet::new();
                        crate::comb_graph::collect_expr_idents(&lb.value, &mut reads);
                        drivers.push((lb.name.name.clone(), reads, lb.name.span));
                    }
                    ModuleBodyItem::CombBlock(cb) => {
                        Self::collect_pipeline_comb_drivers(
                            &cb.stmts,
                            &HashSet::new(),
                            &mut drivers,
                        );
                    }
                    _ => {}
                }
            }
        }

        // Taint fixpoint: a signal is input-tainted if it reads an input port
        // or another tainted signal (and isn't a register).
        let mut tainted: HashSet<String> = input_ports.clone();
        let mut changed = true;
        while changed {
            changed = false;
            for (tgt, reads, _) in &drivers {
                if reg_names.contains(tgt) || tainted.contains(tgt) {
                    continue;
                }
                if reads.iter().any(|id| tainted.contains(id)) {
                    tainted.insert(tgt.clone());
                    changed = true;
                }
            }
        }

        // Flag output ports driven combinationally from a tainted expression.
        for (tgt, reads, span) in &drivers {
            if !output_ports.contains(tgt) {
                continue;
            }
            let direct_input = reads.iter().find(|id| input_ports.contains(*id)).cloned();
            let via = reads
                .iter()
                .find(|id| tainted.contains(*id) && !input_ports.contains(*id))
                .cloned();
            let src_desc = match (&direct_input, &via) {
                (Some(inp), _) => format!("input port `{inp}`"),
                (None, Some(v)) => format!("`{v}` (combinationally derived from a pipeline input)"),
                (None, None) => continue,
            };
            self.errors.push(CompileError::general(
                &format!(
                    "pipeline `{}` output port `{}` is driven combinationally from {}; a `pipeline` output must come from a stage register, not a combinational path through an input. Move the combinational logic into a wrapping `module` and register the result in the pipeline.",
                    p.name.name, tgt, src_desc
                ),
                *span,
            ));
        }
    }

    /// Recursively collect `(target-base, idents-read, span)` for every
    /// combinational assignment under `stmts`, threading enclosing `if`/`match`
    /// guard idents into each driver's read set.
    fn collect_pipeline_comb_drivers(
        stmts: &[Stmt],
        guards: &std::collections::HashSet<String>,
        out: &mut Vec<(
            String,
            std::collections::HashSet<String>,
            crate::lexer::Span,
        )>,
    ) {
        use crate::comb_graph::collect_expr_idents;
        for s in stmts {
            match s {
                Stmt::Assign(a) => {
                    if let Some(tgt) = Self::pipe_assign_base_name(&a.target) {
                        let mut reads = guards.clone();
                        collect_expr_idents(&a.value, &mut reads);
                        out.push((tgt, reads, a.span));
                    }
                }
                Stmt::IfElse(ie) => {
                    let mut g = guards.clone();
                    collect_expr_idents(&ie.cond, &mut g);
                    Self::collect_pipeline_comb_drivers(&ie.then_stmts, &g, out);
                    Self::collect_pipeline_comb_drivers(&ie.else_stmts, &g, out);
                }
                Stmt::Match(m) => {
                    let mut g = guards.clone();
                    collect_expr_idents(&m.scrutinee, &mut g);
                    for arm in &m.arms {
                        Self::collect_pipeline_comb_drivers(&arm.body, &g, out);
                    }
                }
                Stmt::For(fl) => {
                    Self::collect_pipeline_comb_drivers(&fl.body, guards, out);
                }
                _ => {}
            }
        }
    }

    /// The base port/signal name an assignment target writes — peels
    /// `Index`/`BitSlice`/`PartSelect` wrappers off a partial assignment.
    fn pipe_assign_base_name(e: &Expr) -> Option<String> {
        match &e.kind {
            ExprKind::Ident(n) => Some(n.clone()),
            ExprKind::Index(b, _)
            | ExprKind::BitSlice(b, _, _)
            | ExprKind::PartSelect(b, _, _, _) => Self::pipe_assign_base_name(b),
            _ => None,
        }
    }

    // ── Linklist ──────────────────────────────────────────────────────────────

    pub(crate) fn check_template(&mut self, t: &crate::ast::TemplateDecl) {
        self.check_pascal_case(&t.name);
        for p in &t.params {
            self.check_upper_snake(&p.name);
            self.check_param_where_default(p);
        }
        for p in &t.ports {
            self.check_snake_case(&p.name);
        }
        for pa in &t.port_arrays {
            self.check_snake_case(&pa.name);
            for s in &pa.signals {
                self.check_array_signal_not_sv_reserved(&pa.name, &s.name);
            }
        }
        for h in &t.hooks {
            self.check_snake_case(&h.name);
        }
    }

    /// Bus typecheck: deprecation warning for the legacy `handshake`
    /// keyword inside a bus (renamed to `handshake_channel` for
    /// consistency with `credit_channel` / `tlm_method`). Same soft
    /// nudge pattern as `port reg`; silenceable via
    /// `ARCH_NO_DEPRECATIONS=1`. Other bus-level rules (wire-flattening
    /// validity, channel param shapes) are enforced at the bus *use*
    /// site (port resolution + emit), not here.
    pub(crate) fn check_bus(&mut self, b: &crate::ast::BusDecl) {
        for p in &b.params {
            self.check_param_where_default(p);
        }
        if std::env::var("ARCH_NO_DEPRECATIONS").is_err() {
            for hs in &b.handshakes {
                if hs.legacy_handshake_kw {
                    self.warnings.push(CompileWarning {
                        message: format!(
                            "`handshake {name}: ...` is deprecated — use `handshake_channel {name}: ...` instead (identical semantics; matches the new `credit_channel` / `tlm_method` sibling sub-construct naming).",
                            name = hs.name.name
                        ),
                        span: hs.span,
                    });
                }
            }
        }
    }

    /// Package typecheck: recurses into the package's declared
    /// enums / structs / functions. Each contained item is checked the
    /// same way it would be at top level.
    pub(crate) fn check_package(&mut self, pkg: &crate::ast::PackageDecl) {
        for e in &pkg.enums {
            self.check_enum(e);
        }
        for s in &pkg.structs {
            self.check_struct(s);
        }
        for f in &pkg.functions {
            self.check_function(f);
        }
    }

    /// Extern packages have no ARCH-side values to validate.
    pub(crate) fn check_extern_package(&mut self, _ep: &crate::ast::ExternPackageDecl) {}

    pub(crate) fn check_linklist(&mut self, l: &crate::ast::LinklistDecl) {
        use crate::ast::LinklistKind;

        self.check_pascal_case(&l.name);
        for p in &l.params {
            self.check_upper_snake(&p.name);
            self.check_param_where_default(p);
        }
        for p in &l.ports {
            self.check_snake_case(&p.name);
        }

        // Required params: DEPTH (const) and DATA (type)
        let has_depth = l.params.iter().any(|p| p.name.name == "DEPTH");
        let has_data = l.params.iter().any(|p| p.name.name == "DATA");
        if !has_depth {
            self.errors.push(CompileError::general(
                &format!(
                    "linklist `{}` is missing required param `DEPTH: const`",
                    l.name.name
                ),
                l.name.span,
            ));
        }
        if !has_data {
            self.errors.push(CompileError::general(
                &format!(
                    "linklist `{}` is missing required param `DATA: type`",
                    l.name.name
                ),
                l.name.span,
            ));
        }

        // Required ports: clk and rst
        let has_clk = l
            .ports
            .iter()
            .any(|p| matches!(&p.ty, crate::ast::TypeExpr::Clock(_)));
        let has_rst = l
            .ports
            .iter()
            .any(|p| matches!(&p.ty, crate::ast::TypeExpr::Reset(_, _)));
        if !has_clk {
            self.errors.push(CompileError::general(
                &format!(
                    "linklist `{}` is missing required `clk: in Clock<...>` port",
                    l.name.name
                ),
                l.name.span,
            ));
        }
        if !has_rst {
            self.errors.push(CompileError::general(
                &format!(
                    "linklist `{}` is missing required `rst: in Reset<...>` port",
                    l.name.name
                ),
                l.name.span,
            ));
        }

        // `prev` op requires doubly or circular_doubly
        for op in &l.ops {
            self.check_snake_case(&op.name);
            for p in &op.ports {
                self.check_snake_case(&p.name);
            }

            if op.name.name == "prev"
                && !matches!(l.kind, LinklistKind::Doubly | LinklistKind::CircularDoubly)
            {
                self.errors.push(CompileError::general(
                    &format!(
                        "linklist `{}`: op `prev` requires `kind doubly` or `kind circular_doubly`",
                        l.name.name
                    ),
                    op.name.span,
                ));
            }

            // Known op names. NOTE: `length` is intentionally NOT an op — it is a
            // status port (`port length: out ...`) maintained by `track length:`.
            // It was previously listed here, which let `op length` type-check and
            // then hit the `unreachable!` in codegen (src/codegen/linklist.rs), since
            // there is no codegen arm for it. Keep this list in lockstep with the
            // dispatch arms in emit_ll_op_controller.
            let known_ops = [
                "alloc",
                "free",
                "insert_head",
                "insert_tail",
                "insert_after",
                "delete_head",
                "delete",
                "read_data",
                "write_data",
                "next",
                "prev",
            ];
            if !known_ops.contains(&op.name.name.as_str()) {
                self.errors.push(CompileError::general(
                    &format!(
                        "linklist `{}`: unknown op `{}`; known ops: {}",
                        l.name.name,
                        op.name.name,
                        known_ops.join(", ")
                    ),
                    op.name.span,
                ));
            }

            // The latencies the backends build. An op that changes a chain
            // takes two cycles; the three head and tail ops also have a
            // one-cycle form. Pool and read ops answer in the next cycle.
            let on = op.name.name.as_str();
            let latencies: &[u32] = match on {
                "insert_head" | "insert_tail" | "delete_head" => &[1, 2],
                "insert_after" | "delete" => &[2],
                _ => &[1],
            };
            if known_ops.contains(&on) && !latencies.contains(&op.latency) {
                let want = latencies
                    .iter()
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(" or ");
                self.errors.push(CompileError::general(
                    &format!(
                        "linklist `{}`: op `{}` has `latency: {}`, which is not built; use `latency: {}`",
                        l.name.name, on, op.latency, want
                    ),
                    op.name.span,
                ));
            }

            // Ops that change the list take turns, so a request can be
            // refused in any cycle. Without `req_ready` the caller cannot
            // tell.
            if linklist_op_changes_state(on) && !op.ports.iter().any(|p| p.name.name == "req_ready")
            {
                self.errors.push(CompileError::general(
                    &format!(
                        "linklist `{}`: op `{}` must declare `port req_ready: out Bool;` — a request is taken only in a cycle where `req_ready` is high",
                        l.name.name, on
                    ),
                    op.name.span,
                ));
            }
        }

        // ── Multi-head linklist (NUM_HEADS param) ──────────────────────────
        //
        // When NUM_HEADS > 1, ops that touch a specific chain (insert_*,
        // delete_*) must take a `req_head_idx` port of the right width so
        // the controller knows which head to index. When NUM_HEADS == 1,
        // the port must NOT appear (back-compat + avoids confusion).
        let num_heads = linklist_num_heads(l);
        let head_idx_w = if num_heads <= 1 {
            0
        } else {
            clog2_u32(num_heads)
        };
        let head_addressed = [
            "insert_head",
            "insert_tail",
            "insert_after",
            "delete_head",
            "delete",
        ];
        for op in &l.ops {
            let has_head_idx = op.ports.iter().any(|p| p.name.name == "req_head_idx");
            let is_head_addressed = head_addressed.contains(&op.name.name.as_str());
            if num_heads <= 1 && has_head_idx {
                self.errors.push(CompileError::general(
                    &format!(
                        "linklist `{}`: op `{}` declares `req_head_idx` but the linklist is single-head (no `param NUM_HEADS: const = N;` with N > 1). Remove the port, or set NUM_HEADS > 1 to opt into multi-head mode.",
                        l.name.name, op.name.name,
                    ),
                    op.name.span,
                ));
            }
            if num_heads > 1 && is_head_addressed && !has_head_idx {
                self.errors.push(CompileError::general(
                    &format!(
                        "linklist `{}`: op `{}` is a per-head op but the linklist has NUM_HEADS = {num_heads} and the op does not declare `req_head_idx: in UInt<{head_idx_w}>`. Add the port so the controller can route the op to the requested chain.",
                        l.name.name, op.name.name,
                    ),
                    op.name.span,
                ));
            }
            // Check req_head_idx width when it exists and the linklist is
            // multi-head. Expected width is ceil_log2(NUM_HEADS).
            if num_heads > 1 && has_head_idx {
                if let Some(p) = op.ports.iter().find(|p| p.name.name == "req_head_idx") {
                    if p.direction != crate::ast::Direction::In {
                        self.errors.push(CompileError::general(
                            &format!(
                                "linklist `{}`: `req_head_idx` must be an input port (`in UInt<{head_idx_w}>`)",
                                l.name.name,
                            ),
                            p.span,
                        ));
                    }
                    let width_ok = match &p.ty {
                        crate::ast::TypeExpr::UInt(w) => {
                            matches!(self.eval_const_expr(w, &HashMap::new()), Some(v) if v as u32 == head_idx_w)
                        }
                        _ => false,
                    };
                    if !width_ok {
                        self.errors.push(CompileError::general(
                            &format!(
                                "linklist `{}`: op `{}` declares `req_head_idx` with the wrong type. Expected `in UInt<{head_idx_w}>` for NUM_HEADS = {num_heads}.",
                                l.name.name, op.name.name,
                            ),
                            p.span,
                        ));
                    }
                }
            }
        }
    }

    pub(crate) fn check_function(&mut self, f: &FunctionDecl) {
        self.check_pascal_case(&f.name);
        for arg in &f.args {
            self.check_snake_case(&arg.name);
        }

        // Build local type environment with args
        let mut local_types: HashMap<String, Ty> = HashMap::new();
        for arg in &f.args {
            let ty = self.resolve_type_expr(&arg.ty, &f.name.name, &local_types);
            local_types.insert(arg.name.name.clone(), ty);
        }

        let expected_ret = self.resolve_type_expr(&f.ret_ty, &f.name.name, &local_types);

        self.check_function_body_items(&f.body, &f.name.name, &expected_ret, &mut local_types);

        // Verify all code paths return a value (no latches).
        if !Self::fn_body_always_returns(&f.body) {
            self.errors.push(CompileError::general(
                &format!(
                    "function `{}`: not all code paths return a value — \
                     add an `else` branch or a final `return` to prevent latch inference",
                    f.name.name
                ),
                f.span,
            ));
        }
    }

    fn check_function_body_items(
        &mut self,
        items: &[FunctionBodyItem],
        fn_name: &str,
        expected_ret: &Ty,
        local_types: &mut HashMap<String, Ty>,
    ) {
        for item in items {
            match item {
                FunctionBodyItem::Let(l) => {
                    self.check_snake_case(&l.name);
                    let val_ty = self.resolve_expr_type(&l.value, fn_name, local_types);
                    let ty = if let Some(ann) = &l.ty {
                        let expected = self.resolve_type_expr(ann, fn_name, local_types);
                        if let (Some(ew), Some(aw)) = (expected.width(), val_ty.width()) {
                            if !expr_is_shift(&l.value) {
                                self.check_shift_demand(&l.value, ew);
                            }
                            if ew > aw && expr_is_shift(&l.value) {
                                self.errors.push(CompileError::general(
                                    &format!(
                                        "shift result is UInt<{aw}> but target `{}` is UInt<{ew}>; \
                                         shifts do not widen. \
                                         To capture overflow, widen the operand first: `.zext<{ew}>() << n`",
                                        l.name.name
                                    ),
                                    l.value.span,
                                ));
                            }
                        }
                        expected
                    } else {
                        val_ty
                    };
                    local_types.insert(l.name.name.clone(), ty);
                }
                FunctionBodyItem::Return(expr) => {
                    let ret_ty = self.resolve_expr_type(expr, fn_name, local_types);
                    if let (Some(ew), Some(aw)) = (expected_ret.width(), ret_ty.width()) {
                        if !expr_is_shift(expr) {
                            self.check_shift_demand(expr, ew);
                        }
                        if ew > aw && expr_is_shift(expr) {
                            self.errors.push(CompileError::general(
                                &format!(
                                    "shift result is UInt<{aw}> but function `{}` returns UInt<{ew}>; \
                                     shifts do not widen. \
                                     To capture overflow, widen the operand first: `.zext<{ew}>() << n`",
                                    fn_name
                                ),
                                expr.span,
                            ));
                        }
                    }
                    if !matches!(ret_ty, Ty::Error | Ty::Todo)
                        && !matches!(expected_ret, Ty::Error | Ty::Todo)
                        && ret_ty != *expected_ret
                        && !types_compatible(expected_ret, &ret_ty)
                    {
                        self.warnings.push(CompileWarning {
                            message: format!(
                                "function `{}`: return type mismatch (declared {}, got {})",
                                fn_name,
                                expected_ret.display(),
                                ret_ty.display()
                            ),
                            span: expr.span,
                        });
                    }
                }
                FunctionBodyItem::Assign(a) => {
                    let target_ty = self.resolve_expr_type(&a.target, fn_name, local_types);
                    let val_ty = self.resolve_expr_type(&a.value, fn_name, local_types);
                    if let (Some(ew), Some(aw)) = (target_ty.width(), val_ty.width()) {
                        if !expr_is_shift(&a.value) {
                            self.check_shift_demand(&a.value, ew);
                        }
                        if ew > aw && expr_is_shift(&a.value) {
                            let target_name = match &a.target.kind {
                                ExprKind::Ident(id) => id.clone(),
                                _ => "target".to_string(),
                            };
                            self.errors.push(CompileError::general(
                                &format!(
                                    "shift result is UInt<{aw}> but target `{target_name}` is UInt<{ew}>; \
                                     shifts do not widen. \
                                     To capture overflow, widen the operand first: `.zext<{ew}>() << n`"
                                ),
                                a.value.span,
                            ));
                        }
                    }
                }
                FunctionBodyItem::IfElse(ie) => {
                    self.resolve_expr_type(&ie.cond, fn_name, local_types);
                    self.check_function_body_items(
                        &ie.then_body,
                        fn_name,
                        expected_ret,
                        local_types,
                    );
                    self.check_function_body_items(
                        &ie.else_body,
                        fn_name,
                        expected_ret,
                        local_types,
                    );
                }
                FunctionBodyItem::For(ff) => {
                    self.for_iters.push(ff.var.name.clone());
                    local_types.insert(ff.var.name.clone(), Ty::UInt(32));
                    self.check_function_body_items(&ff.body, fn_name, expected_ret, local_types);
                    self.for_iters.pop();
                }
            }
        }
    }

    /// Check whether a function body always reaches a `return` on every code path.
    fn fn_body_always_returns(body: &[FunctionBodyItem]) -> bool {
        // Walk backwards: if the last statement guarantees a return, we're good.
        for item in body.iter().rev() {
            match item {
                FunctionBodyItem::Return(_) => return true,
                FunctionBodyItem::IfElse(ie) => {
                    // Both branches must return, AND else must exist
                    if !ie.else_body.is_empty()
                        && Self::fn_body_always_returns(&ie.then_body)
                        && Self::fn_body_always_returns(&ie.else_body)
                    {
                        return true;
                    }
                    // If the if/else doesn't fully return, keep scanning backwards
                    // (there might be a return after the if)
                    continue;
                }
                FunctionBodyItem::For(_) => {
                    // For loops may execute 0 times — can't guarantee return
                    continue;
                }
                FunctionBodyItem::Let(_) | FunctionBodyItem::Assign(_) => {
                    // Not a return — keep scanning
                    continue;
                }
            }
        }
        false
    }
}

/// Does `cond` contain a top-level AND-conjunct that is the channel's positive
/// guard? Used by the handshake-read lint to decide whether an enclosing `if`
/// condition properly guards a payload read.
///
/// Accepted patterns:
/// - `port.valid` / `port.req`                 (exact level guard)
/// - `port.req != port.ack`                    (2-phase pending guard)
/// - `guard && X`                              (AND conjunct, either side)
/// - `(guard) && X`                            (parens are transparent in AST)
///
/// Not accepted:
/// - `port.valid || X`                         (not guaranteed)
/// - `let g = port.valid; if g ...`            (v1 does not trace lets)
/// - `!port.valid` / else branch               (negation not modeled)
fn cond_contains_guard(cond: &Expr, port: &str, guard: &HandshakePayloadGuard) -> bool {
    match &cond.kind {
        ExprKind::FieldAccess(base, field) => {
            matches!(guard, HandshakePayloadGuard::Field(guard_field)
                if matches!(&base.kind, ExprKind::Ident(p) if p == port)
                    && field.name == *guard_field)
        }
        ExprKind::Binary(BinOp::Neq, lhs, rhs) => {
            matches!(guard, HandshakePayloadGuard::ReqAck2PhasePending { req_field, ack_field }
                if (expr_is_port_field(lhs, port, req_field)
                    && expr_is_port_field(rhs, port, ack_field))
                    || (expr_is_port_field(lhs, port, ack_field)
                        && expr_is_port_field(rhs, port, req_field)))
        }
        ExprKind::Binary(BinOp::And, lhs, rhs) | ExprKind::Binary(BinOp::BitAnd, lhs, rhs) => {
            cond_contains_guard(lhs, port, guard) || cond_contains_guard(rhs, port, guard)
        }
        _ => false,
    }
}

fn expr_is_port_field(expr: &Expr, port: &str, field_name: &str) -> bool {
    match &expr.kind {
        ExprKind::FieldAccess(base, field) => {
            matches!(&base.kind, ExprKind::Ident(p) if p == port) && field.name == field_name
        }
        _ => false,
    }
}

/// Returns true if the expression's top-level operation is a shift (`<<` or `>>`).
fn is_unsized_int_literal(e: &Expr) -> bool {
    matches!(
        &e.kind,
        ExprKind::Literal(LitKind::Dec(_) | LitKind::Hex(_) | LitKind::Bin(_))
    )
}

fn expr_is_shift(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Binary(BinOp::Shl | BinOp::Shr, _, _))
}

// ── Operator precedence ambiguity pass ──────────────────────────────────────
//
// Enforces explicit parens for common precedence footguns. A child is a "naked
// binary" if it's a Binary expr without explicit parens.

#[derive(Copy, Clone, PartialEq, Eq)]
enum OpClass {
    Bitwise,    // & | ^
    Comparison, // == != < > <= >=
    Logical,    // and or implies
    Shift,      // << >>
    Arith,      // + - +% -% * *% / %
}

fn classify(op: BinOp) -> OpClass {
    match op {
        BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => OpClass::Bitwise,
        BinOp::Eq | BinOp::Neq | BinOp::Lt | BinOp::Gt | BinOp::Lte | BinOp::Gte => {
            OpClass::Comparison
        }
        BinOp::And | BinOp::Or | BinOp::Implies | BinOp::ImpliesNext => OpClass::Logical,
        BinOp::Shl | BinOp::Shr => OpClass::Shift,
        BinOp::Add
        | BinOp::Sub
        | BinOp::Mul
        | BinOp::Div
        | BinOp::Mod
        | BinOp::AddWrap
        | BinOp::SubWrap
        | BinOp::MulWrap => OpClass::Arith,
    }
}

/// If `child` is a naked Binary expression, return its operator class + span.
fn naked_binary_class(child: &Expr) -> Option<(OpClass, BinOp, Span)> {
    if child.parenthesized {
        return None;
    }
    if let ExprKind::Binary(op, _, _) = &child.kind {
        Some((classify(*op), *op, child.span))
    } else {
        None
    }
}

fn check_precedence_expr(e: &Expr, errors: &mut Vec<CompileError>) {
    match &e.kind {
        ExprKind::Binary(op, lhs, rhs) => {
            let parent = classify(*op);
            for child in [lhs.as_ref(), rhs.as_ref()] {
                if let Some((cclass, cop, cspan)) = naked_binary_class(child) {
                    // Helper: name for an OpClass
                    let class_name = |c: OpClass| match c {
                        OpClass::Bitwise => "bitwise",
                        OpClass::Comparison => "comparison",
                        OpClass::Logical => "logical",
                        OpClass::Shift => "shift",
                        OpClass::Arith => "arithmetic",
                    };
                    let pair_check = |a: OpClass, b: OpClass| -> bool {
                        (parent == a && cclass == b) || (parent == b && cclass == a)
                    };

                    // Rule 1: bitwise vs comparison
                    // e.g. `a & mask == 0` → parses as `a & (mask == 0)`
                    if pair_check(OpClass::Bitwise, OpClass::Comparison) {
                        errors.push(CompileError::general(
                            &format!(
                                "ambiguous precedence: mixing {p_name} (`{op}`) with {c_name} (`{cop}`) — wrap one side in parens",
                                p_name = class_name(parent),
                                c_name = class_name(cclass),
                            ),
                            cspan,
                        ));
                    }
                    // Rule 2: bitwise vs logical (and/or)
                    else if pair_check(OpClass::Bitwise, OpClass::Logical) {
                        errors.push(CompileError::general(
                            &format!(
                                "ambiguous precedence: mixing {p_name} (`{op}`) with {c_name} (`{cop}`) — wrap one side in parens",
                                p_name = class_name(parent),
                                c_name = class_name(cclass),
                            ),
                            cspan,
                        ));
                    }
                    // Rule 4: shift vs arithmetic
                    // e.g. `1 << bit + 1` → `1 << (bit + 1)`
                    else if pair_check(OpClass::Shift, OpClass::Arith) {
                        errors.push(CompileError::general(
                            &format!(
                                "ambiguous precedence: mixing {p_name} (`{op}`) with {c_name} (`{cop}`) — wrap one side in parens",
                                p_name = class_name(parent),
                                c_name = class_name(cclass),
                            ),
                            cspan,
                        ));
                    }
                }
            }
            check_precedence_expr(lhs, errors);
            check_precedence_expr(rhs, errors);
        }
        ExprKind::Ternary(cond, then_e, else_e) => {
            // Rule 5 (part A): `en ? a : b + 1` parses as `en ? a : (b + 1)`.
            // If either branch is a naked binary, require parens — the user
            // likely meant `(en ? a : b) + 1` or intended the wider expression.
            for branch in [then_e.as_ref(), else_e.as_ref()] {
                if !branch.parenthesized {
                    if let ExprKind::Binary(bop, _, _) = &branch.kind {
                        // Only warn when the binary is arithmetic/bitwise/shift/comparison
                        // (logical is usually intended as the boolean result).
                        let bc = classify(*bop);
                        if matches!(
                            bc,
                            OpClass::Arith
                                | OpClass::Bitwise
                                | OpClass::Shift
                                | OpClass::Comparison
                        ) {
                            errors.push(CompileError::general(
                                &format!(
                                    "ambiguous precedence: ternary branch contains a `{bop}` expression — wrap branch in parens: `... ? ... : (expr)` or wrap the whole ternary"
                                ),
                                branch.span,
                            ));
                        }
                    }
                }
            }
            check_precedence_expr(cond, errors);
            check_precedence_expr(then_e, errors);
            check_precedence_expr(else_e, errors);
        }
        ExprKind::Unary(_, inner) => check_precedence_expr(inner, errors),
        ExprKind::Index(base, idx) => {
            check_precedence_expr(base, errors);
            check_precedence_expr(idx, errors);
        }
        ExprKind::BitSlice(base, hi, lo) => {
            check_precedence_expr(base, errors);
            check_precedence_expr(hi, errors);
            check_precedence_expr(lo, errors);
        }
        ExprKind::PartSelect(base, start, width, _) => {
            check_precedence_expr(base, errors);
            check_precedence_expr(start, errors);
            check_precedence_expr(width, errors);
        }
        ExprKind::FunctionCall(_, args) => {
            for a in args {
                check_precedence_expr(a, errors);
            }
        }
        ExprKind::Concat(parts) => {
            for p in parts {
                check_precedence_expr(p, errors);
            }
        }
        ExprKind::Repeat(n, expr) => {
            check_precedence_expr(n, errors);
            check_precedence_expr(expr, errors);
        }
        ExprKind::FieldAccess(base, _) => check_precedence_expr(base, errors),
        ExprKind::Cast(inner, _) => check_precedence_expr(inner, errors),
        ExprKind::MethodCall(base, _, args) => {
            check_precedence_expr(base, errors);
            for a in args {
                check_precedence_expr(a, errors);
            }
        }
        ExprKind::Clog2(inner) => check_precedence_expr(inner, errors),
        ExprKind::Signed(inner) | ExprKind::Unsigned(inner) => check_precedence_expr(inner, errors),
        _ => {}
    }

    // Rule 5: ternary inside a binary expression without parens is ambiguous.
    // e.g. `en ? a : b + 1` means `en ? a : (b + 1)` — surprising.
    if let ExprKind::Binary(_, lhs, rhs) = &e.kind {
        for child in [lhs.as_ref(), rhs.as_ref()] {
            if !child.parenthesized && matches!(child.kind, ExprKind::Ternary(..)) {
                errors.push(CompileError::general(
                    "ambiguous precedence: ternary `? :` inside arithmetic/bitwise/comparison — wrap the ternary in parens: `(cond ? a : b)`",
                    child.span,
                ));
            }
        }
    }
}

/// For the latch-regfile write-port source check: walk an `Expr` and
/// return the *root* identifier name when the expression is a path of
/// idents / member accesses / const-index reads (e.g. `r`, `port.signal`,
/// `inst.out`, `arr[3]`). Returns `None` for anything else (Binary,
/// Unary, MethodCall, BitConcat, Ternary, etc.) — those are
/// combinational and the latch RF cannot accept them as inputs.
fn root_ident_for_latch_check(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Ident(name) => Some(name.clone()),
        ExprKind::FieldAccess(inner, _) => root_ident_for_latch_check(inner),
        ExprKind::Index(inner, idx) => {
            // Index by literal is fine (it picks one element of a Vec — the
            // Vec itself is the source). Index by an arbitrary expr could
            // glitch the index path; reject by returning None.
            match &idx.kind {
                ExprKind::Literal(_) | ExprKind::Ident(_) => root_ident_for_latch_check(inner),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Run the precedence-ambiguity check on a parsed SourceFile (pre-elaboration).
/// Returns any ambiguity errors found.
pub fn check_precedence(source: &SourceFile) -> Vec<CompileError> {
    let mut errors = Vec::new();
    for item in &source.items {
        check_precedence_in_item(item, &mut errors);
    }
    errors
}

/// Walk all items and check every expression for ambiguous precedence.
fn check_precedence_in_item(item: &Item, errors: &mut Vec<CompileError>) {
    // Simple helper: invoke the walker on every expression we find in any
    // construct body. We approach this via a best-effort walker on common
    // body item kinds — for statements, comb blocks, reg blocks, let bindings,
    // asserts, etc.

    fn walk_stmt(s: &Stmt, errors: &mut Vec<CompileError>) {
        match s {
            Stmt::Assign(a) => {
                check_precedence_expr(&a.target, errors);
                check_precedence_expr(&a.value, errors);
            }
            Stmt::IfElse(ie) => {
                check_precedence_expr(&ie.cond, errors);
                for s in &ie.then_stmts {
                    walk_stmt(s, errors);
                }
                for s in &ie.else_stmts {
                    walk_stmt(s, errors);
                }
            }
            Stmt::Match(m) => {
                check_precedence_expr(&m.scrutinee, errors);
                for arm in &m.arms {
                    for s in &arm.body {
                        walk_stmt(s, errors);
                    }
                }
            }
            Stmt::Log(l) => {
                for a in &l.args {
                    check_precedence_expr(a, errors);
                }
            }
            Stmt::For(fl) => {
                match &fl.range {
                    ForRange::Range(s, e) => {
                        check_precedence_expr(s, errors);
                        check_precedence_expr(e, errors);
                    }
                    ForRange::ValueList(vs) => {
                        for v in vs {
                            check_precedence_expr(v, errors);
                        }
                    }
                }
                for s in &fl.body {
                    walk_stmt(s, errors);
                }
            }
            Stmt::Init(ib) => {
                for s in &ib.body {
                    walk_stmt(s, errors);
                }
            }
            Stmt::WaitUntil(expr, _) => {
                check_precedence_expr(expr, errors);
            }
            Stmt::DoUntil { body, cond, .. } => {
                for s in body {
                    walk_stmt(s, errors);
                }
                check_precedence_expr(cond, errors);
            }
        }
    }

    fn walk_comb(cs: &Stmt, errors: &mut Vec<CompileError>) {
        match cs {
            Stmt::Assign(a) => {
                check_precedence_expr(&a.target, errors);
                check_precedence_expr(&a.value, errors);
            }
            Stmt::IfElse(ie) => {
                check_precedence_expr(&ie.cond, errors);
                for s in &ie.then_stmts {
                    walk_comb(s, errors);
                }
                for s in &ie.else_stmts {
                    walk_comb(s, errors);
                }
            }
            Stmt::Match(m) => {
                check_precedence_expr(&m.scrutinee, errors);
                for arm in &m.arms {
                    for s in &arm.body {
                        walk_comb(s, errors);
                    }
                }
            }
            Stmt::Log(l) => {
                for a in &l.args {
                    check_precedence_expr(a, errors);
                }
            }
            Stmt::For(fl) => {
                match &fl.range {
                    ForRange::Range(s, e) => {
                        check_precedence_expr(s, errors);
                        check_precedence_expr(e, errors);
                    }
                    ForRange::ValueList(vs) => {
                        for v in vs {
                            check_precedence_expr(v, errors);
                        }
                    }
                }
                for s in &fl.body {
                    walk_comb(s, errors);
                }
            }
            Stmt::Init(_) | Stmt::WaitUntil(..) | Stmt::DoUntil { .. } => {
                unreachable!("seq-only Stmt variant inside comb-context walker")
            }
        }
    }

    fn walk_body(body: &[ModuleBodyItem], errors: &mut Vec<CompileError>) {
        for it in body {
            match it {
                ModuleBodyItem::RegDecl(r) => {
                    if let Some(ref e) = r.init {
                        check_precedence_expr(e, errors);
                    }
                }
                ModuleBodyItem::LetBinding(l) => {
                    check_precedence_expr(&l.value, errors);
                }
                ModuleBodyItem::CombBlock(cb) => {
                    for s in &cb.stmts {
                        walk_comb(s, errors);
                    }
                }
                ModuleBodyItem::RegBlock(rb) => {
                    for s in &rb.stmts {
                        walk_stmt(s, errors);
                    }
                }
                ModuleBodyItem::LatchBlock(lb) => {
                    for s in &lb.stmts {
                        walk_stmt(s, errors);
                    }
                }
                ModuleBodyItem::Inst(inst) => {
                    for c in &inst.connections {
                        check_precedence_expr(&c.signal, errors);
                    }
                }
                ModuleBodyItem::Assert(a) => {
                    check_precedence_expr(&a.expr, errors);
                }
                _ => {}
            }
        }
    }

    match item {
        Item::Module(m) => walk_body(&m.body, errors),
        Item::Fsm(f) => {
            for l in &f.lets {
                check_precedence_expr(&l.value, errors);
            }
            for r in &f.regs {
                if let Some(ref e) = r.init {
                    check_precedence_expr(e, errors);
                }
            }
            for sb in &f.states {
                for s in &sb.seq_stmts {
                    walk_stmt(s, errors);
                }
                for s in &sb.comb_stmts {
                    walk_comb(s, errors);
                }
                for tr in &sb.transitions {
                    check_precedence_expr(&tr.condition, errors);
                }
            }
            for s in &f.default_seq {
                walk_stmt(s, errors);
            }
            for s in &f.default_comb {
                walk_comb(s, errors);
            }
            for a in &f.asserts {
                check_precedence_expr(&a.expr, errors);
            }
        }
        Item::Function(f) => {
            for it in &f.body {
                match it {
                    FunctionBodyItem::Let(l) => check_precedence_expr(&l.value, errors),
                    FunctionBodyItem::Return(e) => check_precedence_expr(e, errors),
                    FunctionBodyItem::IfElse(_)
                    | FunctionBodyItem::For(_)
                    | FunctionBodyItem::Assign(_) => {}
                }
            }
        }
        _ => {}
    }
}

/// IEEE 1800-2017 SystemVerilog reserved words (LRM Annex B, "Keywords").
/// Used by `check_not_sv_reserved` to hard-reject an ARCH identifier that
/// collides with one — unlike the naming-convention *lint* just below
/// (opt-in, warning-only, casing-only), this check is unconditional and
/// severity-matches the ARCH-keyword-collision error in
/// `Parser::expect_ident`: ARCH performs no renaming pass, so a name on
/// this list reaching codegen is not a style problem, it is SV that no
/// frontend can parse. Only currently-reserved keywords are listed (not
/// Annex C's "reserved for future use" set, which no shipping frontend
/// actually rejects today).
fn is_sv_reserved_word(name: &str) -> bool {
    matches!(
        name,
        "accept_on"
            | "alias"
            | "always"
            | "always_comb"
            | "always_ff"
            | "always_latch"
            | "and"
            | "assert"
            | "assign"
            | "assume"
            | "automatic"
            | "before"
            | "begin"
            | "bind"
            | "bins"
            | "binsof"
            | "bit"
            | "break"
            | "buf"
            | "bufif0"
            | "bufif1"
            | "byte"
            | "case"
            | "casex"
            | "casez"
            | "cell"
            | "chandle"
            | "checker"
            | "class"
            | "clocking"
            | "cmos"
            | "config"
            | "const"
            | "constraint"
            | "context"
            | "continue"
            | "cover"
            | "covergroup"
            | "coverpoint"
            | "cross"
            | "deassign"
            | "default"
            | "defparam"
            | "design"
            | "disable"
            | "dist"
            | "do"
            | "edge"
            | "else"
            | "end"
            | "endcase"
            | "endchecker"
            | "endclass"
            | "endclocking"
            | "endconfig"
            | "endfunction"
            | "endgenerate"
            | "endgroup"
            | "endinterface"
            | "endmodule"
            | "endpackage"
            | "endprimitive"
            | "endprogram"
            | "endproperty"
            | "endspecify"
            | "endsequence"
            | "endtable"
            | "endtask"
            | "enum"
            | "event"
            | "eventually"
            | "expect"
            | "export"
            | "extends"
            | "extern"
            | "final"
            | "first_match"
            | "for"
            | "force"
            | "foreach"
            | "forever"
            | "fork"
            | "forkjoin"
            | "function"
            | "generate"
            | "genvar"
            | "global"
            | "highz0"
            | "highz1"
            | "if"
            | "iff"
            | "ifnone"
            | "ignore_bins"
            | "illegal_bins"
            | "implements"
            | "implies"
            | "import"
            | "incdir"
            | "include"
            | "initial"
            | "inout"
            | "input"
            | "inside"
            | "instance"
            | "int"
            | "integer"
            | "interconnect"
            | "interface"
            | "intersect"
            | "join"
            | "join_any"
            | "join_none"
            | "large"
            | "let"
            | "liblist"
            | "library"
            | "local"
            | "localparam"
            | "logic"
            | "longint"
            | "macromodule"
            | "matches"
            | "medium"
            | "modport"
            | "module"
            | "nand"
            | "negedge"
            | "nettype"
            | "new"
            | "nexttime"
            | "nmos"
            | "nor"
            | "noshowcancelled"
            | "not"
            | "notif0"
            | "notif1"
            | "null"
            | "or"
            | "output"
            | "package"
            | "packed"
            | "parameter"
            | "pmos"
            | "posedge"
            | "primitive"
            | "priority"
            | "program"
            | "property"
            | "protected"
            | "pull0"
            | "pull1"
            | "pulldown"
            | "pullup"
            | "pulsestyle_ondetect"
            | "pulsestyle_onevent"
            | "pure"
            | "rand"
            | "randc"
            | "randcase"
            | "randsequence"
            | "rcmos"
            | "real"
            | "realtime"
            | "ref"
            | "reg"
            | "reject_on"
            | "release"
            | "repeat"
            | "restrict"
            | "return"
            | "rnmos"
            | "rpmos"
            | "rtran"
            | "rtranif0"
            | "rtranif1"
            | "s_always"
            | "s_eventually"
            | "s_nexttime"
            | "s_until"
            | "s_until_with"
            | "scalared"
            | "sequence"
            | "shortint"
            | "shortreal"
            | "showcancelled"
            | "signed"
            | "small"
            | "soft"
            | "solve"
            | "specify"
            | "specparam"
            | "static"
            | "string"
            | "strong"
            | "strong0"
            | "strong1"
            | "struct"
            | "super"
            | "supply0"
            | "supply1"
            | "sync_accept_on"
            | "sync_reject_on"
            | "table"
            | "tagged"
            | "task"
            | "this"
            | "throughout"
            | "time"
            | "timeprecision"
            | "timeunit"
            | "tran"
            | "tranif0"
            | "tranif1"
            | "tri"
            | "tri0"
            | "tri1"
            | "triand"
            | "trior"
            | "trireg"
            | "type"
            | "typedef"
            | "union"
            | "unique"
            | "unique0"
            | "unsigned"
            | "until"
            | "until_with"
            | "untyped"
            | "use"
            | "uwire"
            | "var"
            | "vectored"
            | "virtual"
            | "void"
            | "wait"
            | "wait_order"
            | "wand"
            | "weak"
            | "weak0"
            | "weak1"
            | "while"
            | "wildcard"
            | "wire"
            | "with"
            | "within"
            | "wor"
            | "xnor"
            | "xor"
    )
}

// ── Naming-convention lint (issue #648, opt-in via `--lint-naming`) ───────────
//
// Spec §2.1's naming table is documented as "recommended, not
// compiler-enforced" and a standing maintainer decision keeps it that way —
// this pass is purely opt-in, warning-only, and never runs unless the CLI
// flag is passed. Absent the flag, `arch check`/`arch build` behavior and
// emitted output are completely unchanged (this function is never called).
//
// Casing classification is pure string logic — no type information needed —
// so, like `check_precedence`, this walks the *parsed* `SourceFile` before
// elaboration. That timing isn't just a performance shortcut: it structurally
// avoids ever seeing a compiler-synthesized identifier (thread-lowering's
// `_threads` submodules, `__ri0`-style internal regs, credit-channel dispatch
// wires, generate-expanded `w_0`/`w_1` suffixes, ...), because none of those
// exist yet at this stage — they're all inserted by passes in `elaborate.rs`
// that run *after* this one. The single exception is the parser's own
// `_destructure` placeholder name on struct-destructuring `let` bindings
// (`LetBinding::destructure_fields`) — that placeholder is synthesized by
// `parser.rs` itself and so *is* present pre-elaboration; it's explicitly
// skipped in `check_let_binding_naming` below (its real user-written names
// live in `destructure_fields`, which are checked individually instead).

/// PascalCase: `FetchUnit`, `AluOp`, `AXIBridge` (acronym prefix),
/// `Axi4Bridge` (digit mid-word). First char uppercase; every char
/// alphanumeric (no separators).
fn is_pascal_case(name: &str) -> bool {
    matches!(name.chars().next(), Some(c) if c.is_ascii_uppercase())
        && name.chars().all(|c| c.is_ascii_alphanumeric())
}

/// snake_case: `pc_next`, `req_valid`, `fifo2_ptr` (digit mid-word). First
/// char lowercase; every char lowercase/digit/underscore.
fn is_snake_case(name: &str) -> bool {
    matches!(name.chars().next(), Some(c) if c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// UPPER_SNAKE: `XLEN`, `CACHE_DEPTH`. First char uppercase; every char
/// uppercase/digit/underscore.
fn is_upper_snake(name: &str) -> bool {
    matches!(name.chars().next(), Some(c) if c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// Best-effort PascalCase rewrite, used only for the diagnostic's suggested
/// name. Underscore-joined input (`MODULE_FOO`) is split on `_` and each
/// part is title-cased unless it looks like an acronym (all-caps/digits,
/// kept verbatim). No-underscore input (`moduleFoo`) is left alone except
/// for capitalizing the first character, which preserves intentional
/// internal capitalization (`moduleFoo` -> `ModuleFoo`, not `Modulefoo`).
fn suggest_pascal_case(name: &str) -> String {
    if name.contains('_') {
        name.split('_')
            .filter(|part| !part.is_empty())
            .map(|part| {
                if part.chars().all(|c| !c.is_ascii_lowercase()) {
                    part.to_string()
                } else {
                    capitalize_first(part)
                }
            })
            .collect()
    } else {
        capitalize_first(name)
    }
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// Best-effort snake_case rewrite: inserts `_` at lower->upper and
/// upper-run->upper+lower boundaries (so `AXIBridge` -> `axi_bridge`, not
/// `a_x_i_bridge`), lowercases everything, and collapses/trims `_` runs.
fn suggest_snake_case(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            if !out.is_empty() && !out.ends_with('_') {
                out.push('_');
            }
            continue;
        }
        if c.is_ascii_uppercase() {
            let prev = if i > 0 { Some(chars[i - 1]) } else { None };
            let next = chars.get(i + 1).copied();
            let boundary = match prev {
                Some(p) => {
                    p.is_ascii_lowercase()
                        || p.is_ascii_digit()
                        || (p.is_ascii_uppercase() && next.is_some_and(|n| n.is_ascii_lowercase()))
                }
                None => false,
            };
            if boundary && !out.is_empty() && !out.ends_with('_') {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out.trim_matches('_').to_string()
}

/// Best-effort UPPER_SNAKE rewrite: same word-boundary logic as
/// `suggest_snake_case`, upper-cased.
fn suggest_upper_snake(name: &str) -> String {
    suggest_snake_case(name).to_ascii_uppercase()
}

fn naming_warning(
    warnings: &mut Vec<CompileWarning>,
    category: &str,
    ident: &Ident,
    convention: &str,
    suggestion: String,
) {
    warnings.push(CompileWarning {
        message: format!(
            "{category} `{}` should be {convention} (e.g. `{suggestion}`) — see naming conventions",
            ident.name
        ),
        span: ident.span,
    });
}

fn check_pascal_naming(warnings: &mut Vec<CompileWarning>, category: &str, ident: &Ident) {
    if !is_pascal_case(&ident.name) {
        naming_warning(
            warnings,
            category,
            ident,
            "PascalCase",
            suggest_pascal_case(&ident.name),
        );
    }
}

fn check_snake_naming(warnings: &mut Vec<CompileWarning>, category: &str, ident: &Ident) {
    if !is_snake_case(&ident.name) {
        naming_warning(
            warnings,
            category,
            ident,
            "snake_case",
            suggest_snake_case(&ident.name),
        );
    }
}

fn check_upper_snake_naming(warnings: &mut Vec<CompileWarning>, category: &str, ident: &Ident) {
    if !is_upper_snake(&ident.name) {
        naming_warning(
            warnings,
            category,
            ident,
            "UPPER_SNAKE",
            suggest_upper_snake(&ident.name),
        );
    }
}

fn check_params_naming(warnings: &mut Vec<CompileWarning>, params: &[ParamDecl]) {
    for p in params {
        check_upper_snake_naming(warnings, "param", &p.name);
    }
}

fn check_ports_naming(warnings: &mut Vec<CompileWarning>, ports: &[PortDecl]) {
    for p in ports {
        check_snake_naming(warnings, "port", &p.name);
    }
}

/// `let` bindings: the ordinary single-name form is checked directly; the
/// struct-destructuring form (`let {a, b, c} = expr;`) carries a
/// parser-synthesized `_destructure` placeholder in `name` (see the module
/// comment above) — skip that and check the real user-written names in
/// `destructure_fields` instead.
fn check_let_binding_naming(warnings: &mut Vec<CompileWarning>, l: &LetBinding) {
    if l.destructure_fields.is_empty() {
        check_snake_naming(warnings, "let binding", &l.name);
    } else {
        for f in &l.destructure_fields {
            check_snake_naming(warnings, "let binding", f);
        }
    }
}

fn check_function_naming(warnings: &mut Vec<CompileWarning>, f: &FunctionDecl) {
    for a in &f.args {
        check_snake_naming(warnings, "function arg", &a.name);
    }
    check_function_body_naming(warnings, &f.body);
}

fn check_function_body_naming(warnings: &mut Vec<CompileWarning>, body: &[FunctionBodyItem]) {
    for item in body {
        match item {
            FunctionBodyItem::Let(l) => check_let_binding_naming(warnings, l),
            FunctionBodyItem::IfElse(ie) => {
                check_function_body_naming(warnings, &ie.then_body);
                check_function_body_naming(warnings, &ie.else_body);
            }
            FunctionBodyItem::For(fl) => check_function_body_naming(warnings, &fl.body),
            FunctionBodyItem::Return(_) | FunctionBodyItem::Assign(_) => {}
        }
    }
}

fn check_gen_items_naming(warnings: &mut Vec<CompileWarning>, items: &[GenItem]) {
    for item in items {
        match item {
            GenItem::Port(p) => check_snake_naming(warnings, "port", &p.name),
            GenItem::Wire(w) => check_snake_naming(warnings, "wire", &w.name),
            GenItem::Inst(_)
            | GenItem::TlmConnect(_)
            | GenItem::Thread(_)
            | GenItem::Assert(_)
            | GenItem::Seq(_)
            | GenItem::Comb(_) => {}
        }
    }
}

fn check_generate_naming(warnings: &mut Vec<CompileWarning>, g: &GenerateDecl) {
    match g {
        GenerateDecl::For(gf) => check_gen_items_naming(warnings, &gf.items),
        GenerateDecl::If(gi) => {
            check_gen_items_naming(warnings, &gi.then_items);
            check_gen_items_naming(warnings, &gi.else_items);
        }
    }
}

/// Walk a module (or pipeline stage) body for reg/wire/let naming —
/// shared by `Item::Module` and `PipelineDecl`'s per-stage bodies, both of
/// which are `Vec<ModuleBodyItem>`.
fn check_module_body_naming(warnings: &mut Vec<CompileWarning>, body: &[ModuleBodyItem]) {
    for item in body {
        match item {
            ModuleBodyItem::RegDecl(r) => check_snake_naming(warnings, "reg", &r.name),
            ModuleBodyItem::WireDecl(w) => check_snake_naming(warnings, "wire", &w.name),
            ModuleBodyItem::PipeRegDecl(p) => check_snake_naming(warnings, "reg", &p.name),
            ModuleBodyItem::LetBinding(l) => check_let_binding_naming(warnings, l),
            ModuleBodyItem::Function(f) => check_function_naming(warnings, f),
            ModuleBodyItem::Generate(g) => check_generate_naming(warnings, g),
            ModuleBodyItem::RegBlock(_)
            | ModuleBodyItem::LatchBlock(_)
            | ModuleBodyItem::CombBlock(_)
            | ModuleBodyItem::Inst(_)
            | ModuleBodyItem::Thread(_)
            | ModuleBodyItem::Resource(_)
            | ModuleBodyItem::Assert(_)
            | ModuleBodyItem::TlmConnect(_)
            | ModuleBodyItem::TypeAlias(_) => {}
        }
    }
}

/// Walk one top-level `Item` for naming-convention violations. See the
/// module comment above for scope/timing rationale.
///
/// Construct-name (PascalCase) coverage matches issue #648's enumerated
/// list exactly: module, fsm, fifo, ram, cam, counter, arbiter, regfile,
/// pipeline, linklist, bus, synchronizer, clkgate, struct, enum, package,
/// domain. `function` and `template` aren't in that list (no documented
/// casing convention for either), so their own names aren't checked here —
/// but their params/ports/args are still real `param`/`port`/signal
/// declarations, so those nested categories are still checked.
///
/// `.archi` interface stubs (`is_interface == true`) are skipped entirely:
/// they're compiler-emitted mirrors of a construct already declared (and
/// already linted) in its originating `.arch` file, so linting the stub too
/// would just double-report the same violation.
fn check_naming_in_item(item: &Item, warnings: &mut Vec<CompileWarning>) {
    match item {
        Item::Domain(d) => check_pascal_naming(warnings, "domain", &d.name),
        Item::Struct(s) => check_pascal_naming(warnings, "struct", &s.name),
        Item::Enum(e) => check_pascal_naming(warnings, "enum", &e.name),
        Item::Module(m) => {
            if m.is_interface {
                return;
            }
            check_pascal_naming(warnings, "module", &m.name);
            check_params_naming(warnings, &m.params);
            check_ports_naming(warnings, &m.ports);
            check_module_body_naming(warnings, &m.body);
        }
        Item::Fsm(f) => {
            if f.is_interface {
                return;
            }
            check_pascal_naming(warnings, "fsm", &f.name);
            check_params_naming(warnings, &f.params);
            check_ports_naming(warnings, &f.ports);
            for r in &f.regs {
                check_snake_naming(warnings, "reg", &r.name);
            }
            for w in &f.wires {
                check_snake_naming(warnings, "wire", &w.name);
            }
            for l in &f.lets {
                check_let_binding_naming(warnings, l);
            }
        }
        Item::Fifo(x) => {
            if x.is_interface {
                return;
            }
            check_pascal_naming(warnings, "fifo", &x.name);
            check_params_naming(warnings, &x.params);
            check_ports_naming(warnings, &x.ports);
        }
        Item::Ram(x) => {
            if x.is_interface {
                return;
            }
            check_pascal_naming(warnings, "ram", &x.name);
            check_params_naming(warnings, &x.params);
            check_ports_naming(warnings, &x.ports);
            for pg in &x.port_groups {
                check_ports_naming(warnings, &pg.signals);
            }
        }
        Item::Cam(x) => {
            if x.is_interface {
                return;
            }
            check_pascal_naming(warnings, "cam", &x.name);
            check_params_naming(warnings, &x.params);
            check_ports_naming(warnings, &x.ports);
        }
        Item::Counter(x) => {
            if x.is_interface {
                return;
            }
            check_pascal_naming(warnings, "counter", &x.name);
            check_params_naming(warnings, &x.params);
            check_ports_naming(warnings, &x.ports);
        }
        Item::Arbiter(x) => {
            if x.is_interface {
                return;
            }
            check_pascal_naming(warnings, "arbiter", &x.name);
            check_params_naming(warnings, &x.params);
            check_ports_naming(warnings, &x.ports);
            for pa in &x.port_arrays {
                check_ports_naming(warnings, &pa.signals);
            }
        }
        Item::Regfile(x) => {
            if x.is_interface {
                return;
            }
            check_pascal_naming(warnings, "regfile", &x.name);
            check_params_naming(warnings, &x.params);
            check_ports_naming(warnings, &x.ports);
            if let Some(rp) = &x.read_ports {
                check_ports_naming(warnings, &rp.signals);
            }
            if let Some(wp) = &x.write_ports {
                check_ports_naming(warnings, &wp.signals);
            }
        }
        Item::Pipeline(x) => {
            if x.is_interface {
                return;
            }
            check_pascal_naming(warnings, "pipeline", &x.name);
            check_params_naming(warnings, &x.params);
            check_ports_naming(warnings, &x.ports);
            for stage in &x.stages {
                check_module_body_naming(warnings, &stage.body);
            }
        }
        Item::Linklist(x) => {
            if x.is_interface {
                return;
            }
            check_pascal_naming(warnings, "linklist", &x.name);
            check_params_naming(warnings, &x.params);
            check_ports_naming(warnings, &x.ports);
        }
        Item::Function(f) => check_function_naming(warnings, f),
        Item::Template(t) => {
            check_params_naming(warnings, &t.params);
            check_ports_naming(warnings, &t.ports);
            for pa in &t.port_arrays {
                check_ports_naming(warnings, &pa.signals);
            }
        }
        Item::Synchronizer(x) => {
            check_pascal_naming(warnings, "synchronizer", &x.name);
            check_params_naming(warnings, &x.params);
            check_ports_naming(warnings, &x.ports);
        }
        Item::Clkgate(x) => {
            check_pascal_naming(warnings, "clkgate", &x.name);
            check_params_naming(warnings, &x.params);
            check_ports_naming(warnings, &x.ports);
        }
        Item::Bus(x) => {
            check_pascal_naming(warnings, "bus", &x.name);
            check_params_naming(warnings, &x.params);
            check_ports_naming(warnings, &x.signals);
            for g in &x.generates {
                check_ports_naming(warnings, &g.then_signals);
                check_ports_naming(warnings, &g.else_signals);
            }
            for cc in &x.credit_channels {
                check_params_naming(warnings, &cc.params);
            }
        }
        Item::Package(x) => {
            check_pascal_naming(warnings, "package", &x.name);
            check_params_naming(warnings, &x.params);
        }
        Item::Use(_) | Item::ExternPackage(_) => {}
    }
}

/// Run the naming-convention lint (issue #648) on a parsed `SourceFile`,
/// pre-elaboration. Opt-in only — callers gate this behind `--lint-naming`;
/// it is never invoked otherwise. Warning-only: naming conventions remain
/// "recommended, not compiler-enforced" per spec §2.1, so this never
/// produces a hard error regardless of how many violations are found.
pub fn check_naming(source: &SourceFile) -> Vec<CompileWarning> {
    let mut warnings = Vec::new();
    for item in &source.items {
        check_naming_in_item(item, &mut warnings);
    }
    warnings
}

/// Evaluate a simple literal type-width expression (e.g. the `8` in `UInt<8>`).
/// Returns `None` for non-literal expressions (params, arithmetic, etc.).
fn eval_type_width_expr(e: &Expr) -> Option<u32> {
    match &e.kind {
        ExprKind::Literal(LitKind::Dec(n)) => Some(*n as u32),
        ExprKind::Literal(LitKind::Hex(n)) => Some(*n as u32),
        _ => None,
    }
}

/// Float-format name of a scalar float type, seeing through one Vec level
/// (`Vec<FP32,N>` -> "FP32"): used by the integer-literal-in-float-slot
/// foot-gun guards so they cover fp8 and Vec-of-float uniformly.
fn float_slot_type_name(ty: &TypeExpr) -> Option<&'static str> {
    // Scalar names come from the canonical table. A float type missing from
    // a hand-written list here would silently disable this guard, letting an
    // integer literal land in a float slot and be stored as integer bits —
    // the arch#620/#623 miscompile class. The Vec arm stays local: seeing
    // through one level of composite is this function's own rule, not a
    // property of any format.
    if let Some(f) = crate::fp_format::by_type_expr(ty) {
        return Some(f.type_name);
    }
    match ty {
        TypeExpr::Vec(elem, _) => float_slot_type_name(elem),
        _ => None,
    }
}

/// True if `e` is a bare integer literal (`Dec`/`Hex`/`Bin`/`Sized`) — used to
/// reject the "integer literal into a float slot" foot-gun consistently
/// across `reset` (arch#620/#623), `init` and port `default` (arch#622/#624).
fn is_bare_int_literal(e: &Expr) -> bool {
    matches!(
        &e.kind,
        ExprKind::Literal(
            LitKind::Dec(_) | LitKind::Hex(_) | LitKind::Bin(_) | LitKind::Sized(_, _)
        )
    )
}

/// Returns true if `actual` is assignable to `expected` without an explicit cast.
/// In hardware, narrower unsigned values zero-extend to wider wires.
fn types_compatible(expected: &Ty, actual: &Ty) -> bool {
    match (expected, actual) {
        (Ty::UInt(em), Ty::UInt(am)) => am <= em,
        (Ty::SInt(em), Ty::SInt(am)) => am <= em,
        // Bool ≡ UInt<1>: freely assignable in both directions.
        (Ty::Bool, Ty::UInt(1)) | (Ty::UInt(1), Ty::Bool) => true,
        (Ty::Bool, Ty::Bool) => true,
        // Floating-point: same type only — no implicit FP32↔BF16 conversion.
        (Ty::FP32, Ty::FP32) => true,
        (Ty::BF16, Ty::BF16) => true,
        (Ty::FP8E4M3, Ty::FP8E4M3) => true,
        (Ty::FP8E5M2, Ty::FP8E5M2) => true,
        _ => false,
    }
}

pub fn enum_width(num_variants: usize) -> u32 {
    if num_variants <= 1 {
        1
    } else {
        crate::width::clog2(num_variants as u64)
    }
}

/// Fold a linklist's `NUM_HEADS` param to a u32. Returns 1 when the param
/// is absent (back-compat default) or the default doesn't reduce to a
/// plain integer literal — typecheck only allows literal defaults for
/// this param (matches DEPTH).
pub fn linklist_num_heads(l: &crate::ast::LinklistDecl) -> u32 {
    use crate::ast::{ExprKind, LitKind};
    let Some(p) = l.params.iter().find(|p| p.name.name == "NUM_HEADS") else {
        return 1;
    };
    let Some(def) = &p.default else {
        return 1;
    };
    match &def.kind {
        ExprKind::Literal(LitKind::Dec(v))
        | ExprKind::Literal(LitKind::Hex(v))
        | ExprKind::Literal(LitKind::Bin(v)) => *v as u32,
        ExprKind::Literal(LitKind::Sized(_, v)) => *v as u32,
        _ => 1,
    }
}

/// A queue of exactly `insert_tail` and `delete_head` on one singly linked
/// chain. Both backends let the two ops overlap in every phase for this
/// shape, which `arch prove` checks. Other op sets keep sequential
/// controllers.
pub fn linklist_queue_pair(l: &crate::ast::LinklistDecl) -> bool {
    linklist_num_heads(l) == 1
        && matches!(l.kind, crate::ast::LinklistKind::Singly)
        && l.track_tail
        && l.ops.len() == 2
        && ["insert_tail", "delete_head"]
            .iter()
            .all(|n| l.ops.iter().any(|op| op.name.name == *n && op.latency == 2))
}

/// The ops that change the free list or a chain. Outside the queue and stack
/// shapes they run one at a time.
pub fn linklist_op_changes_state(name: &str) -> bool {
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
}

/// Whether the backends keep a tail register. `track tail: true` asks for
/// one; without it the compiler still keeps one for the ops that cannot be
/// built without knowing the last node: `insert_tail`, `delete` by handle,
/// and `insert_after` on a list with `prev` links.
pub fn linklist_keeps_tail(l: &crate::ast::LinklistDecl) -> bool {
    let has = |n: &str| l.ops.iter().any(|op| op.name.name == n);
    l.track_tail
        || has("insert_tail")
        || has("delete")
        || (has("insert_after")
            && matches!(
                l.kind,
                crate::ast::LinklistKind::Doubly | crate::ast::LinklistKind::CircularDoubly
            ))
}

/// Whether a list has an op that acts on a handle it cannot verify in
/// hardware: `insert_after`, and `delete` where the node is unlinked through
/// its `prev` link. The backends record which slot is on which chain, for
/// checking only, and report a handle that is not on its chain.
pub fn linklist_checks_handles(l: &crate::ast::LinklistDecl) -> bool {
    let has = |n: &str| l.ops.iter().any(|op| op.name.name == n);
    let doubly = matches!(
        l.kind,
        crate::ast::LinklistKind::Doubly | crate::ast::LinklistKind::CircularDoubly
    );
    has("insert_after") || (has("delete") && doubly)
}

/// A stack of exactly `insert_head` and `delete_head` on one singly linked
/// chain. Each op counts in the cycle its request is accepted, and a delete
/// accepted in the same cycle as an insert goes first. Both backends let the
/// two ops overlap in every phase, which `arch prove` checks.
pub fn linklist_stack_pair(l: &crate::ast::LinklistDecl) -> bool {
    linklist_num_heads(l) == 1
        && matches!(l.kind, crate::ast::LinklistKind::Singly)
        && l.ops.len() == 2
        && ["insert_head", "delete_head"]
            .iter()
            .all(|n| l.ops.iter().any(|op| op.name.name == *n && op.latency == 2))
}

/// Several queues on one node pool: exactly `insert_tail` and `delete_head`
/// on a singly linked list with `NUM_HEADS` above 1. As for the single-head
/// pair, both backends let the two ops overlap in every phase.
pub fn linklist_multi_queue(l: &crate::ast::LinklistDecl) -> bool {
    linklist_num_heads(l) > 1
        && matches!(l.kind, crate::ast::LinklistKind::Singly)
        && l.track_tail
        && l.ops.len() == 2
        && ["insert_tail", "delete_head"]
            .iter()
            .all(|n| l.ops.iter().any(|op| op.name.name == *n && op.latency == 2))
}

/// A single-head linklist that declares `alloc` next to an insert or delete
/// op. `alloc` takes slots that are never linked, so such a list counts its
/// linked nodes separately from the free list: `empty`, `length`, the delete
/// ready and the first-node test follow the chain, and `full` follows the pool.
pub fn linklist_counts_nodes(l: &crate::ast::LinklistDecl) -> bool {
    let has = |names: &[&str]| {
        l.ops
            .iter()
            .any(|op| names.contains(&op.name.name.as_str()))
    };
    linklist_num_heads(l) == 1
        && has(&["alloc"])
        && has(&[
            "insert_head",
            "insert_tail",
            "insert_after",
            "delete_head",
            "delete",
        ])
}

/// ceil_log2 for u32. Compatibility shim — delegates to [`crate::width::clog2`].
pub fn clog2_u32(n: u32) -> u32 {
    crate::width::clog2(n as u64)
}

/// Whether a `shared(when ...)` condition is 1 bit by construction:
/// comparisons, logical/reduction operators and Bool literals always are,
/// and a bare param is when declared 1 bit wide (`[0:0]`, `Bool`, `UInt<1>`).
fn shared_when_is_one_bit(e: &Expr, params: &[ParamDecl]) -> bool {
    let lit_u32 = |x: &Expr| match &x.kind {
        ExprKind::Literal(LitKind::Dec(v))
        | ExprKind::Literal(LitKind::Hex(v))
        | ExprKind::Literal(LitKind::Bin(v)) => Some(*v),
        _ => None,
    };
    match &e.kind {
        ExprKind::Binary(op, _, _) => matches!(
            op,
            BinOp::Eq
                | BinOp::Neq
                | BinOp::Lt
                | BinOp::Gt
                | BinOp::Lte
                | BinOp::Gte
                | BinOp::And
                | BinOp::Or
        ),
        ExprKind::Unary(op, inner) => match op {
            UnaryOp::Not | UnaryOp::RedAnd | UnaryOp::RedOr | UnaryOp::RedXor => true,
            UnaryOp::BitNot => shared_when_is_one_bit(inner, params),
            UnaryOp::Neg => false,
        },
        ExprKind::Bool(_) => true,
        ExprKind::Literal(LitKind::Sized(w, _)) => *w == 1,
        ExprKind::Ident(name) => params.iter().any(|p| {
            p.name.name == *name
                && match &p.kind {
                    ParamKind::WidthConst(hi, lo) => {
                        matches!((lit_u32(hi), lit_u32(lo)), (Some(h), Some(l)) if h == l)
                    }
                    ParamKind::Logic(TypeExpr::Bool) | ParamKind::Logic(TypeExpr::Bit) => true,
                    ParamKind::Logic(TypeExpr::UInt(w)) => lit_u32(w) == Some(1),
                    _ => false,
                }
        }),
        _ => false,
    }
}
