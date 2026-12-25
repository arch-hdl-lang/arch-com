//! Prove with discovered boundaries, and fall back when one does not hold or
//! does not help. Every attempt exports fresh models and checks a complete
//! proof. Success is only ever the last attempt's clean generation followed by
//! its solver-free replay, with exactly the boundaries that remain.
use super::discover::{self, Candidate, Vector};
use super::partition::{self, Cut};
use super::*;
use crate::prove::{execute, lean_output, trace};
use serde_json::{json, Value};
use std::time::Instant;

/// Complete proof attempts. The last one never uses a discovered boundary.
const ATTEMPTS: usize = 4;
const REFUTED: &str = "The prover found a counterexample";

#[derive(Default)]
struct Review {
    /// Failed local obligations, and whether Lean gave a definite counterexample.
    failed: BTreeMap<usize, bool>,
    /// (cut, local obligation) pairs where the boundary occurred.
    used: BTreeSet<(usize, usize)>,
}

fn review(lean: &str, log: &str) -> Review {
    let starts: Vec<(usize, &str)> = lean
        .lines()
        .enumerate()
        .filter_map(|(i, l)| Some((i + 1, l.strip_prefix("theorem ")?.split(' ').next()?)))
        .collect();
    let part = |name: &str| {
        let name = name.strip_prefix("Equiv.").unwrap_or(name);
        name.strip_prefix("part_")?.parse::<usize>().ok()
    };
    let mut out = Review::default();
    for line in log.lines() {
        if let Some((place, message)) = line.split_once(": error: ") {
            let at = place
                .rsplit(':')
                .nth(1)
                .and_then(|l| l.parse::<usize>().ok());
            let owner = starts.iter().rev().find(|s| at.is_some_and(|l| s.0 <= l));
            if let Some(i) = owner.and_then(|s| part(s.1)) {
                *out.failed.entry(i).or_default() |=
                    message.starts_with(REFUTED) && !message.contains("spurious");
            }
        } else if let Some((cut, owner)) = line
            .strip_prefix("Cut link")
            .and_then(|l| l.split_once(" occurs in "))
        {
            if let (Ok(cut), Some(i)) = (cut.parse(), part(owner)) {
                out.used.insert((cut, i));
            }
        }
    }
    out
}

fn describe(values: &Vector) -> String {
    values
        .iter()
        .map(|(name, bits)| format!("{name}={}'b{bits}", bits.len()))
        .collect::<Vec<_>>()
        .join(" ")
}

// Evaluate both original designs on the inputs Lean reported. Only an actual
// output difference counts as a mismatch.
fn confirm(
    dir: &Path,
    gold: &Design,
    gate: &Design,
    widths: &BTreeMap<String, u32>,
    log: &str,
) -> Option<String> {
    let read = |stem: &str| fs::read_to_string(dir.join(format!("{stem}.smt2"))).ok();
    let outputs: Vec<&str> = gold
        .ports
        .iter()
        .filter(|p| p.1 .0 == Direction::Out)
        .map(|p| p.0.as_str())
        .collect();
    for nets in trace::counterexample_nets(log, &read("gold")?, &read("gate")?)
        .into_iter()
        .flatten()
        .take(4)
    {
        // Lean lists only the bits it needed. The rest may take any value.
        let mut inputs: BTreeMap<String, Vec<u8>> = gold
            .ports
            .iter()
            .filter(|p| p.1 .0 == Direction::In)
            .map(|p| (p.0.clone(), vec![b'0'; widths[p.0] as usize]))
            .collect();
        for (name, bit, on) in nets {
            if let Some(slot) = inputs.get_mut(&name) {
                let width = slot.len();
                if (bit as usize) < width {
                    slot[width - 1 - bit as usize] = b'0' + u8::from(on);
                }
            }
        }
        let vector: Vector = inputs
            .into_iter()
            .map(|(k, v)| (k, String::from_utf8(v).unwrap()))
            .collect();
        let run = |stem, design| {
            discover::simulate(
                dir,
                "confirm",
                stem,
                design,
                std::slice::from_ref(&vector),
                &outputs,
            )
            .ok()
        };
        let (a, b) = (run("gold", gold)?, run("gate", gate)?);
        if a != b && discover::defined(&a[0]) && discover::defined(&b[0]) {
            return Some(format!(
                "inputs {}, gold {}, gate {}",
                describe(&vector),
                describe(&a[0]),
                describe(&b[0])
            ));
        }
    }
    None
}

pub(super) fn run(
    args: &Args,
    dir: &Path,
    gold: &Design,
    gate: &Design,
    manual: &[Cut],
    plan: &trace::Plan,
) -> Result<()> {
    let chunk = args.partition_bits.unwrap_or(4);
    let started = Instant::now();
    let mut found = discover::discover(dir, gold, gate, manual).unwrap_or_else(|e| {
        let mut found = discover::Found::default();
        found
            .rejected
            .push(json!({"reason": format!("discovery failed: {e}")}));
        found
    });
    let discovery_ms = started.elapsed().as_millis() as u64;
    let proposed: Vec<Value> = found.candidates.iter().map(|c| c.info.clone()).collect();
    let mut auto: Vec<Candidate> = std::mem::take(&mut found.candidates);
    println!(
        "Auto-cuts: {} candidate boundaries{}",
        auto.len(),
        auto.iter()
            .map(|c| format!(" {}={}", c.cut.gold, c.cut.gate))
            .collect::<String>()
    );
    if let Some(m) = &found.mismatch {
        println!("Auto-cuts: simulation saw different outputs, no boundary is proposed: {m}");
    }
    let mut attempts: Vec<Value> = Vec::new();
    let mut timing: Vec<Value> = Vec::new();
    let mut state = "running";
    let save = |attempts: &[Value],
                rejected: &[Value],
                accepted: &[Value],
                timing: &[Value],
                verdict: &str,
                replay_ms: Option<u64>|
     -> Result<()> {
        // No times here, so two runs can be compared byte for byte.
        let report = json!({
            "partition_bits": chunk,
            "explicit_cuts": manual.iter().map(|c| format!("{}={}", c.gold, c.gate)).collect::<Vec<_>>(),
            "simulation_mismatch": found.mismatch,
            "candidates": proposed,
            "rejected": rejected,
            "attempts": attempts,
            "accepted": accepted,
            "verdict": verdict,
        });
        fs::write(
            dir.join("auto_cuts.json"),
            serde_json::to_string_pretty(&report).into_diagnostic()? + "\n",
        )
        .into_diagnostic()?;
        let times =
            json!({"discovery_ms": discovery_ms, "attempts": timing, "replay_ms": replay_ms});
        fs::write(
            dir.join("auto_cuts_timing.json"),
            serde_json::to_string_pretty(&times).into_diagnostic()? + "\n",
        )
        .into_diagnostic()
    };
    let mut rejected = std::mem::take(&mut found.rejected);
    save(&attempts, &rejected, &[], &timing, state, None)?;
    execute(&args.lean_project, "lake", &["build", "YosysLean"])?;
    let generator = dir.join("Generate.lean");
    let (script, used, count) = loop {
        let n = attempts.len() + 1;
        let mut drop = |auto: &mut Vec<Candidate>, keep: &dyn Fn(usize) -> bool, reason: &str| {
            let mut i = 0;
            auto.retain(|c| {
                i += 1;
                if !keep(i - 1) {
                    println!("Auto-cuts: dropped {}={}: {reason}", c.cut.gold, c.cut.gate);
                    rejected.push(json!({"gold": c.cut.gold, "gate": c.cut.gate,
                        "attempt": n, "reason": reason}));
                }
                keep(i - 1)
            })
        };
        if n == ATTEMPTS {
            drop(&mut auto, &|_| false, "attempt limit reached");
        }
        let cuts: Vec<Cut> = manual
            .iter()
            .cloned()
            .chain(auto.iter().map(|c| c.cut.clone()))
            .collect();
        for entry in fs::read_dir(dir).into_diagnostic()? {
            let path = entry.into_diagnostic()?.path();
            if path.extension().is_some_and(|e| e == "lrat") {
                fs::remove_file(path).into_diagnostic()?;
            }
        }
        let clock = Instant::now();
        let names: Vec<String> = cuts
            .iter()
            .map(|c| format!("{}={}", c.gold, c.gate))
            .collect();
        // A kept wire can break lowering. That must not make this mode
        // weaker than slices alone.
        let (widths, uneven) = match models(dir, gold, gate, &cuts) {
            Err(e) if !auto.is_empty() => {
                attempts.push(json!({"cuts": names, "result": format!("export failed: {e}")}));
                drop(
                    &mut auto,
                    &|_| false,
                    "the models could not be exported with this boundary kept",
                );
                continue;
            }
            other => other?,
        };
        let export_ms = clock.elapsed().as_millis() as u64;
        if let Some(i) = uneven.iter().find(|i| **i < manual.len()) {
            bail!("cut width mismatch for {}={}", cuts[*i].gold, cuts[*i].gate)
        }
        if !uneven.is_empty() {
            attempts.push(json!({"cuts": names, "result": "widths differ after lowering"}));
            drop(
                &mut auto,
                &|i| !uneven.contains(&(i + manual.len())),
                "widths differ after lowering",
            );
            continue;
        }
        let script = partition::script(gold, &widths, &cuts, chunk);
        let text = script.render(dir, true).0;
        fs::write(&generator, &text).into_diagnostic()?;
        let clock = Instant::now();
        let (status, out, err) = lean_output(&args.lean_project, &generator)?;
        timing.push(json!({"export_ms": export_ms, "lean_ms": clock.elapsed().as_millis() as u64}));
        fs::write(dir.join(format!("attempt_{n}.log")), format!("{out}{err}")).into_diagnostic()?;
        let seen = review(&text, &out);
        if status.success() && !out.contains("sorryAx") {
            attempts.push(json!({"cuts": names, "result": "proved"}));
            print!("{out}");
            eprint!("{err}");
            let count = script.roles.len();
            break (script, seen.used, count);
        }
        let failed_cut = |i: usize| {
            seen.failed
                .iter()
                .find(|f| script.roles.get(*f.0) == Some(&Some(i)))
                .map(|f| *f.1)
        };
        let explicit = (0..manual.len()).any(|i| failed_cut(i).is_some());
        if auto.is_empty() || explicit {
            attempts.push(json!({"cuts": names, "result": "failed"}));
            print!("{out}");
            eprint!("{err}");
            trace::report(&args.lean_project, &generator, &out, plan);
            let refuted = seen.failed.values().any(|r| *r);
            // Simulation's own differing vector is just as concrete, and
            // stands even when Lean ran out of time.
            let witness = refuted
                .then(|| confirm(dir, gold, gate, &widths, &out))
                .flatten()
                .or_else(|| {
                    let m = found.mismatch.as_ref()?;
                    Some(format!(
                        "inputs {}, gold {}, gate {}",
                        m["inputs"], m["gold"], m["gate"]
                    ))
                });
            let message = if let Some(w) = witness {
                println!("NOT EQUIVALENT: outputs differ on {w}");
                state = "different";
                "combinational designs differ on concrete inputs".to_owned()
            } else if explicit {
                state = "explicit cut failed";
                "partition proof failed (a cut obligation can be stronger than output equivalence)"
                    .to_owned()
            } else {
                println!(
                    "INCONCLUSIVE: Lean did not complete the proof and no output difference was confirmed{}",
                    if refuted { " from its counterexample" } else { " (timeout, resource limit or unsupported operation)" }
                );
                state = "inconclusive";
                "combinational equivalence is inconclusive".to_owned()
            };
            save(&attempts, &rejected, &[], &timing, state, None)?;
            bail!("{message}")
        }
        let mut wrong: Vec<Option<bool>> = (0..auto.len())
            .map(|i| failed_cut(i + manual.len()))
            .collect();
        if wrong.iter().any(Option::is_some) {
            attempts.push(json!({"cuts": names, "result": "a discovered boundary was not proved"}));
            for definite in [true, false] {
                drop(
                    &mut auto,
                    &|i| wrong[i] != Some(definite),
                    if definite {
                        "Lean refuted the equality from equal inputs and earlier boundaries"
                    } else {
                        "Lean did not prove the equality (timeout or unsupported)"
                    },
                );
                // Keep the verdicts aligned with the boundaries that remain.
                wrong.retain(|w| *w != Some(definite));
            }
            continue;
        }
        // Outputs failed with every boundary proved. Abstraction may have lost
        // a correlation, so retry without the boundaries those goals used.
        attempts.push(
            json!({"cuts": names, "result": "an output obligation failed under abstraction"}),
        );
        let blamed: BTreeSet<usize> = seen
            .used
            .iter()
            .filter(|u| seen.failed.contains_key(&u.1) && u.0 >= manual.len())
            .map(|u| u.0 - manual.len())
            .collect();
        drop(
            &mut auto,
            &|i| !blamed.is_empty() && !blamed.contains(&i),
            "a downstream obligation failed with this boundary abstracted",
        );
    };
    if found.mismatch.is_some() {
        bail!("Lean proved outputs that differ in simulation, report this as a tool defect")
    }
    let (replay, certificates) = script.render(dir, false);
    let file = dir.join("Equiv.lean");
    fs::write(&file, replay).into_diagnostic()?;
    let clock = Instant::now();
    let (status, out, err) = lean_output(&args.lean_project, &file)?;
    let replay_ms = clock.elapsed().as_millis() as u64;
    print!("{out}");
    eprint!("{err}");
    if !status.success() || out.contains("sorryAx") {
        save(
            &attempts,
            &rejected,
            &[],
            &timing,
            "replay failed",
            Some(replay_ms),
        )?;
        bail!("certificate replay failed, Lean proof incomplete")
    }
    let accepted: Vec<Value> = auto
        .iter()
        .enumerate()
        .map(|(i, c)| {
            json!({"gold": c.cut.gold, "gate": c.cut.gate,
                "used": used.iter().any(|u| u.0 == i + manual.len())})
        })
        .collect();
    let live = accepted.iter().filter(|a| a["used"] == true).count();
    save(
        &attempts,
        &rejected,
        &accepted,
        &timing,
        "proved",
        Some(replay_ms),
    )?;
    println!(
        "Auto-cuts: accepted {} of {} candidates ({live} used downstream) in {} attempts, discovery {discovery_ms} ms",
        auto.len(),
        proposed.len(),
        attempts.len()
    );
    println!(
        "Checked {count} partitions ({} matched cuts, {certificates} LRAT certificates), composed by Equiv.combinational",
        manual.len() + auto.len()
    );
    Ok(())
}
