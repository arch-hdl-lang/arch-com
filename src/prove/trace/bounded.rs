//! Check a failed obligation along every run from reset, inside Lean.
//!
//! The counterexample Lean reports for a step obligation is one state among
//! many, and it may be unreachable while a reachable one also breaks the
//! obligation. This module restates the failed theorem at the end of a run of
//! `k` steps of the same imported model, for each `k` up to the search depth,
//! and lets `bv_decide` decide it. Nothing is translated: the obligation is the
//! failed theorem's own statement, instantiated by Lean. A counterexample is a
//! run from reset by construction, and is replayed through `yosys-smtbmc` only
//! to draw a waveform.
use super::*;

/// Each of the two Lean runs may take this long.
const LEAN_TIMEOUT: Duration = Duration::from_secs(120);
/// Depths up to this one are tried first, since most failures show early.
const SHALLOW: u32 = 4;
const DONE: &str = "arch-bounded";

/// A failed theorem that can be restated over a run.
#[derive(Debug, PartialEq)]
pub(super) struct Target {
    name: String,
    /// Index of the first line after the theorem.
    end: usize,
    /// The theorem relates a state `s` to its successor `t`.
    pair: bool,
    tactic: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Outcome {
    /// The obligation fails this many cycles after reset.
    Violated {
        cycle: u32,
        /// The state fields Lean assigned. A theorem's own variables, such as
        /// a slot index, are left out: the run does not depend on them.
        assigns: Vec<Assign>,
    },
    /// The obligation holds at every cycle up to this one.
    Holds(u32),
}

/// The theorem enclosing an error line (1-based), if it has the step shape.
pub(super) fn target(lines: &[&str], line: usize) -> Result<Target, String> {
    let shape = || "the failed theorem is not a step obligation over states `s` and `t`".to_owned();
    let header = (0..line.min(lines.len()))
        .rev()
        .find(|&i| lines[i].starts_with("theorem "))
        .ok_or_else(shape)?;
    let end = (header..lines.len())
        .find(|&i| lines[i].trim().is_empty())
        .unwrap_or(lines.len());
    let by = (header..end)
        .find(|&i| lines[i].trim_end().ends_with(":= by"))
        .ok_or_else(shape)?;
    if line > end {
        return Err(shape());
    }
    let name = lines[header]
        .split_whitespace()
        .nth(1)
        .ok_or_else(shape)?
        .to_owned();
    let proof = &lines[by + 1..end];
    let at = |state: &str| {
        proof
            .iter()
            .position(|l| l.trim() == format!("cases {state}"))
    };
    let pair = match (at("s"), at("t")) {
        (Some(_), None) => false,
        (Some(s), Some(t)) if s < t => true,
        _ => return Err(shape()),
    };
    let tactic = proof
        .iter()
        .filter(|l| !matches!(l.trim(), "cases s" | "cases t"))
        .map(|l| (*l).to_owned())
        .collect();
    Ok(Target {
        name,
        end,
        pair,
        tactic,
    })
}

fn restated(index: usize, target: &Target, reset: &Reset, k: u32) -> Vec<String> {
    let level = |on: bool| if on == reset.high { "true" } else { "false" };
    let states: Vec<String> = (0..=k).map(|i| format!("z{i}")).collect();
    let mut binders = format!("(h0 : n_{} z0 = {})", reset.name, level(true));
    for i in 1..=k {
        binders += &format!(" (a{i} : n_{} z{i} = {})", reset.name, level(false));
    }
    for i in 0..k {
        binders += &format!(" (st{i} : s_t z{i} z{})", i + 1);
    }
    let instance = if target.pair {
        format!("{} (s := z{}) (t := z{k})", target.name, k - 1)
    } else {
        format!("{} (s := z{k})", target.name)
    };
    let mut text = vec![
        format!(
            "theorem arch_bounded_{index}_{k} ({} : State) {binders} :",
            states.join(" ")
        ),
        format!("    type_of% ({instance}) := by"),
        "  intros".to_owned(),
    ];
    text.extend(states.iter().map(|z| format!("  cases {z}")));
    text.extend(target.tactic.iter().cloned());
    text.push(String::new());
    text
}

/// One restated theorem: its lines in the generated file (1-based, inclusive).
struct Span {
    first: usize,
    last: usize,
    target: usize,
    k: u32,
}

/// The proof up to the last target, with each target restated at the given depths.
fn generate(
    lines: &[&str],
    targets: &[(usize, &Target, &Reset)],
    depths: std::ops::RangeInclusive<u32>,
) -> (String, Vec<Span>) {
    let stop = targets.iter().map(|t| t.1.end).max().unwrap_or(0);
    let mut out: Vec<String> = Vec::new();
    let mut spans = Vec::new();
    #[allow(clippy::needless_range_loop)]
    for i in 0..=stop.min(lines.len()) {
        for (index, target, reset) in targets.iter().filter(|t| t.1.end == i) {
            out.push(String::new());
            for k in depths.clone() {
                let text = restated(*index, target, reset, k);
                spans.push(Span {
                    first: out.len() + 1,
                    last: out.len() + text.len(),
                    target: *index,
                    k,
                });
                out.extend(text);
            }
        }
        if i < stop {
            out.push(lines[i].to_owned());
        }
    }
    out.push(format!("#eval IO.println \"{DONE}\""));
    (out.join("\n") + "\n", spans)
}

fn lean(project: &Path, dir: &Path, file: &Path) -> Result<String, String> {
    let log = dir.join("Bounded.log");
    let sink = fs::File::create(&log).map_err(|e| e.to_string())?;
    let errors = sink.try_clone().map_err(|e| e.to_string())?;
    let mut command = Command::new("lake");
    command
        .args(["env", "lean", super::super::LEAN_STACK])
        .arg(file)
        .current_dir(project)
        .stdin(Stdio::null())
        .stdout(sink)
        .stderr(errors);
    let mut child = spawn(&mut command).map_err(|e| format!("cannot run lake ({e})"))?;
    let deadline = Instant::now() + LEAN_TIMEOUT;
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if Instant::now() > deadline {
            stop(&mut child);
            // Lean may report a theorem's error after later output, so a run
            // cut short says nothing about the depths it seemed to pass.
            return Err(format!(
                "the check from reset exceeded {} seconds",
                LEAN_TIMEOUT.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let text = fs::read_to_string(&log).map_err(|e| e.to_string())?;
    // Without the final marker Lean stopped early and silence proves nothing.
    if !text.lines().any(|l| l.trim() == DONE) {
        return Err("Lean did not finish the check from reset".to_owned());
    }
    Ok(text)
}

/// Read Lean's verdict on each restated theorem of a finished run.
fn verdicts(log: &str, spans: &[Span], count: usize, depth: u32) -> Vec<Result<Outcome, String>> {
    let lines: Vec<&str> = log.lines().collect();
    let mut results: Vec<Result<Outcome, String>> =
        (0..count).map(|_| Ok(Outcome::Holds(depth))).collect();
    let mut undecided: Vec<Option<String>> = vec![None; count];
    for (i, text) in lines.iter().enumerate() {
        let Some((place, message)) = text.split_once(": error: ") else {
            continue;
        };
        let Some(line) = place
            .rsplit(':')
            .nth(1)
            .and_then(|l| l.parse::<usize>().ok())
        else {
            continue;
        };
        let Some(span) = spans.iter().find(|s| s.first <= line && line <= s.last) else {
            continue;
        };
        let found = message.starts_with("The prover found a") && message.contains("counterexample");
        if !found || message.contains("spurious") {
            undecided[span.target] = Some(format!(
                "Lean could not decide the obligation over a run ({})",
                message.trim_end_matches(':')
            ));
            continue;
        }
        let mut assigns = Vec::new();
        for next in &lines[i + 1..] {
            match assignment(next) {
                None => break,
                Some(Ok(a)) => assigns.push(a),
                Some(Err(_)) => {}
            }
        }
        let shorter = match &results[span.target] {
            Ok(Outcome::Holds(_)) => true,
            Ok(Outcome::Violated { cycle, .. }) => span.k < *cycle,
            Err(_) => false,
        };
        if shorter {
            results[span.target] = Ok(Outcome::Violated {
                cycle: span.k,
                assigns,
            });
        }
    }
    // A failure found at one depth stands whatever happened at another.
    for (result, reason) in results.iter_mut().zip(undecided) {
        if let (Ok(Outcome::Holds(_)), Some(reason)) = (&result, reason) {
            *result = Err(reason);
        }
    }
    results
}

/// Decide each target at every depth, shallow depths first.
pub(super) fn check(
    project: &Path,
    dir: &Path,
    lean_text: &str,
    targets: &[(&Target, &Reset)],
    depth: u32,
) -> Vec<Result<Outcome, String>> {
    let lines: Vec<&str> = lean_text.lines().collect();
    let run = |ask: &[usize], depths: std::ops::RangeInclusive<u32>| {
        let indexed: Vec<(usize, &Target, &Reset)> = ask
            .iter()
            .map(|&i| (i, targets[i].0, targets[i].1))
            .collect();
        let last = *depths.end();
        let (text, spans) = generate(&lines, &indexed, depths);
        let file = dir.join("Bounded.lean");
        fs::write(&file, text)
            .map_err(|e| e.to_string())
            .and_then(|()| lean(project, dir, &file))
            .map(|log| verdicts(&log, &spans, targets.len(), last))
    };
    let all: Vec<usize> = (0..targets.len()).collect();
    let shallow = SHALLOW.min(depth);
    let mut results = match run(&all, 1..=shallow) {
        Ok(results) => results,
        Err(e) => return targets.iter().map(|_| Err(e.clone())).collect(),
    };
    // Only an obligation that held so far is worth the deeper, slower run.
    let open: Vec<usize> = all
        .into_iter()
        .filter(|&i| results[i] == Ok(Outcome::Holds(shallow)))
        .collect();
    if shallow < depth && !open.is_empty() {
        if let Ok(deeper) = run(&open, shallow + 1..=depth) {
            for i in open {
                if let Ok(outcome) = &deeper[i] {
                    results[i] = Ok(match outcome {
                        Outcome::Holds(k) => Outcome::Holds(*k),
                        Outcome::Violated { cycle, assigns } => Outcome::Violated {
                            cycle: *cycle,
                            assigns: assigns.clone(),
                        },
                    });
                }
            }
        }
    }
    results
}

/// Draw the run Lean found by constraining every cycle to its assignment.
pub(super) fn replay(
    dir: &Path,
    site: &Site,
    assigns: &[Assign],
    cycle: u32,
    stem: &str,
) -> Result<PathBuf, String> {
    let smt = fs::read_to_string(dir.join(&site.model))
        .map_err(|e| format!("cannot read {} ({e})", site.model))?;
    if smt.contains("; yosys-smt2-memory ") || smt.contains("(Array ") {
        return Err("the model holds a memory".to_owned());
    }
    let model = nets(&smt)?;
    let (on, off) = level(&model, site.reset.as_ref().map_err(Clone::clone)?)?;
    let mut cubes: Vec<Vec<String>> = vec![Vec::new(); cycle as usize + 1];
    for a in assigns {
        let at = cycle
            .checked_sub(a.back)
            .ok_or("the counterexample names a state before reset")?;
        cubes[at as usize].push(field_at(&model, a.field, &a.value, at)?);
    }
    let mut script = format!("initial\nassume {on}\nalways 1\nassume {off}\n");
    for (at, cube) in cubes.iter().enumerate() {
        let all = format!("(and true {})", cube.join(" "));
        if at as u32 == cycle {
            script += &format!("state {at}\nassert (not {all})\n");
        } else if !cube.is_empty() {
            script += &format!("state {at}\nassume {all}\n");
        }
    }
    match bmc(dir, &site.model, stem, &script, cycle + 1)? {
        Bmc::Hit(at) if at == cycle => Ok(dir.join(format!("{stem}.vcd"))),
        _ => Err("yosys-smtbmc did not reproduce Lean's run".to_owned()),
    }
}

/// Draw the reported state, or pair of states, as a run that starts at
/// power-up with nothing assumed. Returns the cycle of the last state.
pub(super) fn power_step(
    dir: &Path,
    site: &Site,
    assigns: &[Assign],
    states: u32,
    stem: &str,
) -> Result<(u32, PathBuf), String> {
    // Lean's unmarked fields belong to the last state the theorem binds.
    let cycle = states.saturating_sub(1);
    if assigns.iter().any(|a| a.back > cycle) {
        return Err("the counterexample names more states than the theorem binds".to_owned());
    }
    if cycle == 1 && !site.ordered {
        return Err("the counterexample spans states whose order the theorem does not fix".into());
    }
    let smt = fs::read_to_string(dir.join(&site.model))
        .map_err(|e| format!("cannot read {} ({e})", site.model))?;
    if smt.contains("; yosys-smt2-memory ") || smt.contains("(Array ") {
        return Err("the model holds a memory, which the search does not constrain".to_owned());
    }
    let model = nets(&smt)?;
    let mut cubes: Vec<Vec<String>> = vec![Vec::new(); cycle as usize + 1];
    for a in assigns {
        let at = cycle - a.back;
        cubes[at as usize].push(field_at(&model, a.field, &a.value, at)?);
    }
    let mut script = String::new();
    for (at, cube) in cubes.iter().enumerate() {
        let all = format!("(and true {})", cube.join(" "));
        if at as u32 == cycle {
            script += &format!("state {at}\nassert (not {all})\n");
        } else {
            script += &format!("state {at}\nassume {all}\n");
        }
    }
    match bmc(dir, &site.model, stem, &script, cycle + 1)? {
        Bmc::Hit(at) if at == cycle => Ok((cycle, dir.join(format!("{stem}.vcd")))),
        _ => Err("the model cannot power up in the state Lean reported".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROOF: &str = "\
namespace Top
theorem advance (s t : State) (step : s_t s t) (inv : shadow s) :
    shadow t := by
  cases s
  cases t
  split <;> unfold_top <;> bv_decide

theorem pins (s : State) :
    n_a s = n_b s := by
  cases s
  bv_decide

theorem history (r : Run z) : True := by
  trivial
";

    #[test]
    fn restates_step_obligations_over_a_run() {
        let lines: Vec<&str> = PROOF.lines().collect();
        let advance = target(&lines, 6).unwrap();
        assert!(advance.pair && advance.end == 6 && advance.name == "advance");
        assert_eq!(advance.tactic, ["  split <;> unfold_top <;> bv_decide"]);
        let pins = target(&lines, 11).unwrap();
        assert!(!pins.pair && pins.end == 11);
        // A theorem about whole runs is not restated.
        assert!(target(&lines, 14).is_err());

        let reset = Reset {
            name: "rst".into(),
            high: false,
        };
        let (text, spans) = generate(&lines, &[(0, &advance, &reset), (1, &pins, &reset)], 1..=2);
        let out: Vec<&str> = text.lines().collect();
        assert_eq!(spans.len(), 4);
        let two = &spans[1];
        assert_eq!((two.target, two.k), (0, 2));
        assert_eq!(
            out[two.first - 1],
            "theorem arch_bounded_0_2 (z0 z1 z2 : State) (h0 : n_rst z0 = false) \
             (a1 : n_rst z1 = true) (a2 : n_rst z2 = true) (st0 : s_t z0 z1) (st1 : s_t z1 z2) :"
        );
        assert_eq!(
            out[two.first],
            "    type_of% (advance (s := z1) (t := z2)) := by"
        );
        assert_eq!(out[two.last - 2], "  split <;> unfold_top <;> bv_decide");
        assert!(text.contains("type_of% (pins (s := z1)) := by"));
        // The run-level theorem after the last target is left out.
        assert!(!text.contains("history"));
        assert!(text
            .trim_end()
            .ends_with("#eval IO.println \"arch-bounded\""));

        let at = |s: &Span| format!("Bounded.lean:{}:2: error: ", s.last - 1);
        let log = format!(
            "{}The prover found a counterexample, consider the following assignment:\n\
             v3✝² = 1#1\nv3✝ = 0#1\ni✝ = 2\n\
             {}The prover found a counterexample, consider the following assignment:\nv3✝ = 0#1\n",
            at(&spans[1]),
            at(&spans[0])
        );
        let read = verdicts(&log, &spans, 2, 2);
        let Ok(Outcome::Violated { cycle, assigns }) = &read[0] else {
            panic!("{read:?}")
        };
        assert_eq!((*cycle, assigns.len()), (1, 1));
        assert_eq!(read[1], Ok(Outcome::Holds(2)));
        let broken = format!("{}unsolved goals\n", at(&spans[2]));
        assert!(verdicts(&broken, &spans, 2, 2)[1].is_err());
        // An undecided depth does not hide a failure found at another.
        let mixed = format!("{log}{}unsolved goals\n", at(&spans[1]));
        let read = verdicts(&mixed, &spans, 2, 2);
        assert!(
            matches!(read[0], Ok(Outcome::Violated { cycle: 1, .. })),
            "{read:?}"
        );
    }
}
