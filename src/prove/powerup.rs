//! Bounded search for an output of a plain module that depends on power-up
//! state. Two copies of the flattened module receive equal inputs from
//! unconstrained register and memory contents. Reset holds for the first
//! edges and each compared output must then agree. This is a search, not a
//! proof: finding nothing only covers the searched depth.
use super::trace::{reached, violation, Found, Plan};
use super::Codegen;
use arch::ast::{Direction, Item, ModuleDecl, ResetLevel, SourceFile, TypeExpr};
use miette::{bail, miette, IntoDiagnostic, Result, WrapErr};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// Yosys has no bound on `memory_map` for a large memory.
const BUILD_SECONDS: u64 = 300;
/// One search per differing output, so a noisy module stays bounded.
const MOST_OUTPUTS: usize = 8;

/// Split `( ... )rest` at the parenthesis that closes the first one.
fn balanced(text: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    for (at, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some((&text[1..at], &text[at + 1..]));
                }
            }
            _ if depth == 0 => return None,
            _ => (),
        }
    }
    None
}

/// Rewrite a same-cycle implication as a plain expression. `None` for a
/// property that needs more than the current cycle.
fn implication(held: &str) -> Option<String> {
    if ["|=>", "##", "$past", "$rose", "$fell"]
        .iter()
        .any(|form| held.contains(form))
    {
        return None;
    }
    let Some(at) = held.find("|->") else {
        return Some(held.to_owned());
    };
    let (when, then) = (held[..at].trim(), held[at + 3..].trim());
    let level = |text: &str| {
        text.chars().try_fold(0i32, |depth, c| match c {
            '(' => Some(depth + 1),
            ')' if depth == 0 => None,
            ')' => Some(depth - 1),
            _ => Some(depth),
        })
    };
    // Only an implication outside every parenthesis splits the property.
    if level(when) != Some(0) || level(then) != Some(0) || then.contains("|->") {
        return None;
    }
    Some(format!("!({when}) || ({then})"))
}

/// Rewrite one emitted `assume property` into the immediate form that the
/// Yosys Verilog frontend reads, keeping its label as the cell name.
fn assumption(line: &str) -> Option<String> {
    let (label, rest) = line.trim().split_once(": assume property ")?;
    let (body, end) = balanced(rest)?;
    if end != ";" {
        return None;
    }
    let (_clock, rest) = balanced(body.strip_prefix('@')?)?;
    let rest = rest.trim_start();
    let (off, held) = match rest.strip_prefix("disable iff ") {
        Some(rest) => {
            let (off, held) = balanced(rest)?;
            (Some(off), held)
        }
        None => (None, rest),
    };
    let held = implication(held.trim())?;
    let statement = match off {
        Some(off) => format!("  always @* if (!({off})) {label}: assume ({held});\n"),
        None => format!("  always @* {label}: assume ({held});\n"),
    };
    Some(statement)
}

/// Drop the simulation-only regions of the emitted SystemVerilog, which Yosys
/// cannot parse. Ghost code stays, because assumptions read it, and so does
/// every input assumption.
///
/// Only the assumptions of `top` constrain the search. One inside an
/// instantiated module speaks about signals that the design around it drives,
/// so keeping it would assume part of the design correct. Those are returned
/// as `Module.label`.
fn synthesizable(rtl: &str, top: &str) -> Result<(String, Vec<String>)> {
    let mut text = String::new();
    let mut skipped = Vec::new();
    let mut module = "";
    let (mut hidden, mut ghost) = (false, false);
    for line in rtl.lines() {
        if let Some(rest) = line.strip_prefix("module ") {
            module = rest
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                .unwrap_or_default();
        }
        if line.contains("synopsys translate_off") {
            hidden = true;
        } else if line.contains("synopsys translate_on") {
            (hidden, ghost) = (false, false);
        } else if hidden && line.trim() == arch::ghost::REGION {
            ghost = true;
        } else if !hidden || ghost {
            text.push_str(line);
            text.push('\n');
        } else if line.contains("assume property") && module != top {
            let label = line.trim().split(':').next().unwrap_or_default();
            skipped.push(format!("{module}.{label}"));
        } else if line.contains("assume property") {
            let statement = assumption(line).ok_or_else(|| {
                miette!(
                    "--power-up cannot use this assumption: {}. It supports a \
                     same-cycle condition, with at most one `|->` outside \
                     parentheses. State a rule over several cycles with a \
                     register in a ghost block",
                    line.trim()
                )
            })?;
            text.push_str(&statement);
        }
    }
    Ok((text, skipped))
}

/// Run Yosys on `script`, giving up after `BUILD_SECONDS`.
fn build(dir: &Path, script: &str) -> Result<()> {
    let mut child = Command::new("yosys")
        .args(["-qs", script])
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::from(
            fs::File::create(dir.join(format!("{script}.err"))).into_diagnostic()?,
        ))
        .spawn()
        .into_diagnostic()
        .wrap_err("cannot run yosys")?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().into_diagnostic()? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(BUILD_SECONDS) {
            child.kill().ok();
            child.wait().ok();
            bail!(
                "yosys did not build the two-copy model within {BUILD_SECONDS} s. \
                 Large memories are not supported by --power-up"
            )
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if !status.success() {
        let log = fs::read_to_string(dir.join(format!("{script}.err"))).unwrap_or_default();
        let last = log.lines().rev().find(|l| !l.trim().is_empty());
        bail!(
            "yosys could not build the two-copy model{}",
            last.map(|l| format!(": {}", l.trim())).unwrap_or_default()
        )
    }
    Ok(())
}

/// One compared output and the signal that qualifies it.
struct Compared {
    port: String,
    /// Net of the first copy, its source name and whether the output counts
    /// while it is low.
    valid: Option<(String, String, bool)>,
}

impl Compared {
    fn name(&self) -> String {
        match &self.valid {
            None => self.port.clone(),
            Some((_, signal, low)) => format!(
                "{} while {signal} is {}",
                self.port,
                if *low { "low" } else { "high" }
            ),
        }
    }
}

/// Names and widths that the SMT model declares under one `kind`.
fn declared(model: &str, kind: &str) -> BTreeMap<String, u32> {
    let mark = format!("; yosys-smt2-{kind} ");
    model
        .lines()
        .filter_map(|l| l.strip_prefix(&mark))
        .filter_map(|l| {
            let (name, bits) = l.rsplit_once(' ')?;
            Some((name.to_owned(), bits.parse().ok()?))
        })
        .collect()
}

pub(super) struct Request<'a> {
    pub top: Option<&'a str>,
    pub cycles: u32,
    /// `PORT=SIGNAL` or `PORT=!SIGNAL` pairs from the command line.
    pub valid: &'a [String],
    pub out_dir: Option<PathBuf>,
    pub plan: &'a Plan,
}

fn select<'a>(ast: &'a SourceFile, top: Option<&str>) -> Result<&'a ModuleDecl> {
    let modules: Vec<&ModuleDecl> = ast
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Module(m) => Some(m),
            _ => None,
        })
        .collect();
    match (top, modules.as_slice()) {
        (Some(top), _) => modules
            .iter()
            .copied()
            .find(|m| m.name.name == top)
            .ok_or_else(|| miette!("no module {top} in input")),
        (None, [one]) => Ok(one),
        (None, []) => bail!("--power-up needs a module in the input"),
        (None, _) => bail!(
            "several modules in input, pass --top: {}",
            modules
                .iter()
                .map(|m| m.name.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

pub(super) fn run(ast: &SourceFile, codegen: &mut Codegen, request: Request) -> Result<()> {
    let Request {
        top,
        cycles,
        valid,
        out_dir,
        plan,
    } = request;
    if cycles == 0 {
        bail!("--reset-cycles must be at least 1")
    }
    let module = select(ast, top)?;
    let name = module.name.name.as_str();
    let pins = |wanted: fn(&TypeExpr) -> bool| -> Vec<&str> {
        module
            .ports
            .iter()
            .filter(|p| p.direction == Direction::In && wanted(&p.ty))
            .map(|p| p.name.name.as_str())
            .collect()
    };
    match pins(|t| matches!(t, TypeExpr::Clock(_))).as_slice() {
        [_] => (),
        [] => bail!("--power-up needs a clock input, {name} has none"),
        many => bail!(
            "--power-up supports one clock, {name} has {}",
            many.join(", ")
        ),
    }
    let reset = match pins(|t| matches!(t, TypeExpr::Reset(..))).as_slice() {
        [one] => *one,
        [] => bail!("--power-up needs a reset input, {name} has none"),
        many => bail!(
            "--power-up supports one reset, {name} has {}",
            many.join(", ")
        ),
    };
    // One rising-edge clock steps every register in the model.
    for item in &ast.items {
        let Item::Module(m) = item else { continue };
        if let Some(p) = m
            .ports
            .iter()
            .find(|p| p.direction == Direction::Out && matches!(p.ty, TypeExpr::Clock(_)))
        {
            bail!(
                "--power-up supports one clock, {} drives the clock {}",
                m.name.name,
                p.name.name
            )
        }
    }
    let low = module
        .ports
        .iter()
        .any(|p| p.name.name == reset && matches!(p.ty, TypeExpr::Reset(_, ResetLevel::Low)));

    // A registered output with a `guard` is only meaningful while it is set.
    let mut qualifiers: BTreeMap<&str, (&str, bool)> = module
        .ports
        .iter()
        .filter_map(|p| {
            let guard = p.reg_info.as_ref()?.guard.as_ref()?;
            Some((p.name.name.as_str(), (guard.name.as_str(), false)))
        })
        .collect();
    for pair in valid {
        let (port, signal) = pair
            .split_once('=')
            .ok_or_else(|| miette!("expected --valid PORT=SIGNAL, got {pair}"))?;
        let (signal, inverted) = match signal.strip_prefix('!') {
            Some(signal) => (signal, true),
            None => (signal, false),
        };
        qualifiers.insert(port, (signal, inverted));
    }

    let mut temp = None;
    let dir = match out_dir {
        Some(path) => {
            fs::create_dir(&path)
                .into_diagnostic()
                .wrap_err("expected a new output directory")?;
            path
        }
        None => temp
            .insert(tempfile::tempdir().into_diagnostic()?)
            .path()
            .to_owned(),
    };
    let dir = dir.canonicalize().into_diagnostic()?;

    let (rtl, skipped) = synthesizable(&codegen.generate_items(&ast.items), name)?;
    let stem = name.to_ascii_lowercase();
    fs::write(dir.join(format!("{stem}.sv")), rtl).into_diagnostic()?;
    // The assertions of the design itself are not this check. Assumptions stay.
    let script = format!(
        "read_verilog -formal -sv {stem}.sv
hierarchy -check -top {name}
proc
setattr -unset init w:*
copy {name} {name}__b
miter -equiv -make_outcmp {name} {name}__b {name}__pair
hierarchy -top {name}__pair
setattr -set keep 1 w:*
prep -flatten -top {name}__pair
chformal -assert -remove
check -assert
memory_map
async2sync
opt -keepdc
dffunmap
write_smt2 -wires {stem}_pair.smt2
"
    );
    let ys = format!("{stem}_pair.ys");
    fs::write(dir.join(&ys), script).into_diagnostic()?;
    build(&dir, &ys)?;

    let model = fs::read_to_string(dir.join(format!("{stem}_pair.smt2"))).into_diagnostic()?;
    let inputs = declared(&model, "input");
    let wires = declared(&model, "wire");
    if model
        .lines()
        .filter(|l| l.starts_with("; yosys-smt2-clock "))
        .any(|l| l.contains(" negedge"))
    {
        bail!(
            "--power-up models one rising-edge clock, \
             {name} has a register clocked on the falling edge"
        )
    }
    let pin = format!("in_{reset}");
    if !inputs.contains_key(&pin) {
        bail!("reset {reset} of {name} is missing from the Yosys model")
    }
    let mut compared = Vec::new();
    for port in declared(&model, "output").keys() {
        let Some(port) = port.strip_prefix("cmp_") else {
            continue;
        };
        let valid = match qualifiers.remove(port) {
            None => None,
            Some((signal, inverted)) => {
                let inner = format!("gold.{signal}");
                let outer = format!("in_{signal}");
                let (net, bits) = match (wires.get(&inner), inputs.get(&outer)) {
                    (Some(bits), _) => (inner, *bits),
                    (None, Some(bits)) => (outer, *bits),
                    (None, None) => bail!("no signal {signal} in {name} to qualify {port}"),
                };
                if bits != 1 {
                    bail!("signal {signal} qualifying {port} is {bits} bits wide, expected 1")
                }
                Some((net, signal.to_owned(), inverted))
            }
        };
        compared.push(Compared {
            port: port.to_owned(),
            valid,
        });
    }
    if let Some((port, _)) = qualifiers.first_key_value() {
        bail!("{port} is not an output of {name}")
    }
    if compared.is_empty() {
        bail!("{name} has no output to compare")
    }

    let label = format!("POWER-UP {name}");
    let (on, off) = if low {
        ("low", "high")
    } else {
        ("high", "low")
    };
    println!(
        "{label}: two copies receive the same inputs from different power-up states. \
         Reset {reset} is {on} in the first {cycles} cycle(s), counted from 0, and {off} afterwards."
    );
    let qualified: Vec<String> = compared
        .iter()
        .filter(|c| c.valid.is_some())
        .map(Compared::name)
        .collect();
    println!(
        "{label}: comparing {} output(s){}.",
        compared.len(),
        if qualified.is_empty() {
            ", each in every cycle".to_owned()
        } else {
            format!(", of which {}", qualified.join(", "))
        }
    );
    let mark = "; yosys-smt2-assume ";
    let assumed: BTreeSet<&str> = model
        .lines()
        .filter_map(|l| l.strip_prefix(mark)?.split_once(" gold."))
        .map(|(_, path)| path)
        .collect();
    if !assumed.is_empty() {
        println!(
            "{label}: assuming {}.",
            assumed.iter().copied().collect::<Vec<_>>().join(", ")
        );
    }
    if !skipped.is_empty() {
        println!(
            "{label}: not assuming {}. An assumption inside an instance is a duty of \
             the design around it.",
            skipped.join(", ")
        );
    }

    let (held, released) = if low {
        (format!("(not [{pin}])"), format!("[{pin}]"))
    } else {
        (format!("[{pin}]"), format!("(not [{pin}])"))
    };
    let head = format!(
        "state 0:{}\nassume {held}\nalways {cycles}\nassume {released}\n",
        cycles - 1
    );
    let first = head.lines().count() + 1;
    // A clean search means nothing if no run satisfies the assumptions or a
    // qualifier never holds. Ask for a run that reaches each.
    let smt = format!("{stem}_pair.smt2");
    let probe = |tag: String, script: &dyn Fn(u32) -> String| {
        reached(&dir, &smt, &format!("{stem}_{tag}"), script, cycles, plan)
            .ok_or_else(|| miette!("--power-up is a bounded search, drop --no-trace"))
    };
    if !assumed.is_empty() {
        let last = |step: u32| format!("{head}state {step}\nassert false\n");
        match probe("assumed".to_owned(), &last)? {
            Ok(true) => (),
            Ok(false) => bail!(
                "no run of {name} satisfies its assumptions for the searched depth, \
                 so nothing was compared"
            ),
            Err(reason) => bail!("{label}: cannot tell whether the assumptions can hold, {reason}"),
        }
    }
    let nets: BTreeSet<(&str, &str, bool)> = compared
        .iter()
        .filter_map(|c| c.valid.as_ref())
        .map(|(net, signal, low)| (net.as_str(), signal.as_str(), *low))
        .collect();
    for (i, (net, signal, inverted)) in nets.into_iter().enumerate() {
        let level = if inverted { "low" } else { "high" };
        let never = if inverted {
            format!("{head}assert [{net}]\n")
        } else {
            format!("{head}assert (not [{net}])\n")
        };
        match probe(format!("reach{i}"), &|_| never.clone())? {
            Ok(true) => (),
            Ok(false) => bail!(
                "{signal} is never {level} within the searched depth, \
                 so the outputs it qualifies were not compared"
            ),
            Err(reason) => bail!("{label}: cannot tell whether {signal} is ever {level}, {reason}"),
        }
    }
    let mut left: Vec<&Compared> = compared.iter().collect();
    let mut differing = 0usize;
    let depth = loop {
        let mut smtc = head.clone();
        for c in &left {
            let same = format!("[cmp_{}]", c.port);
            match &c.valid {
                None => smtc.push_str(&format!("assert {same}\n")),
                Some((net, _, false)) => {
                    smtc.push_str(&format!("assert (or (not [{net}]) {same})\n"))
                }
                Some((net, _, true)) => smtc.push_str(&format!("assert (or [{net}] {same})\n")),
            }
        }
        let found = violation(
            &dir,
            &smt,
            &format!("{stem}_powerup{differing}"),
            &smtc,
            cycles,
            plan,
        )
        .ok_or_else(|| miette!("--power-up is a bounded search, drop --no-trace"))?;
        let found = match found {
            Ok(found) => found,
            Err(reason) if differing == 0 => bail!("{label}: no search, {reason}"),
            // The differences already found stand. Only the rest is unknown.
            Err(reason) => {
                println!("{label}: the search for further outputs stopped, {reason}.");
                break None;
            }
        };
        match found {
            Found::Clean(depth) => break Some(depth),
            Found::Hit { cycle, vcd, line } => {
                differing += 1;
                let at = line
                    .and_then(|l| l.checked_sub(first))
                    .filter(|&i| i < left.len());
                println!(
                    "{label}: {} differs in cycle {cycle}, waveform {}",
                    at.map_or("a compared output".to_owned(), |i| left[i].name()),
                    vcd.display()
                );
                match at {
                    Some(i) if differing < MOST_OUTPUTS && left.len() > 1 => {
                        left.remove(i);
                    }
                    _ => break None,
                }
            }
        }
    };
    drop(temp);
    match (differing, depth) {
        (0, Some(depth)) => {
            println!(
                "{label}: no compared output differs within {depth} cycles after reset. \
                 This search is bounded. It is not a proof."
            );
            Ok(())
        }
        (_, Some(depth)) => bail!(
            "{differing} output(s) of {name} depend on power-up state; \
             no other differs within {depth} cycles after reset"
        ),
        (_, None) => bail!(
            "{differing} output(s) of {name} depend on power-up state; \
             the search stopped there"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn implication_becomes_a_same_cycle_condition() {
        assert_eq!(implication("!rd || seen").as_deref(), Some("!rd || seen"));
        assert_eq!(
            implication("rd && (a || b) |-> seen[0]").as_deref(),
            Some("!(rd && (a || b)) || (seen[0])")
        );
        // Anything that is not one implication over the current cycle.
        for held in [
            "rd |=> seen",
            "rd != $past(rd)",
            "$rose(rd) |-> seen",
            "$fell(rd) |-> seen",
            "##1 rd |-> seen",
            "(rd |-> seen) && en",
            "a |-> b |-> c",
        ] {
            assert_eq!(implication(held), None, "{held}");
        }
    }

    #[test]
    fn only_ghost_code_and_assumptions_survive_hidden_regions() {
        let rtl = format!(
            "module M;
  logic design;
  // synopsys translate_off
  {}
  logic seen;
  // synopsys translate_on
  // synopsys translate_off
  rule: assume property (@(posedge clk) disable iff (rst) rd |-> seen);
  check: assert property (@(posedge clk) design) else $fatal(1, \"x\");
  logic simulation_only;
  // synopsys translate_on
endmodule
",
            arch::ghost::REGION
        );
        assert_eq!(
            synthesizable(&rtl, "M").unwrap().0,
            "module M;
  logic design;
  logic seen;
  always @* if (!(rst)) rule: assume (!(rd) || (seen));
endmodule
"
        );
        // Seen from another top, `M` is an instance: its assumption is not used.
        let (inside, skipped) = synthesizable(&rtl, "Top").unwrap();
        assert!(!inside.contains("assume"), "{inside}");
        assert_eq!(skipped, ["M.rule"]);
        let refused = synthesizable(&rtl.replace("|->", "|=>"), "M").unwrap_err();
        assert!(
            refused.to_string().contains("cannot use this assumption"),
            "{refused}"
        );
    }
}
