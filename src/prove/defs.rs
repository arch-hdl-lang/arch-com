//! Lean definitions kept beside a design and passed with `--defs`.
//!
//! The file states what a proof is about (for a pipeline, the word each
//! stage holds). The compiler pastes it ahead of the generic theorems, so it
//! must not be able to change what those theorems mean or how they are
//! proved. Three things enforce that:
//!
//! - the text may hold only `def` and `abbrev` declarations (checked here);
//! - it is emitted inside `namespace Defs`, so a helper cannot shadow a name
//!   the generic proof uses, and the names the proof needs are re-exported
//!   with their expected types;
//! - the axioms Lean reports for the final theorems are checked against a
//!   fixed list (`check_axioms`).

use miette::{bail, IntoDiagnostic, Result, WrapErr};
use std::{collections::BTreeSet, fs, path::Path};

// Lean command and proof keywords. None may appear anywhere in the file, so
// a definition body cannot end early and start another command.
const DENIED: &[&str] = &[
    "add_decl_doc",
    "alias",
    "attribute",
    "axiom",
    "binder_predicate",
    "by",
    "class",
    "constant",
    "decreasing_by",
    "deriving",
    "elab",
    "elab_rules",
    "end",
    "example",
    "export",
    "extends",
    "import",
    "in",
    "include",
    "inductive",
    "infix",
    "infixl",
    "infixr",
    "instance",
    "irreducible_def",
    "lemma",
    "local",
    "macro",
    "macro_rules",
    "mutual",
    "namespace",
    "nomatch",
    "noncomputable",
    "notation",
    "omit",
    "opaque",
    "open",
    "partial",
    "postfix",
    "prefix",
    "private",
    "protected",
    "scoped",
    "seal",
    "section",
    "set_option",
    "sorry",
    "structure",
    "syntax",
    "termination_by",
    "theorem",
    "universe",
    "unsafe",
    "unseal",
    "variable",
    "where",
];
const DENIED_PREFIXES: &[&str] = &["run_", "declare_", "register_", "builtin_", "initialize"];
// `#` starts a command, `%` and `$` appear in elaborator and macro syntax,
// a backtick starts a name literal or quotation, and strings, block
// comments and quoted names could hide any of the above.
const DENIED_TEXT: &[&str] = &["\"", "#", "%", "$", "`", "«", "»", "@[", "/-", "-/"];

const AXIOMS: &[&str] = &[
    "propext",
    "Classical.choice",
    "Quot.sound",
    "Lean.ofReduceBool",
    "Lean.trustCompiler",
];

fn word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '\'' | '!' | '?')
}

/// Check the definitions text and return it with the names it declares.
fn checked(text: &str) -> Result<(String, Vec<String>)> {
    let code: Vec<&str> = text
        .lines()
        .map(|l| l.split("--").next().unwrap_or("").trim_end())
        .collect();
    let reject =
        |what: String| -> Result<()> { bail!("--defs may hold only def and abbrev, found {what}") };
    for token in DENIED_TEXT {
        if code.iter().any(|l| l.contains(token)) {
            reject(format!("`{token}`"))?;
        }
    }
    let mut names = vec![];
    let mut declarations = 0;
    for line in code.iter().filter(|l| !l.is_empty()) {
        let top = !line.starts_with(char::is_whitespace);
        if top {
            // The declared name is one plain identifier, so it stays inside
            // the namespace the text is emitted in.
            let rest = line
                .strip_prefix("def ")
                .or_else(|| line.strip_prefix("abbrev "))
                .map(str::trim_start);
            let name = rest.map(|r| r.split(|c| !word(c)).next().unwrap_or(""));
            match (rest, name) {
                (Some(rest), Some(name))
                    if !name.is_empty() && !rest[name.len()..].starts_with('.') =>
                {
                    names.push(name.to_owned())
                }
                _ => reject(format!("`{line}`"))?,
            }
        }
        for w in line.split(|c| !word(c)).filter(|w| !w.is_empty()) {
            if w == "_root_"
                || DENIED.contains(&w)
                || DENIED_PREFIXES.iter().any(|p| w.starts_with(p))
            {
                reject(format!("`{w}`"))?;
            }
            if matches!(w, "def" | "abbrev") {
                declarations += 1;
            }
        }
    }
    if names.is_empty() {
        reject("nothing".into())?;
    }
    // Every declaration starts its own line, so none hides in a body.
    if declarations != names.len() {
        reject("a declaration that does not start its line".into())?;
    }
    let unique: BTreeSet<_> = names.iter().collect();
    if unique.len() != names.len() {
        reject("a repeated name".into())?;
    }
    Ok((code.join("\n"), names))
}

/// The payload projection of an `n`-stage pipeline: `Word`, `source`,
/// `data0`..`data{n-1}` and `datapath`, over the imported `State`. An
/// optional `stall{i}` states stage `i`'s own stall condition when the
/// compiler cannot translate the source expression. Returns the Lean text
/// and the stages that have a `stall{i}`.
pub(super) fn pipeline(path: &Path, n: usize) -> Result<(String, Vec<usize>)> {
    let text = fs::read_to_string(path)
        .into_diagnostic()
        .wrap_err("cannot read --defs")?;
    let (code, names) = checked(&text)?;
    let mut exports = String::from("abbrev Word := Defs.Word\n");
    exports.push_str("def source (s : State) : Packet Word := Defs.source s\n");
    let mut required = vec!["Word".to_owned(), "source".to_owned()];
    let mut stalls = vec![];
    for i in 0..n {
        required.push(format!("data{i}"));
        exports.push_str(&format!(
            "def data{i} (s : State) : Word := Defs.data{i} s\n"
        ));
        if names.contains(&format!("stall{i}")) {
            stalls.push(i);
            exports.push_str(&format!(
                "def stall{i} (s : State) : Bool := Defs.stall{i} s\n"
            ));
        }
    }
    required.push("datapath".to_owned());
    exports.push_str("def datapath (s t : State) : Prop := Defs.datapath s t\n");
    for name in &required {
        if !names.contains(name) {
            bail!(
                "--defs for a {n}-stage pipeline must define {}, missing {name}",
                required.join(", ")
            )
        }
    }
    Ok((
        format!("namespace Defs\n{code}\nend Defs\n{exports}"),
        stalls,
    ))
}

/// Require that Lean reported axioms for `theorem` and that every axiom it
/// reported for any theorem is one the generic proofs already rely on.
pub(super) fn check_axioms(report: &str, theorem: &str) -> Result<()> {
    if !report.contains(&format!("'{theorem}' depends on axioms"))
        && !report.contains(&format!("'{theorem}' does not depend on any axioms"))
    {
        bail!("Lean did not report the axioms of {theorem}")
    }
    for list in report.split("depends on axioms: [").skip(1) {
        let Some((list, _)) = list.split_once(']') else {
            bail!("unreadable axiom report from Lean")
        };
        for axiom in list.split(',').map(str::trim).filter(|a| !a.is_empty()) {
            // bv_decide records each SAT certificate check as an axiom
            // named after the theorem. The file cannot declare an axiom,
            // so this form can only come from the solver.
            if !AXIOMS.contains(&axiom) && !axiom.contains("._native.bv_decide.ax_") {
                bail!("with --defs the proof may not depend on axiom {axiom}")
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_definitions_and_lists_their_names() {
        let (code, names) = checked(
            "-- a comment with theorem in it\nabbrev Word := BitVec 8\n\
             def source (s : State) : Packet Word :=\n  ⟨n_v s, n_d s⟩ -- end\n",
        )
        .unwrap();
        assert_eq!(names, ["Word", "source"]);
        assert!(!code.contains("comment"));
    }

    #[test]
    fn rejects_anything_but_definitions() {
        for bad in [
            "",
            "axiom cheat : False",
            "def x := 1\ntheorem t : True := trivial",
            "def x : Nat := 1 axiom cheat : False",
            "def x : Nat :=\n  1\n  axiom cheat : False",
            "def x : True := by trivial",
            "def x : False := sorry",
            "def x := 1\n#eval x",
            "def x := \"axiom\"",
            "def x := 1 /- hidden -/",
            "@[simp] def x := 1",
            "def x := 1 def y := 2",
            "def x := 1\ndef x := 2",
            "set_option maxRecDepth 1 in\ndef x := 1",
            "def x := 1\nmacro \"bv_decide\" : tactic => `(tactic| sorry)",
            "def x := 1\nrun_cmd pure ()",
            "open Nat in def x := 1",
            "def _root_.Pipe.history := 1",
            "def Pipe.Link := 1",
            "def x.y := 1",
            "def x := _root_.Pipe.reset",
            "def  := 1",
        ] {
            assert!(checked(bad).is_err(), "accepted: {bad}");
        }
    }

    #[test]
    fn axiom_report_is_checked_against_the_list() {
        let good = "'Pipe.a' depends on axioms: [propext,\n Classical.choice,\n Quot.sound,\n \
                    clear._native.bv_decide.ax_1_193]\n\
                    'Pipe.b' does not depend on any axioms\n";
        check_axioms(good, "Pipe.a").unwrap();
        check_axioms(good, "Pipe.b").unwrap();
        assert!(check_axioms(good, "Pipe.c").is_err());
        let bad = "'Pipe.a' depends on axioms: [propext, sorryAx]\n";
        assert!(check_axioms(bad, "Pipe.a").is_err());
        let own = "'Pipe.a' depends on axioms: [Pipe.Defs.cheat]\n";
        assert!(check_axioms(own, "Pipe.a").is_err());
    }
}
