//! Propose internal boundaries for a partitioned proof. Nothing computed here
//! is a premise: structure, names and simulation only choose which equalities
//! Lean is asked to prove. A wrong proposal costs time, never soundness.
use super::partition::Cut;
use super::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::process::Command;

/// Random input vectors per design, after the all-zero and all-one vectors.
const RANDOM: usize = 62;
/// Internal wires simulated per design.
const WIRES: usize = 64;
/// Boundaries handed to Lean.
const LIMIT: usize = 16;

pub(super) type Vector = BTreeMap<String, String>;

pub(super) struct Candidate {
    pub cut: Cut,
    pub info: Value,
}

#[derive(Default)]
pub(super) struct Found {
    /// In dependency order, at most `LIMIT`.
    pub candidates: Vec<Candidate>,
    pub rejected: Vec<Value>,
    /// Inputs on which simulation saw different outputs.
    pub mismatch: Option<Value>,
}

struct Netlist {
    inputs: HashMap<u64, u32>,
    widths: BTreeMap<String, usize>,
    outputs: BTreeMap<String, Vec<Option<u64>>>,
    wires: BTreeMap<String, Vec<Option<u64>>>,
    driver: HashMap<u64, usize>,
    cells: Vec<Vec<u64>>,
    fanout: HashMap<u64, usize>,
}

struct Wire {
    name: String,
    bits: Vec<Option<u64>>,
    cone: HashSet<u64>,
    cells: usize,
    support: BTreeSet<u32>,
    fanout: usize,
    signature: String,
}

fn prefix(stem: &str, design: &Design) -> String {
    format!(
        "read_verilog -sv {stem}.sv\nhierarchy -check -top {}\nproc\nflatten\nmemory_map\nclean\n",
        design.name
    )
}

fn yosys(dir: &Path, script: &str, text: String) -> Result<String> {
    fs::write(dir.join(script), text).into_diagnostic()?;
    let out = Command::new("yosys")
        .args(["-s", script])
        .current_dir(dir)
        .output()
        .into_diagnostic()
        .wrap_err("cannot run yosys")?;
    if !out.status.success() {
        bail!("yosys failed on {script}")
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn bits(v: &Value) -> Vec<Option<u64>> {
    v["bits"]
        .as_array()
        .map(|a| a.iter().map(Value::as_u64).collect())
        .unwrap_or_default()
}

fn load(dir: &Path, stem: &str, design: &Design) -> Result<Netlist> {
    let file = format!("discover_{stem}.json");
    yosys(
        dir,
        &format!("discover_{stem}.ys"),
        format!("{}write_json {file}\n", prefix(stem, design)),
    )?;
    let text = fs::read_to_string(dir.join(file)).into_diagnostic()?;
    let json: Value = serde_json::from_str(&text).into_diagnostic()?;
    let module = &json["modules"][&design.name];
    let mut net = Netlist {
        inputs: HashMap::new(),
        widths: BTreeMap::new(),
        outputs: BTreeMap::new(),
        wires: BTreeMap::new(),
        driver: HashMap::new(),
        cells: Vec::new(),
        fanout: HashMap::new(),
    };
    for (name, (dir, _)) in &design.ports {
        let b = bits(&module["ports"][name]);
        if b.is_empty() {
            bail!("missing port {name} in the flattened netlist")
        }
        if *dir == Direction::In {
            for bit in b.iter().flatten() {
                let next = net.inputs.len() as u32;
                net.inputs.insert(*bit, next);
            }
            net.widths.insert(name.clone(), b.len());
        } else {
            for bit in b.iter().flatten() {
                *net.fanout.entry(*bit).or_default() += 1;
            }
            net.outputs.insert(name.clone(), b);
        }
    }
    let empty = serde_json::Map::new();
    for cell in module["cells"].as_object().unwrap_or(&empty).values() {
        let mut read = Vec::new();
        for (port, conn) in cell["connections"].as_object().unwrap_or(&empty) {
            let ids = conn
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_u64).collect::<Vec<_>>())
                .unwrap_or_default();
            if cell["port_directions"][port] == "output" {
                for bit in ids {
                    net.driver.insert(bit, net.cells.len());
                }
            } else {
                for bit in &ids {
                    *net.fanout.entry(*bit).or_default() += 1;
                }
                read.extend(ids);
            }
        }
        net.cells.push(read);
    }
    for (name, wire) in module["netnames"].as_object().unwrap_or(&empty) {
        if wire["hide_name"] == 0 && valid(name) && !design.ports.contains_key(name) {
            net.wires.insert(name.clone(), bits(wire));
        }
    }
    Ok(net)
}

impl Netlist {
    fn cone(&self, start: &[Option<u64>]) -> (HashSet<u64>, usize, BTreeSet<u32>) {
        let mut seen: HashSet<u64> = start.iter().flatten().copied().collect();
        let mut stack: Vec<u64> = seen.iter().copied().collect();
        let mut cells = HashSet::new();
        let mut support = BTreeSet::new();
        while let Some(bit) = stack.pop() {
            if let Some(i) = self.inputs.get(&bit) {
                support.insert(*i);
            }
            if let Some(cell) = self.driver.get(&bit) {
                if cells.insert(*cell) {
                    for next in &self.cells[*cell] {
                        if seen.insert(*next) {
                            stack.push(*next);
                        }
                    }
                }
            }
        }
        (seen, cells.len(), support)
    }

    // Keep wires that could be a useful boundary: computed, observable,
    // and distinct from the interface and from each other.
    fn screen(&self, side: &str, manual: &BTreeSet<&str>, rejected: &mut Vec<Value>) -> Vec<Wire> {
        let observable = self
            .cone(&self.outputs.values().flatten().copied().collect::<Vec<_>>())
            .0;
        let mut first: BTreeMap<&[Option<u64>], &str> = BTreeMap::new();
        let mut kept = Vec::new();
        for (name, bits) in &self.wires {
            let reason = if manual.contains(name.as_str()) {
                "already an explicit cut".to_owned()
            } else if bits.iter().flatten().all(|b| self.inputs.contains_key(b)) {
                "only constants and input bits".to_owned()
            } else if self.outputs.values().any(|o| o == bits) {
                "alias of an output".to_owned()
            } else if !bits.iter().flatten().any(|b| observable.contains(b)) {
                "does not reach an output".to_owned()
            } else if let Some(other) = first.get(bits.as_slice()) {
                format!("alias of {other}")
            } else {
                first.insert(bits, name);
                let (cone, cells, support) = self.cone(bits);
                kept.push(Wire {
                    name: name.clone(),
                    bits: bits.clone(),
                    cone,
                    cells,
                    support,
                    fanout: bits
                        .iter()
                        .flatten()
                        .map(|b| self.fanout.get(b).copied().unwrap_or(0))
                        .sum(),
                    signature: String::new(),
                });
                continue;
            };
            rejected.push(json!({side: name, "reason": reason}));
        }
        kept.sort_by(|a, b| b.cells.cmp(&a.cells).then(a.name.cmp(&b.name)));
        for wire in kept.drain(WIRES.min(kept.len())..) {
            rejected.push(json!({side: wire.name, "reason": "over the simulated wire limit"}));
        }
        kept.sort_by(|a, b| a.name.cmp(&b.name));
        kept
    }
}

// A fixed generator, so every run proposes the same boundaries.
fn vectors(widths: &BTreeMap<String, usize>) -> Vec<Vector> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    (0..RANDOM + 2)
        .map(|i| {
            widths
                .iter()
                .map(|(name, width)| {
                    let value = (0..*width)
                        .map(|_| match i {
                            0 => '0',
                            1 => '1',
                            _ => char::from(b'0' + (next() >> 63) as u8),
                        })
                        .collect();
                    (name.clone(), value)
                })
                .collect()
        })
        .collect()
}

/// Evaluate named signals of the unoptimized flattened design, most
/// significant bit first, once per input vector.
pub(super) fn simulate(
    dir: &Path,
    tag: &str,
    stem: &str,
    design: &Design,
    inputs: &[Vector],
    show: &[&str],
) -> Result<Vec<Vector>> {
    let mut script = prefix(stem, design);
    for vector in inputs {
        script.push_str("eval");
        for (name, value) in vector {
            write!(script, " -set {name} {}'b{value}", value.len()).unwrap();
        }
        for name in show {
            write!(script, " -show {name}").unwrap();
        }
        script.push('\n');
    }
    let log = yosys(dir, &format!("{tag}_{stem}.ys"), script)?;
    let mut runs: Vec<Vector> = Vec::new();
    for line in log.lines() {
        if line.contains("Executing EVAL pass") {
            runs.push(Vector::new());
        } else if let Some((name, value)) = line
            .strip_prefix("Eval result: \\")
            .and_then(|l| l.strip_suffix('.'))
            .and_then(|l| l.split_once(" = "))
        {
            // Yosys prints a defined 32-bit value as a bare decimal.
            let value = match value.split_once('\'') {
                Some(v) => v.1.to_owned(),
                None => value
                    .parse::<u32>()
                    .map_or_else(|_| value.to_owned(), |v| format!("{v:032b}")),
            };
            if let Some(run) = runs.last_mut() {
                run.insert(name.to_owned(), value);
            }
        }
    }
    if runs.len() != inputs.len() || runs.iter().any(|r| r.len() != show.len()) {
        bail!("unexpected yosys eval report for {stem}")
    }
    Ok(runs)
}

/// An undefined output bit, such as a division by zero, is no evidence of a
/// difference.
pub(super) fn defined(run: &Vector) -> bool {
    run.values()
        .all(|v| v.bytes().all(|c| matches!(c, b'0' | b'1')))
}

// Record one value per vector for every wire. Returns the output values.
fn sign(
    dir: &Path,
    stem: &str,
    design: &Design,
    net: &Netlist,
    inputs: &[Vector],
    wires: &mut Vec<Wire>,
    rejected: &mut Vec<Value>,
) -> Result<Vec<Vector>> {
    let side = stem;
    let mut show: Vec<&str> = net.outputs.keys().map(String::as_str).collect();
    show.extend(wires.iter().map(|w| w.name.as_str()));
    let runs = simulate(dir, "discover_sim", stem, design, inputs, &show)?;
    for wire in wires.iter_mut() {
        for run in &runs {
            wire.signature.push_str(&run[&wire.name]);
            wire.signature.push(' ');
        }
    }
    wires.retain(|wire| {
        let mut values = wire.signature.split(' ');
        let head = values.next();
        let reason = if wire.signature.contains(|c| !matches!(c, '0' | '1' | ' ')) {
            "undefined bits in simulation"
        } else if values.all(|v| v.is_empty() || Some(v) == head) {
            "constant in simulation"
        } else {
            return true;
        };
        rejected.push(json!({side: wire.name, "reason": reason}));
        false
    });
    Ok(runs
        .into_iter()
        .map(|run| {
            run.into_iter()
                .filter(|(name, _)| net.outputs.contains_key(name))
                .collect()
        })
        .collect())
}

pub(super) fn discover(dir: &Path, gold: &Design, gate: &Design, manual: &[Cut]) -> Result<Found> {
    let mut found = Found::default();
    for (stem, design) in [("gold", gold), ("gate", gate)] {
        fs::write(dir.join(format!("{stem}.sv")), &design.sv).into_diagnostic()?;
    }
    let (a, b) = (load(dir, "gold", gold)?, load(dir, "gate", gate)?);
    if a.widths != b.widths {
        bail!("input widths differ")
    }
    let rejected = &mut found.rejected;
    let mut left = a.screen(
        "gold",
        &manual.iter().map(|c| c.gold.as_str()).collect(),
        rejected,
    );
    let mut right = b.screen(
        "gate",
        &manual.iter().map(|c| c.gate.as_str()).collect(),
        rejected,
    );
    let inputs = vectors(&a.widths);
    let x = sign(dir, "gold", gold, &a, &inputs, &mut left, rejected)?;
    let y = sign(dir, "gate", gate, &b, &inputs, &mut right, rejected)?;
    if let Some(i) =
        (0..inputs.len()).find(|i| x[*i] != y[*i] && defined(&x[*i]) && defined(&y[*i]))
    {
        found.mismatch = Some(json!({"inputs": inputs[i], "gold": x[i], "gate": y[i]}));
        return Ok(found);
    }
    // Equal width and equal values on every vector. Within such a class a
    // shared name decides first, then name order.
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut taken = BTreeSet::new();
    for (i, g) in left.iter().enumerate() {
        if let Some(j) = right
            .iter()
            .position(|h| h.name == g.name && h.signature == g.signature)
        {
            taken.insert(j);
            pairs.push((i, j));
        } else if right.iter().any(|h| h.name == g.name) {
            rejected.push(json!({"gold": g.name, "gate": g.name,
                "reason": "same name, different width or simulation signature"}));
        }
    }
    for (i, g) in left.iter().enumerate() {
        if pairs.iter().any(|p| p.0 == i) {
            continue;
        }
        match (0..right.len()).find(|j| !taken.contains(j) && right[*j].signature == g.signature) {
            Some(j) => {
                taken.insert(j);
                pairs.push((i, j));
            }
            None => rejected.push(json!({"gold": g.name,
                "reason": "no gate wire with equal width and simulation signature"})),
        }
    }
    for (j, h) in right.iter().enumerate() {
        if !taken.contains(&j) {
            rejected.push(json!({"gate": h.name,
                "reason": "no gold wire with equal width and simulation signature"}));
        }
    }
    // Rank by evidence and by how much logic the boundary hides.
    let key = |p: &(usize, usize)| {
        let (g, h) = (&left[p.0], &right[p.1]);
        (
            g.support != h.support,
            std::cmp::Reverse(g.cells.min(h.cells)),
            std::cmp::Reverse(g.fanout.min(h.fanout)),
            g.name != h.name,
            g.name.clone(),
        )
    };
    pairs.sort_by_key(key);
    let name = |p: &(usize, usize)| (left[p.0].name.clone(), right[p.1].name.clone());
    for p in pairs.drain(LIMIT.min(pairs.len())..) {
        let (gold, gate) = name(&p);
        rejected.push(json!({"gold": gold, "gate": gate, "reason": "over the boundary limit"}));
    }
    // A boundary follows everything in its cone in either design. Overlapping
    // or mutually dependent boundaries cannot be ordered, so the lower-ranked one goes.
    let before = |p: &(usize, usize), q: &(usize, usize)| {
        let inside = |w: &Wire, c: &Wire| w.bits.iter().flatten().any(|b| c.cone.contains(b));
        inside(&left[p.0], &left[q.0]) || inside(&right[p.1], &right[q.1])
    };
    let mut ordered = Vec::new();
    while !pairs.is_empty() {
        let free = (0..pairs.len())
            .find(|i| (0..pairs.len()).all(|j| j == *i || !before(&pairs[j], &pairs[*i])));
        match free {
            Some(i) => ordered.push(pairs.remove(i)),
            None => {
                let (gold, gate) = name(&pairs.pop().unwrap());
                rejected.push(json!({"gold": gold, "gate": gate,
                    "reason": "overlaps or is mutually dependent with a higher-ranked boundary"}));
            }
        }
    }
    for p in &ordered {
        let (g, h) = (&left[p.0], &right[p.1]);
        found.candidates.push(Candidate {
            cut: Cut {
                gold: g.name.clone(),
                gate: h.name.clone(),
            },
            info: json!({"gold": g.name, "gate": h.name, "width": g.bits.len(),
                "same_name": g.name == h.name, "equal_support": g.support == h.support,
                "support_bits": [g.support.len(), h.support.len()],
                "cone_cells": [g.cells, h.cells], "fanout": [g.fanout, h.fanout]}),
        });
    }
    Ok(found)
}
