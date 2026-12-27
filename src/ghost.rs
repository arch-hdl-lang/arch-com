//! Rules for `ghost` blocks.
//!
//! A `ghost Name ... end ghost Name` block inside a module holds modeling
//! code that exists only for `assert`, `assume` and `cover`. The parser
//! flattens its items into the module body and tags each with the block
//! name, so every other pass treats them as ordinary items. This pass
//! enforces what makes skipping them in synthesis sound:
//!
//! 1. Only assertions and ghost code read a ghost signal.
//! 2. Ghost code assigns only ghost signals.
//! 3. Every ghost register has a reset.
//!
//! Rule 1 is checked by construction, not by walking expressions: the
//! design with its ghost items and assertions removed must still type-check.
//! Whatever the design reads a ghost signal through (a `let`, an instance
//! connection, a `guard`, a lowered thread), the name is then undefined.

/// The comment that opens the emitted ghost region. `arch prove --power-up`
/// keeps a `translate_off` region that starts with it.
pub const REGION: &str = "// Ghost code: read only by assertions, skipped by synthesis.";

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::ast::{
    AssertKind, BusDecl, BusPerspective, BusPortInfo, Expr, ExprKind, ForRange, GenItem,
    GenerateDecl, Ident, InsideMember, Item, ModuleBodyItem, ModuleDecl, PortDecl, RegReset,
    SourceFile, Stmt, TypeExpr,
};
use crate::diagnostics::CompileError;
use crate::lexer::Span;
use crate::resolve;
use crate::typecheck::TypeChecker;

/// Signals declared by the ghost blocks of `m`, each with its block.
fn ghost_signals(m: &ModuleDecl) -> HashMap<&str, &Ident> {
    let mut names = HashMap::new();
    for item in &m.body {
        let Some(block) = item.ghost() else { continue };
        match item {
            ModuleBodyItem::RegDecl(r) => {
                names.insert(r.name.name.as_str(), block);
            }
            ModuleBodyItem::WireDecl(w) => {
                names.insert(w.name.name.as_str(), block);
            }
            ModuleBodyItem::LetBinding(l) if l.ty.is_some() => {
                names.insert(l.name.name.as_str(), block);
                for field in &l.destructure_fields {
                    names.insert(field.name.as_str(), block);
                }
            }
            _ => {}
        }
    }
    names
}

/// The signal an assignment target names, under any slice, index or field.
fn target_base(expr: &Expr) -> Option<&String> {
    match &expr.kind {
        ExprKind::Ident(name) => Some(name),
        ExprKind::BitSlice(base, _, _)
        | ExprKind::PartSelect(base, _, _, _)
        | ExprKind::Index(base, _)
        | ExprKind::FieldAccess(base, _) => target_base(base),
        _ => None,
    }
}

fn check_targets(
    stmts: &[Stmt],
    block: &Ident,
    ghosts: &HashMap<&str, &Ident>,
    assigned: &mut HashSet<String>,
    errors: &mut Vec<CompileError>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Assign(a) => {
                let driven = target_base(&a.target);
                assigned.extend(driven.cloned());
                if !driven.is_some_and(|name| ghosts.contains_key(name.as_str())) {
                    let what = driven.map_or_else(
                        || "a design signal".to_owned(),
                        |name| format!("the design signal `{name}`"),
                    );
                    errors.push(CompileError::general(
                        &format!(
                            "ghost block `{}` assigns {what}; ghost code may assign only \
                             signals declared in a ghost block, because synthesis skips it",
                            block.name
                        ),
                        a.target.span,
                    ));
                }
            }
            Stmt::IfElse(ife) => {
                check_targets(&ife.then_stmts, block, ghosts, assigned, errors);
                check_targets(&ife.else_stmts, block, ghosts, assigned, errors);
            }
            Stmt::Match(m) => {
                for arm in &m.arms {
                    check_targets(&arm.body, block, ghosts, assigned, errors);
                }
            }
            Stmt::For(f) => check_targets(&f.body, block, ghosts, assigned, errors),
            Stmt::Init(init) => check_targets(&init.body, block, ghosts, assigned, errors),
            Stmt::DoUntil { body, .. } => check_targets(body, block, ghosts, assigned, errors),
            // A log statement opens and closes its own `translate_off`
            // region, which would end the ghost region early.
            Stmt::Log(l) => errors.push(CompileError::general(
                &format!(
                    "ghost block `{}` holds a `log` statement, which ghost code cannot carry",
                    block.name
                ),
                l.span,
            )),
            Stmt::WaitUntil(..) => {}
        }
    }
}

/// Rules 2 and 3 for one module.
fn check_module(m: &ModuleDecl, errors: &mut Vec<CompileError>) {
    let ghosts = ghost_signals(m);
    let mut assigned = HashSet::new();
    let mut registers = Vec::new();
    for item in &m.body {
        let Some(block) = item.ghost() else { continue };
        match item {
            ModuleBodyItem::RegDecl(r) => {
                registers.push(r);
                if matches!(r.reset, RegReset::None) {
                    errors.push(CompileError::general(
                        &format!(
                            "ghost register `{}` has no reset; a rule that reads it would \
                             depend on its power-up value. Give it `reset <signal> => <value>`",
                            r.name.name
                        ),
                        r.name.span,
                    ));
                }
            }
            ModuleBodyItem::CombBlock(b) => {
                check_targets(&b.stmts, block, &ghosts, &mut HashSet::new(), errors)
            }
            ModuleBodyItem::RegBlock(b) => {
                check_targets(&b.stmts, block, &ghosts, &mut assigned, errors)
            }
            ModuleBodyItem::LetBinding(l) => {
                // `let x = expr;` with no type assigns an existing signal.
                if l.ty.is_none() && !ghosts.contains_key(l.name.name.as_str()) {
                    errors.push(CompileError::general(
                        &format!(
                            "ghost block `{}` assigns the design signal `{}`; ghost code may \
                             assign only signals declared in a ghost block, because synthesis \
                             skips it",
                            block.name, l.name.name
                        ),
                        l.name.span,
                    ));
                }
            }
            _ => {}
        }
    }
    // A register that no `seq` assigns would get its reset process outside
    // the ghost region.
    for r in registers {
        if !assigned.contains(&r.name.name) {
            errors.push(CompileError::general(
                &format!(
                    "ghost register `{}` is never assigned in a ghost `seq`;                      a value that never changes is a `let`",
                    r.name.name
                ),
                r.name.span,
            ));
        }
    }
}

/// An instance output connected to an undeclared name declares that net, so
/// removing the ghost declarations would not make such a connection fail.
/// Check instance connections directly, in both directions.
fn check_instances(m: &ModuleDecl, errors: &mut Vec<CompileError>) {
    let ghosts = ghost_signals(m);
    if ghosts.is_empty() {
        return;
    }
    for inst in crate::comb_graph::collect_insts(m) {
        for conn in &inst.connections {
            let mut names = HashSet::new();
            crate::comb_graph::collect_expr_idents(&conn.signal, &mut names);
            let mut found: Vec<&String> = names
                .iter()
                .filter(|n| ghosts.contains_key(n.as_str()))
                .collect();
            found.sort();
            if let Some(name) = found.first() {
                errors.push(CompileError::general(
                    &format!(
                        "instance `{}` is connected to `{name}`, which is declared in ghost \
                         block `{}`; an instance is part of the design and synthesis skips \
                         ghost code",
                        inst.name.name,
                        ghosts[name.as_str()].name
                    ),
                    conn.span,
                ));
            }
        }
    }
}

/// The design as synthesis sees it: no ghost items and no assertions.
fn without_ghost(source: &SourceFile) -> SourceFile {
    let mut design = source.clone();
    for item in &mut design.items {
        if let Item::Module(m) = item {
            if m.body.iter().any(|i| i.ghost().is_some()) {
                m.body
                    .retain(|i| i.ghost().is_none() && !matches!(i, ModuleBodyItem::Assert(_)));
            }
        }
    }
    design
}

/// Check the ghost rules. Call only on a source that already type-checks.
pub fn check(source: &SourceFile, file_scopes: &[Range<usize>]) -> Vec<CompileError> {
    let mut errors = Vec::new();
    let mut ghosts: HashMap<&str, &Ident> = HashMap::new();
    for item in &source.items {
        if let Item::Module(m) = item {
            check_module(m, &mut errors);
            check_instances(m, &mut errors);
            ghosts.extend(ghost_signals(m));
        }
    }
    if ghosts.is_empty() {
        return errors;
    }
    let design = without_ghost(source);
    let found = match resolve::resolve(&design) {
        Ok(symbols) => {
            // Without its ghost signal a design read of that name would
            // bind to the global, and the check below would see nothing.
            for (name, block) in &ghosts {
                if symbols.globals.contains_key(*name) {
                    errors.push(CompileError::general(
                        &format!(
                            "ghost signal `{name}` of block `{}` has the name of a global                              declaration; rename it",
                            block.name
                        ),
                        block.span,
                    ));
                }
            }
            TypeChecker::new(&symbols, &design)
                .with_file_scopes(file_scopes.to_vec())
                .check()
                .err()
        }
        Err(found) => Some(found),
    };
    for error in found.unwrap_or_default() {
        errors.push(match &error {
            CompileError::UndefinedName { name, span } => match ghosts.get(name.as_str()) {
                Some(block) => CompileError::general(
                    &format!(
                        "`{name}` is declared in ghost block `{}`; only assert, assume, cover \
                         and ghost code may read or assign it, because synthesis skips it",
                        block.name
                    ),
                    Span::new(span.offset(), span.offset() + span.len()),
                ),
                None => error,
            },
            _ => error,
        });
    }
    errors
}

// ── Rules declared in a `bus` ─────────────────────────────────────────────

/// Clock name that ghost code in a bus carries until a port copies it.
pub const BUS_CLOCK: &str = "__bus_clock";
/// Reset name that ghost code in a bus carries until a port copies it.
pub const BUS_RESET: &str = "__bus_reset";

/// What a bare name in the rules of a bus stands for at one port.
struct PortNames<'a> {
    bus: &'a BusDecl,
    port: &'a Ident,
    signals: HashSet<&'a str>,
    ghost: HashSet<&'a str>,
    /// Bus parameter values at this port: the override, else the default.
    params: HashMap<&'a str, Expr>,
    /// `for` variables in scope.
    bound: Vec<String>,
    /// Functions declared at the top level or in a package.
    functions: &'a HashSet<String>,
    /// The walk is inside a rule, where `past`, `rose` and `fell` are legal.
    in_rule: bool,
    error: Option<CompileError>,
}

impl PortNames<'_> {
    /// Keep the first error.
    fn refuse(&mut self, message: &str, span: Span) {
        if self.error.is_none() {
            self.error = Some(CompileError::general(message, span));
        }
    }

    /// A pattern is resolved where the copy lands, so a name in it would be
    /// looked up in the module.
    fn pattern(&mut self, pattern: &mut crate::ast::Pattern) {
        match pattern {
            crate::ast::Pattern::Ident(name) => self.refuse(
                &format!(
                    "a rule or ghost code in a bus cannot match on the name `{}`; \
                     use a literal or `Enum::Variant`",
                    name.name
                ),
                name.span,
            ),
            crate::ast::Pattern::Literal(e) => self.expr(e),
            crate::ast::Pattern::EnumVariant(..) | crate::ast::Pattern::Wildcard => (),
        }
    }

    fn local(&self, name: &str) -> String {
        format!("{}_{name}", self.port.name)
    }

    fn ty(&mut self, ty: &mut TypeExpr) {
        match ty {
            TypeExpr::UInt(e) | TypeExpr::SInt(e) => self.expr(e),
            TypeExpr::Vec(inner, e) => {
                self.ty(inner);
                self.expr(e);
            }
            // A struct or enum is global. A type param of the bus would be
            // looked up in the module.
            TypeExpr::Named(name) => {
                if self.bus.params.iter().any(|p| p.name.name == name.name) {
                    let message = format!(
                        "ghost code in a bus cannot use the type param `{}` yet",
                        name.name
                    );
                    self.refuse(&message, name.span);
                }
            }
            _ => (),
        }
    }

    fn exprs<'e>(&mut self, all: impl IntoIterator<Item = &'e mut Expr>) {
        for e in all {
            self.expr(e);
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        let span = e.span;
        match &mut e.kind {
            ExprKind::Ident(name) => {
                if self.bound.iter().any(|b| b == name) {
                } else if self.ghost.contains(name.as_str()) {
                    *name = self.local(name);
                } else if self.signals.contains(name.as_str()) {
                    let field = Ident::new(name.clone(), span);
                    let port = Expr {
                        kind: ExprKind::Ident(self.port.name.clone()),
                        span,
                        parenthesized: false,
                    };
                    e.kind = ExprKind::FieldAccess(Box::new(port), field);
                } else if let Some(value) = self.params.get(name.as_str()) {
                    let mut value = value.clone();
                    value.parenthesized = true;
                    *e = value;
                } else if self.error.is_none() {
                    self.error = Some(CompileError::general(
                        &format!(
                            "bus `{}` has no signal, param or ghost signal `{name}`; \
                             its rules and ghost code read nothing else",
                            self.bus.name.name
                        ),
                        span,
                    ));
                }
            }
            ExprKind::Literal(_)
            | ExprKind::SynthIdent(..)
            | ExprKind::EnumVariant(..)
            | ExprKind::Todo
            | ExprKind::Bool(_) => (),
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::Repeat(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Unary(_, a)
            | ExprKind::FieldAccess(a, _)
            | ExprKind::Clog2(a)
            | ExprKind::Onehot(a)
            | ExprKind::LatencyAt(a, _)
            | ExprKind::Signed(a)
            | ExprKind::Unsigned(a)
            | ExprKind::SvaNext(_, a) => self.expr(a),
            ExprKind::MethodCall(a, _, args) => {
                self.expr(a);
                self.exprs(args);
            }
            ExprKind::Cast(a, ty) | ExprKind::ScaledQuantize(a, ty, ..) => {
                self.expr(a);
                self.ty(ty);
            }
            ExprKind::BitSlice(a, b, c)
            | ExprKind::PartSelect(a, b, c, _)
            | ExprKind::Ternary(a, b, c) => {
                self.expr(a);
                self.expr(b);
                self.expr(c);
            }
            ExprKind::StructLiteral(_, fields) => {
                self.exprs(fields.iter_mut().map(|f| &mut f.value))
            }
            ExprKind::Match(a, arms) => {
                self.expr(a);
                for arm in arms {
                    self.pattern(&mut arm.pattern);
                    self.stmts(&mut arm.body);
                }
            }
            ExprKind::ExprMatch(a, arms) => {
                self.expr(a);
                for arm in arms {
                    self.pattern(&mut arm.pattern);
                    self.expr(&mut arm.value);
                }
            }
            ExprKind::Concat(parts) => self.exprs(parts),
            ExprKind::FunctionCall(name, parts) | ExprKind::PipelinedCall(name, parts, _) => {
                // A function of the module would mean something else at
                // every port.
                // The built-ins that read earlier cycles mean the same at
                // every port. Like any rule they are legal only in a rule.
                if matches!(name.as_str(), "past" | "rose" | "fell") {
                    if !self.in_rule {
                        let message = format!(
                            "`{name}` is legal only in a rule (`assert`, `assume`, `cover`); \
                             ghost code in a bus keeps an earlier value in a ghost register"
                        );
                        self.refuse(&message, span);
                    }
                } else if !self.functions.contains(name.as_str()) {
                    let message = format!(
                        "a rule or ghost code in a bus may call only a top-level or package \
                         function, and `{name}` is not one"
                    );
                    self.refuse(&message, span);
                }
                self.exprs(parts);
            }
            ExprKind::Inside(a, members) => {
                self.expr(a);
                for m in members {
                    match m {
                        InsideMember::Single(x) => self.expr(x),
                        InsideMember::Range(lo, hi) => {
                            self.expr(lo);
                            self.expr(hi);
                        }
                    }
                }
            }
        }
    }

    fn stmts(&mut self, all: &mut [Stmt]) {
        for s in all {
            match s {
                Stmt::Assign(a) => {
                    self.expr(&mut a.target);
                    self.expr(&mut a.value);
                }
                Stmt::IfElse(i) => {
                    self.expr(&mut i.cond);
                    self.stmts(&mut i.then_stmts);
                    self.stmts(&mut i.else_stmts);
                }
                Stmt::Match(m) => {
                    self.expr(&mut m.scrutinee);
                    for arm in &mut m.arms {
                        self.pattern(&mut arm.pattern);
                        self.stmts(&mut arm.body);
                    }
                }
                Stmt::For(f) => {
                    match &mut f.range {
                        ForRange::Range(a, b) => {
                            self.expr(a);
                            self.expr(b);
                        }
                        ForRange::ValueList(values) => self.exprs(values),
                    }
                    self.bound.push(f.var.name.clone());
                    self.stmts(&mut f.body);
                    self.bound.pop();
                }
                Stmt::Init(b) => self.stmts(&mut b.body),
                Stmt::WaitUntil(e, _) => self.expr(e),
                Stmt::DoUntil { body, cond, .. } => {
                    self.stmts(body);
                    self.expr(cond);
                }
                Stmt::Log(l) => self.exprs(&mut l.args),
            }
        }
    }
}

/// The module-level items that one port's copy of the bus rules consists of.
fn port_rules(
    bus: &BusDecl,
    port: &Ident,
    info: &BusPortInfo,
    clock: &Ident,
    reset: &Ident,
    functions: &HashSet<String>,
) -> Result<Vec<ModuleBodyItem>, CompileError> {
    let conditional = bus
        .generates
        .iter()
        .flat_map(|g| g.then_signals.iter().chain(&g.else_signals));
    let mut names = PortNames {
        bus,
        port,
        signals: bus
            .signals
            .iter()
            .chain(conditional)
            .map(|s| s.name.name.as_str())
            .collect(),
        ghost: bus
            .ghost_items
            .iter()
            .filter_map(|item| match item {
                ModuleBodyItem::RegDecl(r) => Some(r.name.name.as_str()),
                ModuleBodyItem::WireDecl(w) => Some(w.name.name.as_str()),
                ModuleBodyItem::LetBinding(l) if l.ty.is_some() => Some(l.name.name.as_str()),
                _ => None,
            })
            .collect(),
        params: HashMap::new(),
        bound: Vec::new(),
        functions,
        in_rule: false,
        error: None,
    };
    // `<port>_<name>` is also the flattened name of a bus signal.
    if let Some(name) = names.ghost.iter().find(|g| names.signals.contains(*g)) {
        return Err(CompileError::general(
            &format!(
                "bus `{}` has both a signal and a ghost signal named `{name}`",
                bus.name.name
            ),
            bus.name.span,
        ));
    }
    // In declaration order, so that a default may use an earlier param. An
    // override is written in the module and is left as it is. A param with
    // neither keeps its name.
    for p in &bus.params {
        let given = info.params.iter().find(|a| a.name.name == p.name.name);
        let value = match (given, &p.default) {
            (Some(given), _) => given.value.clone(),
            (None, Some(default)) => {
                let mut value = default.clone();
                names.expr(&mut value);
                value
            }
            (None, None) => Expr {
                kind: ExprKind::Ident(p.name.name.clone()),
                span: p.name.span,
                parenthesized: false,
            },
        };
        names.params.insert(p.name.name.as_str(), value);
    }
    let block = |tag: &Option<Ident>| {
        tag.as_ref()
            .map(|t| Ident::new(format!("{}_{}", port.name, t.name), t.span))
    };
    let mut items = Vec::new();
    for item in &bus.ghost_items {
        let mut item = item.clone();
        match &mut item {
            ModuleBodyItem::RegDecl(r) => {
                r.ghost = block(&r.ghost);
                r.name.name = names.local(&r.name.name);
                names.ty(&mut r.ty);
                names.exprs(r.init.as_mut());
                if let Some(guard) = &r.guard {
                    names.refuse("a ghost register in a bus takes no `guard`", guard.span);
                }
                match &mut r.reset {
                    RegReset::None => (),
                    RegReset::Inherit(signal, value) => {
                        signal.name = reset.name.clone();
                        names.expr(value);
                    }
                    // The kind and level are the module's, not the bus's.
                    RegReset::Explicit(signal, ..) => names.refuse(
                        "ghost code in a bus names no reset kind or level: write `reset => VALUE`",
                        signal.span,
                    ),
                }
            }
            ModuleBodyItem::WireDecl(w) => {
                w.ghost = block(&w.ghost);
                w.name.name = names.local(&w.name.name);
                names.ty(&mut w.ty);
            }
            ModuleBodyItem::LetBinding(l) => {
                l.ghost = block(&l.ghost);
                if l.ty.is_none() && !names.ghost.contains(l.name.name.as_str()) {
                    return Err(CompileError::general(
                        &format!(
                            "ghost code in a bus assigns only its own ghost signals, \
                             and `{}` is not one",
                            l.name.name
                        ),
                        l.name.span,
                    ));
                }
                l.name.name = names.local(&l.name.name);
                if let Some(ty) = &mut l.ty {
                    names.ty(ty);
                }
                names.expr(&mut l.value);
            }
            ModuleBodyItem::CombBlock(c) => {
                c.ghost = block(&c.ghost);
                names.stmts(&mut c.stmts);
            }
            ModuleBodyItem::RegBlock(b) => {
                b.ghost = block(&b.ghost);
                b.clock.name = clock.name.clone();
                names.stmts(&mut b.stmts);
            }
            other => unreachable!("a ghost block holds no {other:?}"),
        }
        items.push(item);
    }
    names.in_rule = true;
    for rule in &bus.rules {
        let mut rule = rule.clone();
        if let Some(name) = &mut rule.name {
            name.name = names.local(&name.name);
        }
        // Rules are written from the initiator's side.
        if info.perspective == BusPerspective::Target {
            rule.kind = match rule.kind {
                AssertKind::Assert => AssertKind::Assume,
                AssertKind::Assume => AssertKind::Assert,
                AssertKind::Cover => AssertKind::Cover,
            };
        }
        names.expr(&mut rule.expr);
        items.push(ModuleBodyItem::Assert(rule));
    }
    match names.error {
        Some(error) => Err(error),
        None => Ok(items),
    }
}

type Aliases = HashMap<String, (String, Vec<crate::ast::ParamAssign>)>;

/// `type Alias = Bus<PARAM=...>;` as an entry of [`Aliases`].
fn alias(
    a: &crate::ast::TypeAliasDecl,
) -> Option<(String, (String, Vec<crate::ast::ParamAssign>))> {
    match &a.ty {
        TypeExpr::Named(target) => Some((
            a.name.name.clone(),
            (target.name.clone(), a.bus_params.clone()),
        )),
        _ => None,
    }
}

/// Give every module port of a bus that declares rules its own copy of the
/// rules and of the ghost code they read, as ordinary module items. Later
/// passes then need to know nothing about rules in a bus.
///
/// A name in the bus stands for `<port>.<signal>`, a ghost signal becomes
/// `<port>_<name>`, and a `target` port swaps `assert` and `assume`. The
/// module supplies the clock and the reset, so it must have exactly one of
/// each.
pub fn expand_bus_rules(items: &mut [Item]) -> Result<(), CompileError> {
    let mut buses: HashMap<String, BusDecl> = HashMap::new();
    let mut functions: HashSet<String> = HashSet::new();
    // What a type alias stands for, for `port p: initiator Alias;`.
    let mut aliases: Aliases = HashMap::new();
    let mut declare = |b: &BusDecl| {
        if !b.rules.is_empty() || !b.ghost_items.is_empty() {
            buses.insert(b.name.name.clone(), b.clone());
        }
    };
    for item in items.iter() {
        match item {
            Item::Bus(b) => declare(b),
            Item::Function(f) => {
                functions.insert(f.name.name.clone());
            }
            Item::Package(p) => {
                p.buses.iter().for_each(&mut declare);
                functions.extend(p.functions.iter().map(|f| f.name.name.clone()));
                aliases.extend(p.aliases.iter().filter_map(alias));
            }
            _ => (),
        }
    }
    if buses.is_empty() {
        return Ok(());
    }
    /// The bus that a port names, directly or through type aliases, if it
    /// declares rules, with the params that the aliases add.
    fn ruled<'a>(
        buses: &'a HashMap<String, BusDecl>,
        aliases: &Aliases,
        p: &PortDecl,
    ) -> Option<(&'a BusDecl, BusPortInfo)> {
        let mut info = p.bus_info.clone()?;
        // A chain of aliases ends at a bus; the bound guards against a cycle.
        for _ in 0..16 {
            let Some((target, inherited)) = aliases.get(&info.bus_name.name) else {
                break;
            };
            let mut params = inherited.clone();
            for given in &info.params {
                params.retain(|p| p.name.name != given.name.name);
                params.push(given.clone());
            }
            info.params = params;
            info.bus_name.name = target.clone();
        }
        Some((buses.get(&info.bus_name.name)?, info))
    }
    // A bus is checked even if no module has a port of it.
    for bus in buses.values() {
        let port = Ident::new("port".to_string(), bus.name.span);
        let info = BusPortInfo {
            bus_name: bus.name.clone(),
            perspective: BusPerspective::Initiator,
            params: Vec::new(),
            count: None,
        };
        port_rules(bus, &port, &info, &port, &port, &functions)?;
    }
    for item in items.iter_mut() {
        let Item::Module(m) = item else {
            if let Some(p) = item
                .ports()
                .iter()
                .find(|p| ruled(&buses, &aliases, p).is_some())
            {
                return Err(CompileError::general(
                    "the bus of this port declares rules, which only a `module` can carry",
                    p.span,
                ));
            }
            continue;
        };
        let mut aliases = aliases.clone();
        aliases.extend(m.body.iter().filter_map(|i| match i {
            ModuleBodyItem::TypeAlias(a) => alias(a),
            _ => None,
        }));
        let aliases = &aliases;
        // Ports that a `generate` declares do not exist yet at this point.
        fn generated(items: &[GenItem]) -> impl Iterator<Item = &PortDecl> {
            items.iter().filter_map(|i| match i {
                GenItem::Port(p) => Some(p),
                _ => None,
            })
        }
        for item in &m.body {
            let ModuleBodyItem::Generate(g) = item else {
                continue;
            };
            let found = match g {
                GenerateDecl::For(f) => {
                    generated(&f.items).find(|p| ruled(&buses, aliases, p).is_some())
                }
                GenerateDecl::If(i) => generated(&i.then_items)
                    .chain(generated(&i.else_items))
                    .find(|p| ruled(&buses, aliases, p).is_some()),
            };
            if let Some(p) = found {
                return Err(CompileError::general(
                    "the bus of this port declares rules, which a port inside `generate` cannot carry yet",
                    p.span,
                ));
            }
        }
        let mut added = Vec::new();
        for p in &m.ports {
            let Some((bus, info)) = ruled(&buses, aliases, p) else {
                continue;
            };
            if info.count.is_some() {
                return Err(CompileError::general(
                    &format!(
                        "bus `{}` declares rules, which a `Vec` of bus ports cannot carry yet",
                        bus.name.name
                    ),
                    p.span,
                ));
            }
            let only = |what: &str, wanted: fn(&TypeExpr) -> bool| {
                let mut found = m.ports.iter().filter(|q| wanted(&q.ty));
                match (found.next(), found.next()) {
                    (Some(one), None) => Ok(one.name.clone()),
                    _ => Err(CompileError::general(
                        &format!(
                            "bus `{}` declares rules, and module `{}` must have exactly one \
                             {what} port to run them on",
                            bus.name.name, m.name.name
                        ),
                        p.span,
                    )),
                }
            };
            let clock = only("clock", |t| matches!(t, TypeExpr::Clock(_)))?;
            let reset = only("reset", |t| matches!(t, TypeExpr::Reset(..)))?;
            added.extend(port_rules(bus, &p.name, &info, &clock, &reset, &functions)?);
        }
        m.body.extend(added);
    }
    Ok(())
}
