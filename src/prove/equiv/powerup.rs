//! Prove that a controller top behaves the same from every power-up state.
//! Two copies of the flattened top receive equal inputs. A generated relation
//! between their registers must hold after reset, be preserved by every step
//! and imply equal outputs. Lean checks all three for arbitrary states.
use super::{literal, run_check_multi, Codegen, Direction, Item, MultiSource, TypeExpr};
use crate::prove::trace::{violation, Found, Plan};
use arch::ast::{ExprKind, ModuleBodyItem, ResetLevel};
use miette::{bail, miette, IntoDiagnostic, Result};
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

/// One generated Lean lemma and what its failure means.
pub(super) struct Lemma {
    pub name: String,
    pub lines: std::ops::RangeInclusive<usize>,
    pub meaning: String,
}

/// One compared output: `pin` must agree in both runs, always or only while
/// `valid` is high. The Lean statement and the search are generated from it.
struct Observable {
    pin: String,
    valid: Option<String>,
}

/// What the bounded search for an output difference needs about one top.
pub(super) struct Pair {
    ns: String,
    stem: String,
    name: String,
    /// Input pins with their widths. A width that is not a literal is `None`.
    inputs: Vec<(String, Option<u32>)>,
    observed: Vec<Observable>,
    /// `rst` holds the controller in reset while it is 0.
    low: bool,
}

fn quoted(net: &str) -> Result<String> {
    if net.contains(['»', '«']) || net.chars().any(char::is_whitespace) {
        bail!("unsupported net name {net}")
    }
    Ok(format!("«n_{net}»"))
}

/// Source names of the registers Yosys renames for an asynchronous reset.
/// `async2sync` moves the state to a fresh net and drives the named wire
/// from it through a reset mux. The names only label lemmas and reports.
fn sources(smt: &str) -> BTreeMap<&str, &str> {
    let mut ids = BTreeMap::new();
    let mut found: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for line in smt.lines() {
        let Some((body, note)) = line.rsplit_once(" ; ") else {
            continue;
        };
        if body.starts_with("(declare-fun |") && note.starts_with("$auto$async2sync") {
            if let Some(id) = body.split('|').nth(1) {
                ids.insert(id, note);
            }
            continue;
        }
        let Some(wire) = note.strip_prefix('\\') else {
            continue;
        };
        if !body.starts_with("(define-fun |") || !body.contains(" (ite ") {
            continue;
        }
        // One branch is the moved state, the other the constant reset value.
        let Some(tail) = body.strip_suffix("))") else {
            continue;
        };
        let words: Vec<&str> = tail.rsplitn(4, ' ').collect();
        let [c, b, a, _] = words.as_slice() else {
            continue;
        };
        let state = |x: &str, y: &str| {
            let id = x.strip_prefix("(|")?.strip_suffix('|')?;
            (y == "state)").then(|| ids.get(id).copied()).flatten()
        };
        let constant = |x: &str| x.starts_with("#b") || x.starts_with("#x");
        // `(ite c (|id| state) #b0))` or `(ite c #b0 (|id| state)))`.
        let net = match (state(a, b), constant(c), constant(a)) {
            (Some(net), true, _) => Some(net),
            (None, _, true) => state(b, c),
            _ => None,
        };
        if let Some(net) = net {
            found.entry(net).or_default().push(wire);
        }
    }
    found
        .into_iter()
        .filter_map(|(net, wires)| (wires.len() == 1).then(|| (net, wires[0])))
        .collect()
}

pub(super) fn verify(
    dir: &Path,
    file: &Path,
    parent: &Path,
    ns: &str,
    width: u32,
    cycles: u32,
    first_line: usize,
) -> Result<(String, Vec<Lemma>, Pair)> {
    let mut files = vec![file.to_owned()];
    if parent != file {
        files.push(parent.to_owned());
    }
    let ms = MultiSource::from_files(&files)?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    let [Item::Pipeline(p), item @ Item::Module(m)] = ast.items.as_slice() else {
        bail!("expected one ARCH controller module alongside the pipeline")
    };
    let name = &m.name.name;
    if !m.params.is_empty() {
        bail!("expected a concrete controller")
    }
    let mut instances = m.body.iter().filter_map(|b| match b {
        ModuleBodyItem::Inst(i) if i.module_name.name == p.name.name => Some(i),
        _ => None,
    });
    let (Some(inst), None) = (instances.next(), instances.next()) else {
        bail!("expected one direct pipeline instance in {name}")
    };
    // The first-stage kill is read at the instance pin of the flattened top.
    let first = p
        .stages
        .first()
        .ok_or_else(|| miette!("expected an ingress stage"))?;
    let mut flush = p
        .flush_directives
        .iter()
        .filter(|f| f.target_stage.name == first.name.name);
    let (Some(directive), None) = (flush.next(), flush.next()) else {
        bail!("expected a single ingress flush")
    };
    let ExprKind::Ident(kill) = &directive.condition.kind else {
        bail!("expected a direct ingress flush input")
    };

    // Any output that is not compared would be an unchecked observable.
    let mut inputs = Vec::new();
    let mut low = false;
    let mut needed = vec!["clk", "rst", "in_ready", "out_valid", "data_out"];
    for port in &m.ports {
        use Direction::{In, Out};
        let pin = port.name.name.as_str();
        match (pin, port.direction, &port.ty) {
            ("clk", In, TypeExpr::Clock(_)) | ("in_ready" | "out_valid", Out, TypeExpr::Bool) => (),
            ("rst", In, TypeExpr::Reset(_, level)) => low = *level == ResetLevel::Low,
            ("data_out", Out, TypeExpr::UInt(n)) if literal(n) == Some(width) => (),
            (_, In, TypeExpr::Bool | TypeExpr::Bit | TypeExpr::UInt(_))
                if !needed.contains(&pin) => {}
            _ => bail!("unexpected controller port {pin} in {name}"),
        }
        if port.direction == In {
            let bits = match &port.ty {
                TypeExpr::UInt(n) => literal(n),
                _ => Some(1),
            };
            inputs.push((pin, bits));
        }
        needed.retain(|&s| s != pin);
    }
    if !needed.is_empty() {
        bail!("missing controller ports: {needed:?}")
    }

    let stem = ns.to_ascii_lowercase();
    let top = format!("{stem}_top");
    let rtl = Codegen::new(&symbols, &ast, overloads)
        .with_suppress_auto_sva(true)
        .generate_items(std::slice::from_ref(item));
    fs::write(dir.join(format!("{top}.sv")), rtl).into_diagnostic()?;
    super::upstream::flatten(dir, &stem, name, &inst.name.name, &p.name.name)?;

    // `guard` is not emitted to SystemVerilog. Read it from the parent AST
    // and match the kept register name in the flattened model.
    let mut guards = BTreeMap::new();
    for b in &m.body {
        if let ModuleBodyItem::RegDecl(r) = b {
            if let Some(g) = &r.guard {
                guards.insert(r.name.name.as_str(), g.name.as_str());
            }
        }
    }
    let smt = fs::read_to_string(dir.join(format!("{top}.smt2"))).into_diagnostic()?;
    // (lemma suffix, relation as a function of the two state names, description)
    let mut regs: Vec<(String, Box<dyn Fn(&str, &str) -> String>, String)> = Vec::new();
    let sources = sources(&smt);
    for line in smt
        .lines()
        .filter_map(|l| l.strip_prefix("; yosys-smt2-register "))
    {
        let (net, _) = line
            .split_once(' ')
            .ok_or_else(|| miette!("invalid register metadata"))?;
        let reg = quoted(net)?;
        let clean = |s: &str| -> String {
            s.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect()
        };
        // Report an asynchronously reset register under its source name.
        let source = sources
            .get(net)
            .filter(|s| !regs.iter().any(|(l, ..)| *l == clean(s)));
        let label = clean(source.map_or(net, |s| s));
        if regs.iter().any(|(l, ..)| *l == label) {
            bail!("ambiguous register name {net} in {name}")
        }
        if let Some(source) = source {
            regs.push((
                label,
                Box::new(move |a, b| format!("({reg} {a} = {reg} {b})")),
                format!("asynchronously reset register {source} of {name}"),
            ));
            continue;
        }
        match guards.remove(net) {
            Some(g) => {
                let valid = quoted(g)?;
                regs.push((
                    label,
                    Box::new(move |a, b| {
                        format!(
                            "(({valid} {a} = true ∨ {valid} {b} = true) → {reg} {a} = {reg} {b})"
                        )
                    }),
                    format!("register {net} of {name}, compared while guard {g} is set"),
                ));
            }
            None => regs.push((
                label,
                Box::new(move |a, b| format!("({reg} {a} = {reg} {b})")),
                format!("register {net} of {name}"),
            )),
        }
    }
    if let Some((reg, _)) = guards.first_key_value() {
        bail!("guarded register {reg} of {name} is missing from the Yosys model")
    }

    let n = cycles as usize;
    let mut lemmas = Vec::new();
    let mut text = String::new();
    let mut emit = |text: &mut String, name: String, meaning: String, body: String| {
        lemmas.push(Lemma {
            name: format!("{ns}Power.{name}"),
            lines: first_line + text.lines().count() + 1
                ..=first_line + text.lines().count() + body.lines().count(),
            meaning,
        });
        text.push_str(&body);
    };
    let states = |v: &str| (0..=n).map(|i| format!("{v}{i}")).collect::<Vec<_>>();
    let mut binders = format!(
        "({} {} : State)",
        states("a").join(" "),
        states("b").join(" ")
    );
    let mut cases = String::new();
    // The level of `rst` that holds the controller in reset.
    let on = !low;
    for i in 0..n {
        write!(
            binders,
            "\n    (l{i} : s_t a{i} a{j}) (r{i} : s_t b{i} b{j}) (on{i} : n_rst a{i} = {on})",
            j = i + 1
        )
        .unwrap();
    }
    for i in 0..=n {
        write!(binders, " (d{i} : driven a{i} b{i})").unwrap();
        write!(cases, "  cases a{i}\n  cases b{i}\n").unwrap();
    }
    let tactic = format!("unfold_{stem}_power");
    let edges = if n == 1 {
        "1 reset edge".to_owned()
    } else {
        format!("{n} reset edges")
    };
    for (label, rel, what) in &regs {
        emit(
            &mut text,
            format!("settle_{label}"),
            format!("{what} can differ after {edges}"),
            format!(
                "theorem settle_{label} {binders} :\n    {} := by\n{cases}  {tactic}\n  bv_decide\n\n",
                rel(&format!("a{n}"), &format!("b{n}"))
            ),
        );
    }
    let all = |prefix: &str, args: &str| {
        regs.iter()
            .map(|(l, ..)| format!("{prefix}_{l} {args}"))
            .chain(["trivial".to_owned()])
            .collect::<Vec<_>>()
            .join(",\n    ")
    };
    let mut args = format!("{} {}", states("a").join(" "), states("b").join(" "));
    for i in 0..n {
        write!(args, " l{i} r{i} on{i}").unwrap();
    }
    for i in 0..=n {
        write!(args, " d{i}").unwrap();
    }
    writeln!(
        text,
        "theorem settle {binders} :\n    related a{n} b{n} := by\n  unfold related\n  exact ⟨{}⟩\n",
        all("settle", &args)
    )
    .unwrap();
    let step = "(a a' b b' : State) (l : s_t a a') (r : s_t b b')\n    (d : driven a b) (d' : driven a' b') (rel : related a b)";
    for (label, rel, what) in &regs {
        emit(
            &mut text,
            format!("keep_{label}"),
            format!("{what} is not kept equal by a later step, the generated relation is not inductive"),
            format!(
                "theorem keep_{label} {step} :\n    {} := by\n  cases a\n  cases a'\n  cases b\n  cases b'\n  {tactic}\n  bv_decide\n\n",
                rel("a'", "b'")
            ),
        );
    }
    writeln!(
        text,
        "theorem keep {step} :\n    related a' b' := by\n  unfold related\n  exact ⟨{}⟩\n",
        all("keep", "a a' b b' l r d d' rel")
    )
    .unwrap();
    emit(
        &mut text,
        "observe".to_owned(),
        format!("an output of {name} depends on state the relation leaves free, such as a guarded register read while its guard is clear"),
        format!("theorem observe (a b : State) (d : driven a b) (rel : related a b) :\n    observed a b := by\n  cases a\n  cases b\n  {tactic}\n  bv_decide\n"),
    );

    let conj = |items: Vec<String>| {
        items
            .into_iter()
            .chain(["True".to_owned()])
            .collect::<Vec<_>>()
            .join(" ∧\n  ")
    };
    let mut driven = Vec::new();
    for (pin, _) in &inputs {
        let pin = quoted(pin)?;
        driven.push(format!("{pin} a = {pin} b"));
    }
    let always = |pin: &str| Observable {
        pin: pin.to_owned(),
        valid: None,
    };
    let pair = Pair {
        ns: ns.to_owned(),
        stem: stem.clone(),
        name: name.clone(),
        inputs: inputs.iter().map(|(p, w)| ((*p).to_owned(), *w)).collect(),
        observed: vec![
            always("in_ready"),
            always("out_valid"),
            always(&format!("{}.{kill}", inst.name.name)),
            Observable {
                pin: "data_out".to_owned(),
                valid: Some("out_valid".to_owned()),
            },
        ],
        low,
    };
    let mut observed = Vec::new();
    // Port names are plain Lean identifiers. Only the instance pin needs quoting.
    let field = |net: &str| {
        if net.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            Ok(format!("n_{net}"))
        } else {
            quoted(net)
        }
    };
    for o in &pair.observed {
        let pin = field(&o.pin)?;
        observed.push(match &o.valid {
            None => format!("{pin} a = {pin} b"),
            Some(v) => format!("({} a = true → {pin} a = {pin} b)", field(v)?),
        });
    }
    let mut settle = String::new();
    for i in 0..=n {
        write!(settle, "(x {i}) ").unwrap();
    }
    for i in 0..=n {
        write!(settle, "(y {i}) ").unwrap();
    }
    for i in 0..n {
        write!(
            settle,
            "(p.left {i}) (p.right {i}) (p.reset {i} (by decide)) "
        )
        .unwrap();
    }
    for i in 0..=n {
        write!(settle, "(p.inputs {i}) ").unwrap();
    }
    let template = include_str!("../../../proofs/lean_yosys/Prove/PowerUp.lean.in");
    let (head, _) = template
        .split_once("@LEMMAS@")
        .ok_or_else(|| miette!("missing power-up template"))?;
    let fill = |s: &str| {
        s.replace("@DRIVEN@", &conj(driven.clone()))
            .replace(
                "@RELATED@",
                &conj(regs.iter().map(|(_, rel, _)| rel("a", "b")).collect()),
            )
            .replace("@OBSERVED@", &conj(observed.clone()))
            .replace("@SETTLE@", settle.trim_end())
            .replace("@ON@", &on.to_string())
            .replace("@N@", &n.to_string())
            .replace("@NS@", ns)
            .replace("@STEM@", &stem)
    };
    // Lemma positions were counted from the start of the generated block.
    let offset = fill(head).lines().count();
    for lemma in &mut lemmas {
        lemma.lines = lemma.lines.start() + offset..=lemma.lines.end() + offset;
    }
    Ok((fill(&template.replace("@LEMMAS@", &text)), lemmas, pair))
}

/// Run two copies of one top on shared inputs from unrelated power-up states
/// and search for the first cycle after reset in which a compared output differs.
fn impact(dir: &Path, pair: &Pair, cycles: u32, plan: &Plan) -> Option<String> {
    let Pair {
        ns,
        stem,
        name,
        inputs,
        observed,
        low,
    } = pair;
    let label = format!("IMPACT {ns}");
    let build = || -> std::result::Result<(), String> {
        let mut ports = Vec::new();
        let mut pins = Vec::new();
        for (pin, bits) in inputs {
            let bits = bits.ok_or_else(|| format!("input {pin} has no literal width"))?;
            ports.push(format!("input [{}:0] {pin}", bits - 1));
            pins.push(format!(".{pin}({pin})"));
        }
        let both = format!("{name}__pair");
        let pins = pins.join(", ");
        let wrapper = format!(
            "module {both}({});\n  {name} a({pins});\n  {name} b({pins});\nendmodule\n",
            ports.join(", ")
        );
        fs::write(dir.join(format!("{stem}_pair.sv")), wrapper).map_err(|e| e.to_string())?;
        let script = format!(
            "read_verilog -sv {stem}.sv {stem}_top.sv {stem}_pair.sv
hierarchy -check -top {both}
setattr -set keep 1 w:*
prep -flatten -top {both}
check -assert
memory_map
async2sync
opt -keepdc
dffunmap
write_smt2 -wires {stem}_pair.smt2
"
        );
        let ys = format!("{stem}_pair.ys");
        fs::write(dir.join(&ys), script).map_err(|e| e.to_string())?;
        let made = std::process::Command::new("yosys")
            .args(["-qs", &ys])
            .current_dir(dir)
            .output()
            .map_err(|e| format!("cannot run yosys ({e})"))?;
        if !made.status.success() {
            return Err("yosys could not build the two-copy model".to_owned());
        }
        Ok(())
    };
    // Reset holds on the first edges and stays released afterwards. Each
    // compared output is one assertion, so the failed line names it.
    let (held, released) = if *low {
        ("(not [rst])", "[rst]")
    } else {
        ("[rst]", "(not [rst])")
    };
    let head = format!(
        "state 0:{}\nassume {held}\nalways {cycles}\nassume {released}\n",
        cycles - 1
    );
    let (on, off) = if *low {
        ("low", "high")
    } else {
        ("high", "low")
    };
    let first = head.lines().count() + 1;
    let search = |chosen: &[&Observable], suffix: &str| {
        let mut smtc = head.clone();
        for o in chosen {
            let same = format!("(= [a.{0}] [b.{0}])", o.pin);
            match &o.valid {
                None => smtc.push_str(&format!("assert {same}\n")),
                Some(v) => smtc.push_str(&format!("assert (or (not [a.{v}]) {same})\n")),
            }
        }
        let model = format!("{stem}_pair.smt2");
        let found = violation(
            dir,
            &model,
            &format!("{stem}_{suffix}"),
            &smtc,
            cycles,
            plan,
        )?;
        Some(found.map(|found| match found {
            Found::Clean(depth) => Err(depth),
            Found::Hit { cycle, vcd, line } => {
                let pin = line.and_then(|l| l.checked_sub(first));
                Ok((cycle, vcd, pin))
            }
        }))
    };
    let describe = |o: Option<&Observable>| match o {
        None => "a compared output".to_owned(),
        Some(Observable { pin, valid: None }) => pin.clone(),
        Some(Observable {
            pin,
            valid: Some(v),
        }) => format!("{pin} while {v} is high"),
    };
    if let Err(reason) = build() {
        return Some(format!("{label}: no search, {reason}."));
    }
    let all: Vec<&Observable> = observed.iter().collect();
    Some(match search(&all, "impact")? {
        Err(reason) => format!("{label}: no search, {reason}."),
        Ok(Err(depth)) => format!(
            "{label}: no compared output of {name} differs within {depth} cycles after reset.\n  \
             This is inconclusive. The generated register relation may be stricter than needed, \
             or a difference may lie deeper."
        ),
        Ok(Ok((cycle, vcd, at))) => {
            let pin = at.and_then(|i| all.get(i).copied());
            let mut text = format!(
                "{label}: {} of {name} differs in cycle {cycle}, waveform {}\n  \
                 Copies a and b receive the same inputs from different power-up states. \
                 Reset is {on} in the first {cycles} cycle(s), counted from 0, and {off} afterwards.",
                describe(pin),
                vcd.display()
            );
            // An internal pin differs first. Also look for a difference at a port.
            let ports: Vec<&Observable> =
                observed.iter().filter(|o| !o.pin.contains('.')).collect();
            if pin.is_some_and(|o| o.pin.contains('.')) {
                match search(&ports, "impact_port") {
                    Some(Ok(Ok((cycle, vcd, at)))) => write!(
                        text,
                        "\n{label}: at the ports, {} differs in cycle {cycle}, waveform {}",
                        describe(at.and_then(|i| ports.get(i).copied())),
                        vcd.display()
                    )
                    .unwrap(),
                    Some(Ok(Err(depth))) => write!(
                        text,
                        "\n{label}: no port differs within {depth} cycles after reset."
                    )
                    .unwrap(),
                    Some(Err(reason)) => {
                        write!(text, "\n{label}: no port search, {reason}.").unwrap()
                    }
                    None => (),
                }
            }
            text
        }
    })
}

/// Check both tops in one Lean file and explain each failed lemma.
pub(super) fn run(
    dir: &Path,
    project: &Path,
    tops: [(&Path, &Path, &str); 2],
    width: u32,
    cycles: u32,
    plan: &Plan,
) -> Result<()> {
    let mut lean = "import YosysLean\n".to_owned();
    let mut lemmas = Vec::new();
    let mut pairs = Vec::new();
    for (file, parent, ns) in tops {
        let (text, found, pair) =
            verify(dir, file, parent, ns, width, cycles, lean.lines().count())?;
        lean.push_str(&text);
        lemmas.extend(found);
        pairs.push(pair);
    }
    let file = dir.join("PowerUp.lean");
    fs::write(&file, lean).into_diagnostic()?;
    crate::prove::execute(project, "lake", &["build", "YosysLean"])?;
    let out = std::process::Command::new("lake")
        .args(["env", "lean", "-s131072"])
        .arg(&file)
        .current_dir(project)
        .output()
        .into_diagnostic()?;
    let report = String::from_utf8_lossy(&out.stdout);
    print!("{report}");
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    let mut failed = Vec::new();
    for line in report.lines().filter(|l| l.contains(": error")) {
        let at = line
            .split_once(".lean:")
            .and_then(|(_, rest)| rest.split_once(':'))
            .and_then(|(n, _)| n.parse::<usize>().ok());
        match at.and_then(|n| lemmas.iter().find(|l| l.lines.contains(&n))) {
            Some(l) if !failed.contains(&l.name) => {
                println!("NOT PROVED {}: {}", l.name, l.meaning);
                failed.push(l.name.clone());
            }
            Some(_) => (),
            None => failed.push(line.to_owned()),
        }
    }
    // A failed step refutes the relation, which is stricter than the theorem.
    // Look for a run where an output really differs. This never changes the verdict.
    let unplaced = failed.iter().any(|f| !f.contains("Power."));
    for pair in &pairs {
        let prefix = format!("{}Power.", pair.ns);
        if unplaced || failed.iter().any(|f| f.starts_with(&prefix)) {
            if let Some(line) = impact(dir, pair, cycles, plan) {
                println!("{line}");
            }
        }
    }
    if !failed.is_empty() || !out.status.success() {
        bail!(
            "power-up independence is not proved ({} failed step(s)). A failed step refutes the generated register relation, see the Lean counterexample for the state involved",
            failed.len()
        )
    }
    let edges = if cycles == 1 { "edge" } else { "edges" };
    println!(
        "PROVED power-up independence of both controllers via Lean after {cycles} reset {edges}"
    );
    println!("  From any two power-up states with equal inputs, in_ready, out_valid and the ingress kill agree on every later cycle, and data_out agrees whenever out_valid is high.");
    Ok(())
}
