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
    Expr, ExprKind, Ident, Item, ModuleBodyItem, ModuleDecl, RegReset, SourceFile, Stmt,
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
