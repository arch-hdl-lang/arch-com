//! After Lean rejects a bit-vector obligation, look for a run from reset that explains it.
//!
//! `bv_decide` reports an assignment to the fields of one imported Yosys state
//! (or of two consecutive states). That state may be unreachable. A step
//! obligation is first restated in Lean over runs from reset (`bounded`), which
//! decides whether the obligation itself fails on a run. Where that does not
//! apply, this module maps the assignment back to RTL nets through the same
//! `write_smt2` model the proof imported and asks `yosys-smtbmc` whether a run
//! that follows the proof's own reset convention reaches the reported state.
//! A counterexample that cannot be mapped completely is reported as not
//! searched, never searched for in a weaker form.
mod bounded;
mod table;

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const LIMIT: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(clap::Args)]
pub struct TraceArgs {
    /// After a failed proof, check the failed obligation this many cycles from reset.
    #[arg(long, default_value_t = 20)]
    trace_depth: u32,
    /// Skip the check from reset after a failed proof.
    #[arg(long)]
    no_trace: bool,
}

/// How to search after a failure. A depth of zero disables the search.
pub struct Plan {
    depth: u32,
    keep: bool,
}

impl Plan {
    /// For proofs whose model the search does not understand.
    pub fn none() -> Plan {
        Plan {
            depth: 0,
            keep: false,
        }
    }
}

impl TraceArgs {
    pub fn plan(&self, out_dir: &Option<PathBuf>) -> Plan {
        Plan {
            depth: if self.no_trace { 0 } else { self.trace_depth },
            keep: out_dir.is_some(),
        }
    }
}

#[derive(Debug, PartialEq)]
enum Verdict {
    Reached {
        cycle: u32,
        vcd: PathBuf,
    },
    PowerOn,
    NotReached(u32),
    NotRun(String),
    /// The obligation itself fails on a run from reset.
    Violated {
        cycle: u32,
        vcd: Result<PathBuf, String>,
    },
    /// The obligation holds at every cycle up to this depth.
    Holds(u32),
    /// In a model without a reset run, the reported states are a run from power-up.
    PowerStep {
        cycle: u32,
        vcd: PathBuf,
    },
}

#[derive(Debug, PartialEq, Clone)]
enum Value {
    Bool(bool),
    Bits { literal: String, width: u32 },
}

#[derive(Debug, PartialEq, Clone)]
struct Assign {
    field: u32,
    /// How many states before the last one the field belongs to.
    back: u32,
    value: Value,
}

#[derive(Debug)]
struct Failure {
    line: usize,
    cube: Result<Vec<Assign>, String>,
    /// Every state field Lean assigned, whether or not the search can use them.
    state: Vec<Assign>,
    /// Variables Lean assigned that are not state fields, as Lean printed them.
    free: Vec<(String, String)>,
    /// Lean abstracted part of the goal, so its answer is not a real state.
    spurious: bool,
}

fn value(text: &str) -> Option<Value> {
    match text {
        "true" => return Some(Value::Bool(true)),
        "false" => return Some(Value::Bool(false)),
        _ => {}
    }
    let (number, width) = text.split_once('#')?;
    let width: u32 = width.parse().ok()?;
    let literal = if let Some(hex) = number.strip_prefix("0x") {
        let digits = width.div_ceil(4) as usize;
        if hex.len() > digits || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        if !width.is_multiple_of(4) {
            return None;
        }
        format!("#x{hex:0>digits$}")
    } else {
        if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        format!("(_ bv{number} {width})")
    };
    Some(Value::Bits { literal, width })
}

fn assignment(line: &str) -> Option<Result<Assign, String>> {
    let (name, text) = line.split_once(" = ")?;
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    let reject = || {
        Some(Err(format!(
            "the counterexample assigns `{name}`, which is not a field of one imported RTL state"
        )))
    };
    let Some(rest) = name.strip_prefix('v') else {
        return reject();
    };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let Some(back) = rest[digits..].strip_prefix('✝').and_then(|marks| {
        marks.chars().try_fold(0u32, |n, c| {
            let digit = "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|d| d == c)?;
            n.checked_mul(10)?.checked_add(digit as u32)
        })
    }) else {
        return reject();
    };
    let (Ok(field), Some(value)) = (rest[..digits].parse(), value(text.trim())) else {
        return reject();
    };
    Some(Ok(Assign { field, back, value }))
}

/// Every `bv_decide` counterexample in Lean's output for the given proof file.
fn failures(log: &str) -> Vec<Failure> {
    let lines: Vec<&str> = log.lines().collect();
    let mut found = Vec::new();
    for (i, text) in lines.iter().enumerate() {
        let Some(at) = text.find(": error: The prover found a") else {
            continue;
        };
        if !text[at..].contains("counterexample") {
            continue;
        }
        let mut place = text[..at].rsplit(':');
        let Some(line) = place.nth(1).and_then(|l| l.parse().ok()) else {
            continue;
        };
        let mut cube = Ok(Vec::new());
        let mut state = Vec::new();
        let mut free = Vec::new();
        for next in &lines[i + 1..] {
            match assignment(next) {
                None => break,
                Some(Ok(a)) => {
                    state.push(a.clone());
                    if let Ok(c) = &mut cube {
                        c.push(a);
                    }
                }
                Some(Err(e)) => {
                    if let Some((name, text)) = next.split_once(" = ") {
                        free.push((name.to_owned(), text.trim().to_owned()));
                    }
                    cube = Err(e);
                }
            }
        }
        if matches!(&cube, Ok(c) if c.is_empty()) {
            cube = Err("the counterexample lists no state field".to_owned());
        }
        if text.contains("spurious") {
            cube = Err(
                "Lean marked the counterexample as potentially spurious (abstracted terms)"
                    .to_owned(),
            );
        }
        found.push(Failure {
            line,
            cube,
            state,
            free,
            spurious: text.contains("spurious"),
        });
    }
    found
}

/// Bits of a counterexample value, least significant first.
fn bits(value: &Value) -> Option<Vec<bool>> {
    let (literal, width) = match value {
        Value::Bool(on) => return Some(vec![*on]),
        Value::Bits { literal, width } => (literal, *width as usize),
    };
    let mut out = Vec::with_capacity(width);
    if let Some(hex) = literal.strip_prefix("#x") {
        for c in hex.chars().rev() {
            let d = c.to_digit(16)?;
            out.extend((0..4).map(|i| d >> i & 1 == 1));
        }
    } else {
        let number = literal.strip_prefix("(_ bv")?.split(' ').next()?;
        let mut digits: Vec<u8> = number.bytes().map(|b| b - b'0').collect();
        while digits.iter().any(|d| *d != 0) {
            let mut carry = 0;
            for d in &mut digits {
                let v = carry * 10 + *d;
                *d = v / 2;
                carry = v % 2;
            }
            out.push(carry == 1);
        }
    }
    out.resize(width, false);
    Some(out)
}

/// A net name, a bit position and the value Lean assigned to it.
pub type NetBit = (String, u32, bool);

/// Named net bits assigned by each `bv_decide` counterexample over two
/// imported models. The earlier state is the first one the theorem destructs.
/// Lean marks its field only when the later state has a field of the same
/// index, so an unmarked field belongs to the later state exactly then.
/// A counterexample that names anything else is reported, never guessed at.
pub fn counterexample_nets(
    log: &str,
    earlier: &str,
    later: &str,
) -> Vec<Result<Vec<NetBit>, String>> {
    let models = [nets(later), nets(earlier)];
    failures(log)
        .into_iter()
        .map(|failure| {
            let mut out = Vec::new();
            for a in failure.cube? {
                let [second, first] = &models;
                let (second, first) = (
                    second.as_ref().map_err(Clone::clone)?,
                    first.as_ref().map_err(Clone::clone)?,
                );
                if a.back > 1 {
                    return Err("the counterexample spans more than two states".to_owned());
                }
                let model = if a.back == 1 || !second.declared.contains(&a.field) {
                    first
                } else {
                    second
                };
                let net = model.fields.get(&a.field).ok_or(format!(
                    "state field v{} is internal to the Yosys model and has no public net",
                    a.field
                ))?;
                let value = bits(&a.value)
                    .filter(|b| b.len() == net.width as usize)
                    .ok_or(format!("unexpected value for `{}`", net.name))?;
                let low = net.slice.map_or(0, |s| s.1);
                for (i, on) in value.into_iter().enumerate() {
                    out.push((net.name.clone(), low + i as u32, on));
                }
            }
            Ok(out)
        })
        .collect()
}

#[derive(Debug, PartialEq)]
struct Reset {
    name: String,
    high: bool,
}

#[derive(Debug, PartialEq)]
struct Site {
    theorem: String,
    model: String,
    /// How a run asserts reset, or why the model has no such run.
    reset: Result<Reset, String>,
    /// The theorem destructures `s` before `t`, so `✝¹` names the earlier state.
    ordered: bool,
    /// The number of states (1 or 2) of a theorem that assumes nothing of them
    /// but one step between them, in a model with no `Run`. Any power-up state
    /// then starts a run.
    free: Option<u32>,
}

/// The number of states a theorem header binds, when it has no premise on
/// them but `s_t s t`. The header runs from `theorem` to the tactic block.
fn unguarded(header: &str) -> Option<u32> {
    let (head, _) = header.split_once(":=")?;
    // A binder this does not read, or a premise inside the statement.
    if head.contains(['{', '[', '∀', '∃', '→']) || head.contains("->") {
        return None;
    }
    let mut states: Vec<&str> = Vec::new();
    let mut types: Vec<&str> = Vec::new();
    let mut depth = 0;
    let mut open = 0;
    for (i, c) in head.char_indices() {
        match c {
            '(' => {
                if depth == 0 {
                    open = i + 1;
                }
                depth += 1;
            }
            ')' => {
                depth -= 1;
                if depth == 0 {
                    if let Some((names, kind)) = head[open..i].split_once(" : ") {
                        if kind.trim() == "State" {
                            states.extend(names.split_whitespace());
                        } else {
                            types.push(kind.trim());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let step = match states[..] {
        [_] => None,
        [s, t] => Some(format!("s_t {s} {t}")),
        _ => return None,
    };
    let names = |kind: &str| {
        kind.split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|word| states.contains(&word))
    };
    types
        .iter()
        .all(|kind| Some(*kind) == step.as_deref() || !names(kind))
        .then_some(states.len() as u32)
}

/// Whether the model has no input that reads as a reset.
fn resetless(dir: &Path, site: &Site) -> bool {
    fs::read_to_string(dir.join(&site.model)).is_ok_and(|smt| {
        !smt.lines()
            .filter_map(|l| l.strip_prefix("; yosys-smt2-input "))
            .any(|input| {
                let name = input.to_ascii_lowercase();
                name.contains("rst") || name.contains("reset")
            })
    })
}

/// Whether a name Lean assigned is a variable of the theorem and not a state
/// field this could not read.
fn variable(name: &str) -> bool {
    !name
        .strip_prefix('v')
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

fn paths(lean: &str) -> Vec<Vec<&str>> {
    let mut stack: Vec<&str> = Vec::new();
    lean.lines()
        .map(|line| {
            if let Some(name) = line.strip_prefix("namespace ") {
                stack.push(name.trim());
            } else if let Some(name) = line.strip_prefix("end ") {
                if stack.last() == Some(&name.trim()) {
                    stack.pop();
                }
            }
            stack.clone()
        })
        .collect()
}

fn reset_term(term: &str) -> Option<(&str, bool)> {
    let term = term.trim();
    let (term, high) = match term.strip_prefix('!') {
        Some(t) => (t, false),
        None => (term, true),
    };
    let name = term.strip_prefix("n_")?.split_whitespace().next()?;
    Some((name, high))
}

/// Accept only the plain convention: reset asserted in cycle 0, released
/// afterwards, with no further premise on the run.
fn convention(lines: &[&str], member: &[bool]) -> Result<Reset, String> {
    let none = || {
        "this model has no plain `Run` (reset in cycle 0, then free inputs) to search under"
            .to_owned()
    };
    let start = (0..lines.len())
        .find(|&i| member[i] && lines[i].starts_with("structure Run "))
        .ok_or_else(none)?;
    let fields: Vec<&str> = lines[start + 1..]
        .iter()
        .take_while(|l| l.starts_with("  "))
        .map(|l| l.trim())
        .collect();
    let [first, second, third] = fields[..] else {
        return Err(format!(
            "its `Run` carries premises beyond reset and step ({} fields)",
            fields.len()
        ));
    };
    let head = |field: &str, names: &[&str]| -> Option<String> {
        let (name, body) = field.split_once(" : ")?;
        names.contains(&name).then(|| body.to_owned())
    };
    let (Some(on), Some(off), Some(step)) = (
        head(first, &["start", "reset"]),
        head(second, &["active"]),
        head(third, &["step"]),
    ) else {
        return Err("its `Run` is not the reset, active, step convention".to_owned());
    };
    let signal = on.split(" (").next().unwrap_or_default().to_owned();
    let on_ok = (on.ends_with(" 0) = true") || on.ends_with(" 0)")) && !on.contains('∀');
    let off_ok = off.starts_with('∀')
        && off.contains(&format!(", {signal} ("))
        && off.ends_with("+1)) = false");
    if !on_ok || !off_ok || !step.contains("s_t (") {
        return Err("its `Run` is not the reset, active, step convention".to_owned());
    }
    let resolved = if signal == "reset" {
        (0..lines.len())
            .filter(|&i| member[i])
            .find_map(|i| lines[i].strip_prefix("def reset (s : State) := "))
            .and_then(reset_term)
    } else {
        reset_term(&signal)
    };
    let (name, high) = resolved.ok_or("its reset is not a single input".to_owned())?;
    Ok(Reset {
        name: name.to_owned(),
        high,
    })
}

/// Locate the model, theorem and reset convention for an error line (1-based).
fn site(lean: &str, line: usize) -> Result<Site, String> {
    let lines: Vec<&str> = lean.lines().collect();
    let paths = paths(lean);
    if line == 0 || line > lines.len() {
        return Err("the error is outside the generated proof".to_owned());
    }
    let here = &paths[line - 1];
    let import = (0..line)
        .filter_map(|i| {
            let file = lines[i]
                .strip_prefix("#yosys_import \"")?
                .strip_suffix('"')?;
            (!paths[i].is_empty() && here.starts_with(&paths[i])).then_some((i, file))
        })
        .max_by_key(|&(i, _)| (paths[i].len(), i));
    let Some((at, model)) = import else {
        return Err("the failed theorem is not stated over one imported RTL model".to_owned());
    };
    let scope = &paths[at];
    // Nested namespaces hold other models with their own conventions.
    let member: Vec<bool> = paths.iter().map(|p| p == scope).collect();
    let header = (0..line)
        .rev()
        .find(|&i| {
            let l = lines[i].trim_start_matches("private ");
            l.starts_with("theorem ") || l.starts_with("lemma ")
        })
        .ok_or("no theorem encloses the error")?;
    let name = lines[header]
        .trim_start_matches("private ")
        .split_whitespace()
        .nth(1)
        .unwrap_or("?");
    let body = lines[header..line].join("\n") + "\n";
    let ordered = match (body.find("cases s\n"), body.find("cases t\n")) {
        (Some(s), Some(t)) => s < t,
        _ => false,
    };
    let runs = (0..lines.len()).any(|i| member[i] && lines[i].starts_with("structure Run "));
    Ok(Site {
        theorem: format!("{}.{name}", here.join(".")),
        model: model.to_owned(),
        reset: convention(&lines, &member),
        ordered,
        free: unguarded(&body).filter(|_| !runs),
    })
}

#[derive(Debug, PartialEq, Clone)]
struct Net {
    name: String,
    width: u32,
    /// Yosys exposes one-bit nets as Bool even when the state field is a bit-vector.
    boolean: bool,
    /// The field is this bit range of a wider named net.
    slice: Option<(u32, u32)>,
}

/// Named state fields of the top module of a Yosys `write_smt2 -wires` model.
#[derive(Debug, Default)]
struct Model {
    fields: HashMap<u32, Net>,
    /// Every state field index, named or not.
    declared: Vec<u32>,
    /// Every name of each field. A flattened design aliases one input under several.
    aliases: Vec<(String, u32)>,
    top: String,
    /// Width of every state field, and whether Yosys declares it as Bool.
    sorts: HashMap<u32, (u32, bool)>,
}

fn nets(smt: &str) -> Result<Model, String> {
    let top = smt
        .lines()
        .filter_map(|l| l.strip_prefix("; yosys-smt2-module "))
        .next_back()
        .ok_or("the model names no module")?
        .trim();
    let field = format!("(declare-fun |{top}#");
    let named = format!("(define-fun |{top}_n ");
    let state = format!(" ((state |{top}_s|)) ");
    // A constraint file addresses nets as `[name]`.
    let usable = |name: &str| !name.contains([']', '[', ' ', ':']);
    let mut declared = Vec::new();
    let mut wrappers: HashMap<&str, (bool, &str)> = HashMap::new();
    for line in smt.lines() {
        if let Some(rest) = line.strip_prefix(&field) {
            let Some((index, sort)) = rest.split_once(&format!("| (|{top}_s|) ")) else {
                continue;
            };
            let width = if sort.starts_with("Bool)") {
                Some(1)
            } else {
                sort.strip_prefix("(_ BitVec ")
                    .and_then(|s| s.split(')').next())
                    .and_then(|w| w.parse().ok())
            };
            // Yosys notes the source net, and the bit range when it splits one.
            let origin = sort.split_once(" ; \\").and_then(|(_, note)| {
                let (name, range) = note.split_once(" [")?;
                let range = range.strip_suffix(']')?;
                let (hi, lo) = range.split_once(':').unwrap_or((range, range));
                Some((name, hi.parse::<u32>().ok()?, lo.parse::<u32>().ok()?))
            });
            if let (Ok(index), Some(width)) = (index.parse::<u32>(), width) {
                declared.push((index, width, origin));
            }
        } else if let Some(rest) = line.strip_prefix(&named) {
            let Some((name, rest)) = rest.split_once(&state) else {
                continue;
            };
            let name = name.trim_end_matches('|');
            let sorted = if let Some(t) = rest.strip_prefix("Bool ") {
                Some((true, t))
            } else {
                rest.strip_prefix("(_ BitVec ")
                    .and_then(|t| t.split_once(") "))
                    .map(|x| (false, x.1))
            };
            if let (Some(entry), true) = (sorted, usable(name)) {
                wrappers.entry(name).or_insert(entry);
            }
        }
    }
    let mut model = Model {
        declared: declared.iter().map(|d| d.0).collect(),
        top: top.to_owned(),
        ..Model::default()
    };
    let sort = format!("| (|{top}_s|) Bool)");
    for line in smt.lines().filter(|l| l.starts_with(&field)) {
        if let Some(index) = line[field.len()..]
            .split('|')
            .next()
            .and_then(|i| i.parse::<u32>().ok())
        {
            model.sorts.insert(index, (0, line.contains(&sort)));
        }
    }
    for (index, width, origin) in declared {
        if let Some(entry) = model.sorts.get_mut(&index) {
            entry.0 = width;
        }
        let whole = format!("(|{top}#{index}| state))");
        let bit = format!("(= ((_ extract 0 0) (|{top}#{index}| state)) #b1))");
        let mut direct: Vec<(&str, bool)> = wrappers
            .iter()
            .filter(|(_, (_, body))| *body == whole || *body == bit)
            .map(|(name, (boolean, _))| (*name, *boolean))
            .collect();
        direct.sort();
        for (name, _) in &direct {
            model.aliases.push(((*name).to_owned(), index));
        }
        let net = if let Some((name, boolean)) = direct.first() {
            Some(Net {
                name: (*name).to_owned(),
                width,
                boolean: *boolean,
                slice: None,
            })
        } else {
            origin.and_then(|(name, hi, lo)| {
                let (boolean, body) = wrappers.get(name)?;
                let part = format!("(|{top}#{index}| state)");
                (!boolean && hi >= lo && hi - lo + 1 == width && body.contains(&part)).then(|| {
                    Net {
                        name: name.to_owned(),
                        width,
                        boolean: false,
                        slice: Some((hi, lo)),
                    }
                })
            })
        };
        if let Some(net) = net {
            model.fields.insert(index, net);
        }
    }
    Ok(model)
}

fn term(net: &Net, value: &Value, earlier: bool) -> Result<String, String> {
    let whole = format!("[{}{}]", if earlier { "-1:" } else { "" }, net.name);
    let at = match net.slice {
        Some((hi, lo)) => format!("((_ extract {hi} {lo}) {whole})"),
        None => whole,
    };
    let bit = |on: bool| {
        Ok(match (net.boolean, on) {
            (true, true) => at.clone(),
            (true, false) => format!("(not {at})"),
            (false, on) => format!("(= {at} #b{})", u8::from(on)),
        })
    };
    let mismatch = || {
        Err(format!(
            "`{}` is {} bits in the model, which differs from the counterexample",
            net.name, net.width
        ))
    };
    match value {
        Value::Bool(on) if net.width == 1 => bit(*on),
        Value::Bits { literal, width: 1 } if net.width == 1 => {
            bit(literal == "(_ bv1 1)" || literal == "#x1")
        }
        Value::Bits { literal, width } if *width == net.width && !net.boolean => {
            Ok(format!("(= {at} {literal})"))
        }
        _ => mismatch(),
    }
}

/// The conjunction that the final state, or final pair of states, must satisfy.
/// One state field of the model at an absolute cycle, addressed by its index.
/// This needs no net name, so it also reaches state that Yosys adds itself.
fn field_at(model: &Model, field: u32, value: &Value, cycle: u32) -> Result<String, String> {
    let (width, boolean) = *model
        .sorts
        .get(&field)
        .filter(|(width, _)| *width > 0)
        .ok_or(format!("the model declares no state field v{field}"))?;
    let at = format!("(|{}#{field}| s{cycle})", model.top);
    let bit = |on: bool| match (boolean, on) {
        (true, true) => at.clone(),
        (true, false) => format!("(not {at})"),
        (false, on) => format!("(= {at} #b{})", u8::from(on)),
    };
    match value {
        Value::Bool(on) if width == 1 => Ok(bit(*on)),
        Value::Bits { literal, width: 1 } if width == 1 => {
            Ok(bit(literal == "(_ bv1 1)" || literal == "#x1"))
        }
        Value::Bits {
            literal,
            width: have,
        } if *have == width && !boolean => Ok(format!("(= {at} {literal})")),
        _ => Err(format!(
            "state field v{field} is {width} bits in the model, which differs from the counterexample"
        )),
    }
}

fn cube(model: &Model, assigns: &[Assign], ordered: bool) -> Result<String, String> {
    if assigns.iter().any(|a| a.back > 1) {
        return Err("the counterexample spans more than two states".to_owned());
    }
    let pair = assigns.iter().any(|a| a.back == 1);
    if pair && !ordered {
        return Err(
            "the counterexample spans two states whose order the theorem does not fix".to_owned(),
        );
    }
    let mut terms = Vec::new();
    for a in assigns {
        let net = model.fields.get(&a.field).ok_or(format!(
            "state field v{} is internal to the Yosys model and has no public net",
            a.field
        ))?;
        terms.push(term(net, &a.value, a.back == 1)?);
    }
    Ok(format!("(and true {})", terms.join(" ")))
}

fn level(model: &Model, reset: &Reset) -> Result<(String, String), String> {
    let mangle = |n: &str| -> String {
        n.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    let mut indices: Vec<u32> = model
        .aliases
        .iter()
        .filter(|(name, _)| *name == reset.name || mangle(name) == reset.name)
        .map(|(_, index)| *index)
        .collect();
    indices.sort();
    indices.dedup();
    let [index] = indices[..] else {
        return Err(format!(
            "reset `{}` is not one input of the model",
            reset.name
        ));
    };
    let net = &model.fields[&index];
    if net.width != 1 {
        return Err(format!("reset `{}` is not one bit", reset.name));
    }
    let on = term(net, &Value::Bool(reset.high), false)?;
    let off = term(net, &Value::Bool(!reset.high), false)?;
    Ok((on, off))
}

/// Start a tool in its own process group, so that `stop` also ends what it spawns.
fn spawn(command: &mut Command) -> std::io::Result<std::process::Child> {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    command.spawn()
}

fn stop(child: &mut std::process::Child) {
    #[cfg(unix)]
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

enum Bmc {
    Hit(u32),
    Clean,
}

fn bmc(dir: &Path, model: &str, stem: &str, script: &str, depth: u32) -> Result<Bmc, String> {
    let smtc = dir.join(format!("{stem}.smtc"));
    let log = dir.join(format!("{stem}.log"));
    fs::write(&smtc, script).map_err(|e| e.to_string())?;
    let sink = fs::File::create(&log).map_err(|e| e.to_string())?;
    let errors = sink.try_clone().map_err(|e| e.to_string())?;
    let mut command = Command::new("yosys-smtbmc");
    command
        .args(["-s", "z3", "--noinit", "--noprogress", "-t"])
        .arg(depth.to_string())
        .arg("--smtc")
        .arg(format!("{stem}.smtc"))
        .arg("--dump-vcd")
        .arg(dir.join(format!("{stem}.vcd")))
        .arg(model)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(sink)
        .stderr(errors);
    let mut child = spawn(&mut command).map_err(|e| format!("cannot run yosys-smtbmc ({e})"))?;
    let deadline = Instant::now() + TIMEOUT;
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if Instant::now() > deadline {
            stop(&mut child);
            return Err(format!("the search exceeded {} seconds", TIMEOUT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let text = fs::read_to_string(&log).map_err(|e| e.to_string())?;
    if text.contains("Status: PASSED") {
        return Ok(Bmc::Clean);
    }
    // Only the state assertion written above may count as a hit.
    let ours = format!("Assert {stem}.smtc:");
    if !text.contains("Status: FAILED") || !text.contains("BMC failed!") || !text.contains(&ours) {
        let tail: Vec<&str> = text.lines().rev().take(3).collect();
        return Err(format!(
            "yosys-smtbmc gave no verdict: {}",
            tail.into_iter().rev().collect::<Vec<_>>().join(" | ")
        ));
    }
    let step = text
        .lines()
        .take_while(|l| !l.contains("BMC failed!"))
        .filter_map(|l| {
            l.split("Checking assertions in step ")
                .nth(1)?
                .trim_end_matches('.')
                .parse()
                .ok()
        })
        .last()
        .ok_or("yosys-smtbmc reported no step")?;
    Ok(Bmc::Hit(step))
}

/// Whether some run within the configured depth plus `extra` steps breaks an
/// assertion of the constraint `script`. The last searched step is passed to
/// `script`, so that it can constrain that step alone. No waveform is kept.
pub(crate) fn reached(
    dir: &Path,
    model: &str,
    stem: &str,
    script: impl Fn(u32) -> String,
    extra: u32,
    plan: &Plan,
) -> Option<Result<bool, String>> {
    if plan.depth == 0 {
        return None;
    }
    let depth = plan.depth + extra;
    Some(bmc(dir, model, stem, &script(depth - 1), depth).map(|found| matches!(found, Bmc::Hit(_))))
}

/// Result of a bounded search for a run that breaks an assertion.
pub(crate) enum Found {
    /// The step of the first violation, its waveform and the constraint line that failed.
    Hit {
        cycle: u32,
        vcd: PathBuf,
        line: Option<usize>,
    },
    Clean(u32),
}

/// Search `model` for a run that violates an assertion of the constraint
/// `script`, `extra` steps beyond the configured depth. Returns `None` when
/// the search is disabled.
pub(crate) fn violation(
    dir: &Path,
    model: &str,
    stem: &str,
    script: &str,
    extra: u32,
    plan: &Plan,
) -> Option<Result<Found, String>> {
    if plan.depth == 0 {
        return None;
    }
    let depth = plan.depth + extra;
    Some(
        bmc(dir, model, stem, script, depth).map(|found| match found {
            Bmc::Clean => Found::Clean(plan.depth),
            Bmc::Hit(cycle) => {
                let log = fs::read_to_string(dir.join(format!("{stem}.log"))).unwrap_or_default();
                let mark = format!("{stem}.smtc:");
                let line = log
                    .lines()
                    .filter(|l| l.contains("Assert ") && l.contains(" failed"))
                    .find_map(|l| {
                        let rest = l.split(&mark).nth(1)?;
                        let digits: String =
                            rest.chars().take_while(char::is_ascii_digit).collect();
                        digits.parse().ok()
                    });
                let vcd = dir.join(format!("{stem}.vcd"));
                // A temporary proof directory disappears with the failed command.
                let vcd = if plan.keep {
                    vcd
                } else {
                    tempfile::Builder::new()
                        .prefix("arch-trace-")
                        .tempdir()
                        .ok()
                        .map(|d| d.keep().join(format!("{stem}.vcd")))
                        .filter(|saved| fs::copy(&vcd, saved).is_ok())
                        .unwrap_or(vcd)
                };
                Found::Hit { cycle, vcd, line }
            }
        }),
    )
}

/// Search for the counterexample of one failed obligation.
fn search(
    dir: &Path,
    site: &Site,
    assigns: &[Assign],
    depth: u32,
    stem: &str,
) -> Result<Verdict, String> {
    let smt = fs::read_to_string(dir.join(&site.model))
        .map_err(|e| format!("cannot read {} ({e})", site.model))?;
    if smt.contains("; yosys-smt2-memory ") || smt.contains("(Array ") {
        return Err("the model holds a memory, which the search does not constrain".to_owned());
    }
    let nets = nets(&smt)?;
    let goal = cube(&nets, assigns, site.ordered)?;
    let (on, off) = level(&nets, site.reset.as_ref().map_err(Clone::clone)?)?;
    let run = format!("initial\nassume {on}\nalways 1\nassume {off}\n");
    let script = format!("{run}always 1\nassert (not {goal})\n");
    if let Bmc::Hit(cycle) = bmc(dir, &site.model, stem, &script, depth)? {
        return Ok(Verdict::Reached {
            cycle,
            vcd: dir.join(format!("{stem}.vcd")),
        });
    }
    // Registers are arbitrary in cycle 0, before reset has taken effect.
    if !assigns.iter().any(|a| a.back == 1) {
        let script = format!("initial\nassume {on}\ninitial\nassert (not {goal})\n");
        if let Bmc::Hit(_) = bmc(dir, &site.model, &format!("{stem}.poweron"), &script, 1)? {
            return Ok(Verdict::PowerOn);
        }
    }
    Ok(Verdict::NotReached(depth))
}

/// The run of a waveform as text, when both it and the model can be read.
fn printed(dir: &Path, site: &Site, vcd: &Path, assigns: &[Assign], cycle: u32) -> Option<String> {
    let smt = fs::read_to_string(dir.join(&site.model)).ok()?;
    let model = nets(&smt).ok()?;
    table::table(&fs::read_to_string(vcd).ok()?, &smt, &model, assigns, cycle)
}

fn describe(label: &str, verdict: &Verdict) -> String {
    match verdict {
        Verdict::Reached { cycle, vcd } => format!(
            "TRACE {label}: the counterexample state is reached {cycle} cycles after reset, \
             waveform {}\n  The run asserts reset in cycle 0 and leaves every other input free. \
             It ends in a state that agrees with every signal Lean reported.\n  \
             Check the run against any interface assumption the proof makes beyond reset.",
            vcd.display()
        ),
        Verdict::PowerOn => format!(
            "TRACE {label}: the counterexample state matches only cycle 0, where registers hold \
             arbitrary power-on values. No state after reset matched within the search depth."
        ),
        Verdict::NotReached(depth) => format!(
            "TRACE {label}: the counterexample state is not reached within {depth} cycles after \
             reset.\n  This is inconclusive. The state may be unreachable, which points at a \
             missing invariant, or lie deeper, and other counterexamples may exist."
        ),
        Verdict::NotRun(reason) => format!("TRACE {label}: no search, {reason}."),
        Verdict::Violated { cycle, vcd } => format!(
            "TRACE {label}: the obligation fails {cycle} cycle{} after reset, {}\n  Lean checked \
             the obligation at the end of every run of that length, with reset asserted in \
             cycle 0 and every other input free.\n  \
             Check the run against any interface assumption the proof makes beyond reset.",
            if *cycle == 1 { "" } else { "s" },
            match vcd {
                Ok(path) => format!("waveform {}", path.display()),
                Err(reason) => format!("no waveform ({reason})"),
            }
        ),
        Verdict::PowerStep { cycle, vcd } => format!(
            "TRACE {label}: the obligation fails {} a power-up state, waveform {}\n  This model \
             has no reset input, and the theorem assumes nothing of its state{}. Cycle 0 is \
             the state Lean reported, which the model can power up in.\n  \
             Check the run against any interface assumption the proof makes.",
            if *cycle == 0 { "in" } else { "one step after" },
            vcd.display(),
            if *cycle == 0 { "" } else { " before the step" },
        ),
        Verdict::Holds(depth) => format!(
            "TRACE {label}: the obligation holds at every cycle from 1 to {depth} after reset.\n  \
             The state Lean reported is therefore not reached within that depth. This points \
             at a missing invariant, or at a failure deeper than the search."
        ),
    }
}

/// The text that follows a verdict with a run. A run that prints exactly as an
/// earlier one is not printed again; the earlier theorem is named instead.
fn shown(runs: &mut Vec<(String, String)>, label: &str, run: String) -> String {
    if let Some((first, _)) = runs.iter().find(|(_, earlier)| *earlier == run) {
        return format!("\n  The run up to that cycle is the one printed above for {first}.");
    }
    let text = format!("\n  The run up to that cycle, one column per cycle, inputs first:\n{run}");
    runs.push((label.to_owned(), run));
    text
}

/// Report on each counterexample in a failed Lean run. Returns the lines printed.
pub fn report(project: &Path, proof: &Path, log: &str, plan: &Plan) -> Vec<String> {
    let mut lines = Vec::new();
    if plan.depth == 0 {
        return lines;
    }
    let found = failures(log);
    let (Some(dir), Ok(lean)) = (proof.parent(), fs::read_to_string(proof)) else {
        return lines;
    };
    let source: Vec<&str> = lean.lines().collect();
    let places: Vec<Result<Site, String>> = found
        .iter()
        .take(LIMIT)
        .map(|f| site(&lean, f.line))
        .collect();
    // Restate every failed step obligation over runs from reset, in one Lean run.
    let targets: Vec<Option<bounded::Target>> = found
        .iter()
        .zip(&places)
        .map(|(f, place)| {
            // Lean would abstract the same terms again over a run.
            let usable = place.is_ok() && !f.spurious;
            usable
                .then(|| bounded::target(&source, f.line).ok())
                .flatten()
        })
        .collect();
    // Several counterexamples in one theorem are one obligation.
    let repeat: Vec<bool> = (0..targets.len())
        .map(|i| targets[i].is_some() && targets[..i].contains(&targets[i]))
        .collect();
    let asked: Vec<(usize, &bounded::Target, &Reset)> = targets
        .iter()
        .enumerate()
        .filter(|(i, _)| !repeat[*i])
        .filter_map(|(i, t)| {
            Some((
                i,
                t.as_ref()?,
                places[i].as_ref().ok()?.reset.as_ref().ok()?,
            ))
        })
        .collect();
    let mut decided: HashMap<usize, bounded::Outcome> = HashMap::new();
    if !asked.is_empty() {
        let pairs: Vec<(&bounded::Target, &Reset)> = asked.iter().map(|a| (a.1, a.2)).collect();
        let outcomes = bounded::check(project, dir, &lean, &pairs, plan.depth);
        for ((i, _, _), outcome) in asked.iter().zip(outcomes) {
            if let Ok(outcome) = outcome {
                decided.insert(*i, outcome);
            }
        }
    }
    let mut keep: Option<PathBuf> = None;
    let mut runs: Vec<(String, String)> = Vec::new();
    for (i, failure) in found.iter().enumerate() {
        let place = match places.get(i) {
            Some(p) => p,
            None => &site(&lean, failure.line),
        };
        let label = match place {
            Ok(s) => s.theorem.clone(),
            Err(_) => format!("line {}", failure.line),
        };
        if i >= LIMIT {
            lines.push(format!(
                "TRACE: {} further counterexamples were not searched.",
                found.len() - LIMIT
            ));
            break;
        }
        if repeat.get(i) == Some(&true) {
            continue;
        }
        let stem = format!("trace{i}");
        let mut named: Vec<Assign> = Vec::new();
        let verdict = match (decided.remove(&i), place, &failure.cube) {
            (Some(bounded::Outcome::Holds(depth)), _, _) => Verdict::Holds(depth),
            (Some(bounded::Outcome::Violated { cycle, assigns }), Ok(s), _) => {
                let vcd = bounded::replay(dir, s, &assigns, cycle, &stem);
                named = assigns;
                Verdict::Violated { cycle, vcd }
            }
            (
                None,
                Ok(
                    s @ Site {
                        free: Some(states), ..
                    },
                ),
                _,
            ) if !failure.spurious
                && !failure.state.is_empty()
                && failure.free.iter().all(|(name, _)| variable(name))
                && resetless(dir, s) =>
            {
                match bounded::power_step(dir, s, &failure.state, *states, &stem) {
                    Ok((cycle, vcd)) => {
                        named.clone_from(&failure.state);
                        Verdict::PowerStep { cycle, vcd }
                    }
                    Err(reason) => Verdict::NotRun(reason),
                }
            }
            (_, Err(e), _) | (_, _, Err(e)) => Verdict::NotRun(e.clone()),
            (_, Ok(s), Ok(c)) => {
                named.clone_from(c);
                search(dir, s, c, plan.depth, &stem).unwrap_or_else(Verdict::NotRun)
            }
        };
        // Read the run before the waveform moves.
        let run = match (&verdict, place) {
            (
                Verdict::Reached { vcd, cycle }
                | Verdict::PowerStep { vcd, cycle }
                | Verdict::Violated {
                    vcd: Ok(vcd),
                    cycle,
                },
                Ok(s),
            ) => printed(dir, s, vcd, &named, *cycle),
            _ => None,
        };
        // A temporary proof directory disappears with the failed command.
        let mut save = |vcd: PathBuf| {
            if plan.keep {
                return vcd;
            }
            let saved = keep
                .get_or_insert_with(|| {
                    tempfile::Builder::new()
                        .prefix("arch-trace-")
                        .tempdir()
                        .map(|d| d.keep())
                        .unwrap_or_else(|_| dir.to_owned())
                })
                .join(format!("{stem}.vcd"));
            if fs::copy(&vcd, &saved).is_ok() {
                saved
            } else {
                vcd
            }
        };
        let verdict = match verdict {
            Verdict::Reached { cycle, vcd } => Verdict::Reached {
                cycle,
                vcd: save(vcd),
            },
            Verdict::Violated { cycle, vcd } => Verdict::Violated {
                cycle,
                vcd: vcd.map(&mut save),
            },
            Verdict::PowerStep { cycle, vcd } => Verdict::PowerStep {
                cycle,
                vcd: save(vcd),
            },
            v => v,
        };
        let mut text = describe(&label, &verdict);
        if let Some(run) = run {
            text += &shown(&mut runs, &label, run);
            if matches!(verdict, Verdict::PowerStep { .. }) && !failure.free.is_empty() {
                let free: Vec<String> = failure
                    .free
                    .iter()
                    .map(|(name, value)| format!("{name} = {value}"))
                    .collect();
                text += &format!("\n  Other variables: {}", free.join(", "));
            }
        } else if let (Ok(s), false) = (place, failure.spurious) {
            // With no run to print, name the state Lean reported.
            let state = fs::read_to_string(dir.join(&s.model)).ok().and_then(|smt| {
                let model = nets(&smt).ok()?;
                table::state(&smt, &model, &failure.state, s.ordered, &failure.free)
            });
            if let Some(state) = state {
                text += &format!("\n  The state Lean reported, by signal name:\n{state}");
            }
        }
        lines.push(text);
    }
    for line in &lines {
        println!("{line}");
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bare_step_theorem_is_unguarded() {
        let bare = "theorem ram_step (s t : State) (a : Addr) (step : s_t s t) :\n    \
                    reply t = (bif readEn s then word s a else reply s) := by\n";
        assert_eq!(unguarded(bare), Some(2));
        let one = "theorem pins (s : State) :\n    n_a s = n_b s := by\n";
        assert_eq!(unguarded(one), Some(1));
        assert!(variable("a") && variable("valid") && !variable("v3✝") && !variable("v12"));
        for guarded in [
            "theorem a (s t : State) (step : s_t s t) (inv : Inv s) : Inv t := by\n",
            "theorem b (s t : State) (step : s_t t s) : n_a t = n_b t := by\n",
            "theorem c (s : State) (h : n_a s = true) : n_b s = true := by\n",
            "theorem d {m : Nat → State} (a : Addr) : True := by\n",
            "theorem e (r : Run z) : True := by\n",
            "theorem f (s t : State) (step : s_t s t) : valid s = true → valid t = true := by\n",
        ] {
            assert_eq!(unguarded(guarded), None, "{guarded}");
        }
    }

    #[test]
    fn equal_runs_print_once() {
        let mut runs = Vec::new();
        let first = shown(&mut runs, "Top.a", "cycle 0 1\n".into());
        assert!(first.ends_with("inputs first:\ncycle 0 1\n"), "{first}");
        let again = shown(&mut runs, "Top.b", "cycle 0 1\n".into());
        assert_eq!(
            again,
            "\n  The run up to that cycle is the one printed above for Top.a."
        );
        let other = shown(&mut runs, "Top.c", "cycle 0 1 2\n".into());
        assert!(other.ends_with("cycle 0 1 2\n"), "{other}");
        assert_eq!(runs.len(), 2);
    }

    // Two combinational models whose fields are numbered differently. Lean
    // marks gold's field only where gate has one of the same index.
    #[test]
    fn counterexample_fields_map_to_each_model() {
        let model = |top: &str, fields: &[(u32, &str, u32)]| {
            let mut smt = format!("; yosys-smt2-module {top}\n");
            for (i, name, width) in fields {
                smt += &format!(
                    "(declare-fun |{top}#{i}| (|{top}_s|) (_ BitVec {width})) ; \\{name}\n\
                     (define-fun |{top}_n {name}| ((state |{top}_s|)) (_ BitVec {width}) (|{top}#{i}| state))\n"
                );
            }
            smt
        };
        let gold = model("G", &[(0, "a", 4), (3, "wide", 70)]);
        let gate = model("H", &[(0, "b", 4), (1, "a", 4)]);
        let log = "\
/tmp/p/Generate.lean:9:2: error: The prover found a counterexample, consider the following assignment:
v0✝¹ = 9#4
v0✝ = 3#4
v3✝ = 590295810358705651713#70
v1✝ = 0xc#4
done
/tmp/p/Generate.lean:20:2: error: The prover found a counterexample, consider the following assignment:
x✝ = 1#4
";
        let found = counterexample_nets(log, &gold, &gate);
        assert_eq!(found.len(), 2);
        let value = |name: &str| -> Vec<u32> {
            found[0]
                .as_ref()
                .unwrap()
                .iter()
                .filter(|n| n.0 == name && n.2)
                .map(|n| n.1)
                .collect()
        };
        // 9 for gold a and 12 for gate a, 3 for gate b, 2^69 + 1 for gold wide.
        assert_eq!(found[0].as_ref().unwrap().len(), 4 + 4 + 70 + 4);
        assert_eq!(value("a"), [0, 3, 2, 3]);
        assert_eq!(value("b"), [0, 1]);
        assert_eq!(value("wide"), [0, 69]);
        assert!(found[1].is_err());
    }

    const LOG: &str = "\
/tmp/p/Equiv.lean:12:2: error: The prover found a counterexample, consider the following assignment:
v0✝ = 2#2
v2✝ = true
v18✝¹ = 0#1
'A.b' depends on axioms: [propext]
/tmp/p/Equiv.lean:20:4: error: The prover found a counterexample, consider the following assignment:
w = 0#16
v1✝ = 0xff#8
/tmp/p/Equiv.lean:30:4: error: unsolved goals
";

    #[test]
    fn reads_counterexamples() {
        let found = failures(LOG);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].line, 12);
        let bits = |n: u32, w| Value::Bits {
            literal: format!("(_ bv{n} {w})"),
            width: w,
        };
        assert_eq!(
            found[0].cube.as_ref().unwrap(),
            &vec![
                Assign {
                    field: 0,
                    back: 0,
                    value: bits(2, 2)
                },
                Assign {
                    field: 2,
                    back: 0,
                    value: Value::Bool(true)
                },
                Assign {
                    field: 18,
                    back: 1,
                    value: bits(0, 1)
                },
            ]
        );
        // One unmapped variable rejects the whole counterexample.
        assert!(found[1].cube.as_ref().unwrap_err().contains("`w`"));
        assert_eq!(
            value("0xff#8"),
            Some(Value::Bits {
                literal: "#xff".into(),
                width: 8
            })
        );
        assert_eq!(value("0x1#3"), None);
    }

    const LEAN: &str = "\
namespace Gold
#yosys_import \"gold.smt2\"
def reset (s : State) := !n_rst_n s
structure Run (x : Nat → State) : Prop where
  start : reset (x 0) = true
  active : ∀ k, reset (x (k+1)) = false
  step : ∀ k, s_t (x k) (x (k+1)) = true

theorem move (s t : State) (step : s_t s t) : True := by
  cases s
  cases t
  bv_decide
end Gold
namespace Top
#yosys_import \"top.smt2\"
structure Run (z : Nat → State) : Prop where
  start : n_rst (z 0) = true
  active : ∀ k, n_rst (z (k+1)) = false
  step : ∀ k, s_t (z k) (z (k+1))
  legal : ∀ k, n_ok (z k) = true

theorem pins (s : State) : True := by
  bv_decide
end Top
namespace Both
theorem same : True := by
  bv_decide
end Both
";

    #[test]
    fn locates_model_and_convention() {
        let s = site(LEAN, 12).unwrap();
        assert_eq!(s.theorem, "Gold.move");
        assert_eq!(s.model, "gold.smt2");
        assert_eq!(
            s.reset,
            Ok(Reset {
                name: "rst_n".into(),
                high: false
            })
        );
        assert!(s.ordered);
        // An environment premise on the run is not reproduced by a free search.
        // The theorem and model are still known, so its state can be named.
        let premised = site(LEAN, 23).unwrap();
        assert_eq!(premised.theorem, "Top.pins");
        assert!(premised
            .reset
            .unwrap_err()
            .contains("beyond reset and step"));
        assert!(site(LEAN, 27)
            .unwrap_err()
            .contains("one imported RTL model"));
    }

    const SMT: &str = "\
; yosys-smt2-module M
(declare-fun |M#0| (|M_s|) (_ BitVec 1)) ; \\req [1]
(declare-fun |M#1| (|M_s|) (_ BitVec 1)) ; \\req [0]
(declare-fun |M#2| (|M_s|) (_ BitVec 1)) ; \\rst
(declare-fun |M#3| (|M_s|) (_ BitVec 8)) ; $anonymous
(define-fun |M_n req| ((state |M_s|)) (_ BitVec 2) (concat (|M#0| state) (|M#1| state)))
(define-fun |M_n rst| ((state |M_s|)) Bool (= ((_ extract 0 0) (|M#2| state)) #b1))
(define-fun |M_n u.rst| ((state |M_s|)) Bool (= ((_ extract 0 0) (|M#2| state)) #b1))
";

    #[test]
    fn maps_split_and_aliased_fields() {
        let model = nets(SMT).unwrap();
        let one = Value::Bits {
            literal: "(_ bv1 1)".into(),
            width: 1,
        };
        assert_eq!(
            term(&model.fields[&0], &one, true).unwrap(),
            "(= ((_ extract 1 1) [-1:req]) #b1)"
        );
        // Either name of the shared input selects the same field.
        for name in ["rst", "u_rst"] {
            let reset = Reset {
                name: name.into(),
                high: false,
            };
            let (on, off) = level(&model, &reset).unwrap();
            assert!(
                on.starts_with("(not [") && off.starts_with('['),
                "{on} {off}"
            );
        }
        // A field Yosys added itself is still addressable by index at a given cycle.
        let byte = Value::Bits {
            literal: "#x0f".into(),
            width: 8,
        };
        assert_eq!(
            field_at(&model, 3, &byte, 2).unwrap(),
            "(= (|M#3| s2) #x0f)"
        );
        assert_eq!(
            field_at(&model, 2, &Value::Bool(false), 0).unwrap(),
            "(= (|M#2| s0) #b0)"
        );
        assert!(field_at(&model, 3, &one, 2).is_err() && field_at(&model, 9, &one, 2).is_err());
        // A field without a public name is never guessed at.
        assert!(!model.fields.contains_key(&3));
        assert!(cube(
            &model,
            &[Assign {
                field: 3,
                back: 0,
                value: one
            }],
            true
        )
        .is_err());
    }

    fn tools() -> bool {
        ["yosys", "yosys-smtbmc", "z3"].iter().all(|t| {
            Command::new(t)
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok()
        })
    }

    /// Counts 0, 1, 2 and wraps, so 3 exists only as a power-on value.
    const COUNTER: &str = "\
module C(input clk, input rst, input en, output reg [1:0] n);
  always @(posedge clk)
    if (rst) n <= 2'd0;
    else if (en) n <= (n == 2'd2) ? 2'd0 : n + 2'd1;
endmodule
";

    #[test]
    fn searches_from_reset() {
        if !tools() {
            eprintln!("skipping: yosys, yosys-smtbmc and z3 are required");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::write(dir.join("c.sv"), COUNTER).unwrap();
        fs::write(
            dir.join("c.ys"),
            "read_verilog -sv c.sv\nprep -top C\nasync2sync\nopt -keepdc\ndffunmap\nwrite_smt2 -wires c.smt2\n",
        )
        .unwrap();
        assert!(Command::new("yosys")
            .args(["-qs", "c.ys"])
            .current_dir(dir)
            .status()
            .unwrap()
            .success());
        let model = nets(&fs::read_to_string(dir.join("c.smt2")).unwrap()).unwrap();
        let index = |name: &str| model.aliases.iter().find(|(n, _)| n == name).unwrap().1;
        let (n, rst, en) = (index("n"), index("rst"), index("en"));
        assert!(model.fields[&rst].boolean && model.fields[&n].width == 2);
        let site = Site {
            theorem: "C.t".into(),
            model: "c.smt2".into(),
            reset: Ok(Reset {
                name: "rst".into(),
                high: true,
            }),
            ordered: true,
            free: None,
        };
        let count = |value: u32, earlier: bool| Assign {
            field: n,
            back: u32::from(earlier),
            value: Value::Bits {
                literal: format!("(_ bv{value} 2)"),
                width: 2,
            },
        };
        let flag = |field, on, earlier: bool| Assign {
            field,
            back: u32::from(earlier),
            value: Value::Bool(on),
        };
        let run = |cube: &[Assign], stem: &str| search(dir, &site, cube, 12, stem).unwrap();

        // Cycle 0 resets, cycle 1 holds 0, then two enabled steps.
        let Verdict::Reached { cycle, vcd } = run(&[count(2, false)], "a") else {
            panic!("2 is reachable");
        };
        assert_eq!(cycle, 3);
        assert!(fs::read_to_string(vcd).unwrap().contains("$enddefinitions"));
        // The value 3 is never produced after reset.
        assert_eq!(run(&[count(3, false)], "b"), Verdict::PowerOn);
        assert_eq!(
            run(&[count(3, false), flag(rst, false, false)], "c"),
            Verdict::NotReached(12)
        );
        // Two consecutive states: a real step, then one the design cannot take.
        assert!(matches!(
            run(
                &[count(1, true), flag(en, true, true), count(2, false)],
                "d"
            ),
            Verdict::Reached { cycle: 3, .. }
        ));
        assert_eq!(
            run(
                &[count(2, true), flag(en, true, true), count(3, false)],
                "e"
            ),
            Verdict::NotReached(12)
        );
        // A pair needs a known order, and an unknown field is never dropped.
        let unordered = Site {
            ordered: false,
            ..site
        };
        assert!(search(dir, &unordered, &[count(1, true)], 12, "f")
            .unwrap_err()
            .contains("order"));
        assert!(search(dir, &unordered, &[flag(999, true, false)], 12, "g")
            .unwrap_err()
            .contains("v999"));
    }
}
