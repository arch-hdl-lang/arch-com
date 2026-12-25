//! Prove that a controller top behaves the same from every power-up state.
//! Two copies of the flattened top receive equal inputs. A generated relation
//! between their registers must hold after reset, be preserved by every step
//! and imply equal outputs. Lean checks all three for arbitrary states.
use super::{literal, run_check_multi, Codegen, Direction, Item, MultiSource, TypeExpr};
use arch::ast::{ExprKind, ModuleBodyItem, ResetKind, ResetLevel};
use miette::{bail, miette, IntoDiagnostic, Result};
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

/// One generated Lean lemma and what its failure means.
pub(super) struct Lemma {
    pub name: String,
    pub lines: std::ops::RangeInclusive<usize>,
    pub meaning: String,
}

fn quoted(net: &str) -> Result<String> {
    if net.contains(['»', '«']) || net.chars().any(char::is_whitespace) {
        bail!("unsupported net name {net}")
    }
    Ok(format!("«n_{net}»"))
}

pub(super) fn verify(
    dir: &Path,
    file: &Path,
    parent: &Path,
    ns: &str,
    width: u32,
    cycles: u32,
    first_line: usize,
) -> Result<(String, Vec<Lemma>)> {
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
    let mut needed = vec!["clk", "rst", "in_ready", "out_valid", "data_out"];
    for port in &m.ports {
        use Direction::{In, Out};
        let pin = port.name.name.as_str();
        match (pin, port.direction, &port.ty) {
            ("clk", In, TypeExpr::Clock(_))
            | ("rst", In, TypeExpr::Reset(ResetKind::Sync, ResetLevel::High))
            | ("in_ready" | "out_valid", Out, TypeExpr::Bool) => (),
            ("data_out", Out, TypeExpr::UInt(n)) if literal(n) == Some(width) => (),
            (_, In, TypeExpr::Bool | TypeExpr::Bit | TypeExpr::UInt(_))
                if !needed.contains(&pin) => {}
            _ => bail!("unexpected controller port {pin} in {name}"),
        }
        if port.direction == In {
            inputs.push(pin);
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
    for line in smt
        .lines()
        .filter_map(|l| l.strip_prefix("; yosys-smt2-register "))
    {
        let (net, _) = line
            .split_once(' ')
            .ok_or_else(|| miette!("invalid register metadata"))?;
        let reg = quoted(net)?;
        let label: String = net
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        if regs.iter().any(|(l, ..)| *l == label) {
            bail!("ambiguous register name {net} in {name}")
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
    for i in 0..n {
        write!(
            binders,
            "\n    (l{i} : s_t a{i} a{j}) (r{i} : s_t b{i} b{j}) (on{i} : n_rst a{i} = true)",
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
    for pin in inputs {
        let pin = quoted(pin)?;
        driven.push(format!("{pin} a = {pin} b"));
    }
    let kill = quoted(&format!("{}.{kill}", inst.name.name))?;
    let observed = vec![
        "n_in_ready a = n_in_ready b".to_owned(),
        "n_out_valid a = n_out_valid b".to_owned(),
        format!("{kill} a = {kill} b"),
        "(n_out_valid a = true → n_data_out a = n_data_out b)".to_owned(),
    ];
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
            .replace("@N@", &n.to_string())
            .replace("@NS@", ns)
            .replace("@STEM@", &stem)
    };
    // Lemma positions were counted from the start of the generated block.
    let offset = fill(head).lines().count();
    for lemma in &mut lemmas {
        lemma.lines = lemma.lines.start() + offset..=lemma.lines.end() + offset;
    }
    Ok((fill(&template.replace("@LEMMAS@", &text)), lemmas))
}

/// Check both tops in one Lean file and explain each failed lemma.
pub(super) fn run(
    dir: &Path,
    project: &Path,
    tops: [(&Path, &Path, &str); 2],
    width: u32,
    cycles: u32,
) -> Result<()> {
    let mut lean = "import YosysLean\n".to_owned();
    let mut lemmas = Vec::new();
    for (file, parent, ns) in tops {
        let (text, found) = verify(dir, file, parent, ns, width, cycles, lean.lines().count())?;
        lean.push_str(&text);
        lemmas.extend(found);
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
