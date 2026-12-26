//! Print a run from its waveform: one row per signal, one column per cycle.

use std::collections::HashMap;

use super::{Assign, Model};

/// Signals printed before the rest are left to the waveform.
const ROWS: usize = 32;
/// Cycles printed, counted back from the last.
const CYCLES: usize = 12;

/// Signals of a yosys-smtbmc waveform and their value in every step. A signal
/// inside an instance is named by its path below the top module.
struct Wave {
    /// Name and width, in file order.
    signals: Vec<(String, u32)>,
    /// Bits of each signal, most significant first, per step.
    steps: Vec<HashMap<String, String>>,
}

fn wave(vcd: &str) -> Option<Wave> {
    let mut scopes: Vec<&str> = Vec::new();
    let mut ids: HashMap<&str, usize> = HashMap::new();
    let mut signals = Vec::new();
    let mut step_id = None;
    let mut now: Vec<Option<&str>> = Vec::new();
    let mut steps = Vec::new();
    // yosys-smtbmc sets `smt_step` once per step, and falls the clock in between.
    let mut stepped = false;
    let snapshot = |now: &[Option<&str>], signals: &[(String, u32)]| -> HashMap<String, String> {
        signals
            .iter()
            .zip(now)
            .filter_map(|((name, _), bits)| Some((name.clone(), (*bits)?.to_owned())))
            .collect()
    };
    for line in vcd.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["$scope", _, scope, ..] => scopes.push(scope),
            ["$upscope", ..] => {
                scopes.pop()?;
            }
            ["$var", "integer", _, id, "smt_step", ..] => step_id = Some(*id),
            ["$var", "wire", width, id, name, ..] if !scopes.is_empty() => {
                // A memory word is `mem<3>` here and `mem[3]` in the model.
                let name = name.replace('<', "[").replace('>', "]");
                let mut path = scopes[1..].to_vec();
                path.push(&name);
                ids.insert(id, signals.len());
                signals.push((path.join("."), width.parse().ok()?));
                now.push(None);
            }
            [time] if time.starts_with('#') => {
                if std::mem::take(&mut stepped) {
                    steps.push(snapshot(&now, &signals));
                }
            }
            [bits, id] if bits.starts_with('b') => {
                if Some(*id) == step_id {
                    stepped = true;
                } else if let Some(i) = ids.get(id) {
                    now[*i] = Some(&bits[1..]);
                }
            }
            [scalar] if scalar.starts_with(['0', '1', 'x', 'z']) => {
                if let Some(i) = ids.get(&scalar[1..]) {
                    now[*i] = Some(&scalar[..1]);
                }
            }
            _ => {}
        }
    }
    if stepped {
        steps.push(snapshot(&now, &signals));
    }
    (!steps.is_empty()).then_some(Wave { signals, steps })
}

fn shown(bits: &str, width: u32) -> String {
    if bits.contains(['x', 'z']) {
        return "x".to_owned();
    }
    if width <= 4 {
        return u8::from_str_radix(bits, 2).map_or_else(|_| format!("b{bits}"), |v| v.to_string());
    }
    // Any width, a nibble at a time from the low end.
    let digits: Vec<char> = bits.chars().rev().collect();
    let hex: String = digits
        .chunks(4)
        .rev()
        .filter_map(|c| {
            let nibble = c.iter().rev().fold(0, |v, b| v * 2 + u32::from(*b == '1'));
            char::from_digit(nibble, 16)
        })
        .collect();
    let hex = hex.trim_start_matches('0');
    format!("0x{}", if hex.is_empty() { "0" } else { hex })
}

/// The array and index of a name such as `ram.mem[3]`.
fn word(name: &str) -> Option<(&str, u32)> {
    let (base, index) = name.strip_suffix(']')?.rsplit_once('[')?;
    Some((base, index.parse().ok()?))
}

/// Memory words of the top module by state field. The model leaves them out,
/// as a constraint file cannot address a name with brackets.
fn words<'a>(smt: &'a str, top: &str) -> HashMap<u32, &'a str> {
    let named = format!("(define-fun |{top}_n ");
    let field = format!("(|{top}#");
    smt.lines()
        .filter_map(|line| {
            let (name, body) = line.strip_prefix(&named)?.split_once("| ((state ")?;
            word(name)?;
            let index = body.rsplit_once(&field)?.1.strip_suffix("| state))")?;
            Some((index.parse().ok()?, name))
        })
        .collect()
}

/// Inputs of the top module other than its clocks, in model order, and the clocks.
fn inputs(smt: &str) -> (Vec<&str>, Vec<&str>) {
    let top = smt
        .rfind("; yosys-smt2-module ")
        .map_or(smt, |at| &smt[at..]);
    let named = |tag: &'static str| {
        top.lines()
            .filter_map(move |l| l.strip_prefix(tag)?.split_whitespace().next())
    };
    let clocks: Vec<&str> = named("; yosys-smt2-clock ").collect();
    let inputs = named("; yosys-smt2-input ")
        .filter(|n| !clocks.contains(n))
        .collect();
    (inputs, clocks)
}

/// The run in `vcd` up to `cycle` as text: the inputs of the design, then the
/// signals Lean named in its counterexample, by any name the model has, then
/// the other signals at the top of the design. `None` when the waveform
/// cannot be read.
pub(super) fn table(
    vcd: &str,
    smt: &str,
    model: &Model,
    assigns: &[Assign],
    cycle: u32,
) -> Option<String> {
    let mut wave = wave(vcd)?;
    // yosys-smtbmc closes the file with one more step that changes nothing.
    let last = cycle as usize + 1;
    if wave.steps.len() < last {
        return None;
    }
    wave.steps.truncate(last);
    let width: HashMap<&str, u32> = wave.signals.iter().map(|(n, w)| (n.as_str(), *w)).collect();
    let mut rows: Vec<&str> = Vec::new();
    let (ports, clocks) = inputs(smt);
    for name in ports {
        if width.contains_key(name) && !rows.contains(&name) {
            rows.push(name);
        }
    }
    let mut inputs = rows.len();
    let mut hidden = 0;
    let words = words(smt, &model.top);
    let mut fields: Vec<u32> = assigns.iter().map(|a| a.field).collect();
    fields.sort_unstable();
    fields.dedup();
    for field in fields {
        // Prefer a name at the top of the design to one inside an instance.
        let mut names: Vec<&str> = model
            .aliases
            .iter()
            .filter(|a| a.1 == field)
            .map(|a| a.0.as_str())
            .chain(model.fields.get(&field).map(|n| n.name.as_str()))
            .chain(words.get(&field).copied())
            .filter(|n| width.contains_key(n) && !clocks.contains(n))
            .collect();
        if model
            .fields
            .get(&field)
            .is_some_and(|n| clocks.contains(&n.name.as_str()))
        {
            continue;
        }
        names.sort_by_key(|n| n.matches('.').count());
        match names.first() {
            Some(name) => {
                if !names.iter().any(|n| rows.contains(n)) {
                    rows.push(name);
                }
            }
            None => hidden += 1,
        }
    }
    let first = wave.steps.len().saturating_sub(CYCLES);
    let cells = |name: &str| -> Vec<String> {
        wave.steps[first..]
            .iter()
            .map(|step| {
                step.get(name)
                    .map_or_else(|| "?".to_owned(), |bits| shown(bits, width[name]))
            })
            .collect()
    };
    // Neighbouring words of one array that print alike share a row.
    let mut words: Vec<(&str, u32, &str)> = rows[inputs..]
        .iter()
        .filter_map(|n| word(n).map(|(base, index)| (base, index, *n)))
        .collect();
    words.sort_unstable();
    let mut labels: HashMap<&str, String> = HashMap::new();
    let mut at = 0;
    while at < words.len() {
        let (base, low, name) = words[at];
        let mut end = at;
        while words.get(end + 1).is_some_and(|next| {
            next.0 == base && next.1 == words[end].1 + 1 && cells(next.2) == cells(name)
        }) {
            end += 1;
        }
        if end > at {
            labels.insert(name, format!("{base}[{low}..{}]", words[end].1));
            let merged: Vec<&str> = words[at + 1..=end].iter().map(|w| w.2).collect();
            rows.retain(|n| !merged.contains(n));
        }
        at = end + 1;
    }
    // A register can live in a field a Yosys pass renamed, under its own net.
    let named = rows.len();
    for (name, _) in &wave.signals {
        let name = name.as_str();
        if !name.contains(['.', '$']) && !clocks.contains(&name) && !rows.contains(&name) {
            rows.push(name);
        }
    }
    // Drop those first, then inputs, when the design has many signals.
    let excess = rows.len().saturating_sub(ROWS);
    let others = excess.min(rows.len() - named);
    rows.truncate(rows.len() - others);
    let cut = (excess - others).min(inputs);
    rows.drain(inputs - cut..inputs);
    inputs -= cut;
    let mut grid = vec![vec!["cycle".to_owned()]];
    grid[0].extend((first..wave.steps.len()).map(|c| c.to_string()));
    for name in &rows {
        let mut row = vec![labels.get(name).cloned().unwrap_or((*name).to_owned())];
        row.extend(cells(name));
        grid.push(row);
    }
    let columns = grid[0].len();
    let wide: Vec<usize> = (0..columns)
        .map(|c| grid.iter().map(|r| r[c].len()).max().unwrap_or(0))
        .collect();
    let mut out = String::new();
    for (at, row) in grid.iter().enumerate() {
        // Inputs come first, then state.
        if at == inputs + 1 && inputs > 0 {
            out += "    --\n";
        }
        let mut line = format!("    {:<w$}", row[0], w = wide[0]);
        for (cell, w) in row.iter().zip(&wide).skip(1) {
            line += &format!("  {cell:>w$}");
        }
        out += line.trim_end();
        out.push('\n');
    }
    let mut notes = Vec::new();
    if first > 0 {
        notes.push(format!("cycles before {first} are in the waveform"));
    }
    if cut + others > 0 {
        notes.push(format!("{} more signals are in the waveform", cut + others));
    }
    if hidden > 0 {
        notes.push(format!(
            "{hidden} state field{} Lean named {} no name in the design",
            if hidden == 1 { "" } else { "s" },
            if hidden == 1 { "has" } else { "have" }
        ));
    }
    if !notes.is_empty() {
        out += &format!("    {}\n", notes.join("; "));
    }
    Some(out.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::super::{nets, Value};
    use super::*;

    const VCD: &str = "\
$var integer 32 t smt_step $end
$var event 1 ! smt_clock $end
$scope module Top $end
$var wire 1 n6 busy $end
$var wire 1 n0 clk $end
$var wire 8 n1 data $end
$var wire 2 n2 phase $end
$var wire 1 n3 rst $end
$scope module worker $end
$var wire 1 n4 rst $end
$var wire 136 n5 word $end
$upscope $end
$upscope $end
$enddefinitions $end
#0
1!
b00000000000000000000000000000000 t
b1 n0
b1 n6
b11111111 n1
b11 n2
b1 n3
b0 n4
b0000000100000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000010100101 n5
#5
b0 n0
#10
1!
b00000000000000000000000000000001 t
b1 n0
b00001010 n1
b00 n2
b0 n3
#15
b0 n0
#20
1!
b00000000000000000000000000000010 t
b1 n0
b10 n2
";

    const SMT: &str = "\
; yosys-smt2-module Sub
; yosys-smt2-input hidden 1
; yosys-smt2-module Top
(declare-sort |Top_s| 0)
; yosys-smt2-input clk 1
; yosys-smt2-clock clk posedge
; yosys-smt2-input data 8
; yosys-smt2-input rst 1
(declare-fun |Top#0| (|Top_s|) (_ BitVec 2)) ; \\phase
(define-fun |Top_n phase| ((state |Top_s|)) (_ BitVec 2) (|Top#0| state))
(declare-fun |Top#1| (|Top_s|) (_ BitVec 1)) ; $auto$1
(declare-fun |Top#2| (|Top_s|) (_ BitVec 136)) ; \\worker.word
(define-fun |Top_n worker.word| ((state |Top_s|)) (_ BitVec 136) (|Top#2| state))
";

    // The waveform spells a memory word `mem<3>`; the model spells it `mem[3]`.
    #[test]
    fn prints_memory_words_and_merges_equal_neighbours() {
        let mut smt = "; yosys-smt2-module Top\n; yosys-smt2-input rst 1\n".to_owned();
        let mut vcd = "$var integer 32 t smt_step $end\n$scope module Top $end\n\
            $var wire 1 n0 rst $end\n$scope module ram $end\n"
            .to_owned();
        for word in 0..4 {
            smt += &format!(
                "(declare-fun |Top#{word}| (|Top_s|) (_ BitVec 8)) ; \\ram.mem[{word}]\n\
                 (define-fun |Top_n ram.mem[{word}]| ((state |Top_s|)) (_ BitVec 8) \
                 (|Top#{word}| state))\n"
            );
            vcd += &format!("$var wire 8 m{word} mem<{word}> $end\n");
        }
        vcd += "$upscope $end\n$upscope $end\n$enddefinitions $end\n\
            #0\nb0 t\n1n0\nb0 m0\nb0 m1\nb0 m2\nb0 m3\n#5\n#10\nb1 t\n0n0\nb11111111 m2\n#15\n";
        let assigns: Vec<Assign> = (0..4)
            .map(|field| Assign {
                field,
                back: 0,
                value: Value::Bool(false),
            })
            .collect();
        let text = table(&vcd, &smt, &nets(&smt).unwrap(), &assigns, 1).unwrap();
        let rows: Vec<Vec<&str>> = text
            .lines()
            .map(|l| l.split_whitespace().collect())
            .collect();
        assert_eq!(
            rows,
            [
                vec!["cycle", "0", "1"],
                vec!["rst", "1", "0"],
                vec!["--"],
                vec!["ram.mem[0..1]", "0x0", "0x0"],
                vec!["ram.mem[2]", "0x0", "0xff"],
                vec!["ram.mem[3]", "0x0", "0x0"],
            ]
        );
    }

    #[test]
    fn prints_inputs_and_named_state_per_cycle() {
        let model = nets(SMT).unwrap();
        let assigns = [
            Assign {
                field: 0,
                back: 0,
                value: Value::Bool(false),
            },
            Assign {
                field: 1,
                back: 0,
                value: Value::Bool(true),
            },
            Assign {
                field: 2,
                back: 0,
                value: Value::Bool(true),
            },
        ];
        let text = table(VCD, SMT, &model, &assigns, 2).unwrap();
        let wide = format!("0x1{}a5", "0".repeat(30));
        let rows: Vec<Vec<&str>> = text
            .lines()
            .map(|l| l.split_whitespace().collect())
            .collect();
        assert_eq!(
            rows,
            [
                vec!["cycle", "0", "1", "2"],
                vec!["data", "0xff", "0xa", "0xa"],
                vec!["rst", "1", "0", "0"],
                vec!["--"],
                vec!["phase", "3", "0", "2"],
                vec!["worker.word", &wide, &wide, &wide],
                vec!["busy", "1", "1", "1"],
                "1 state field Lean named has no name in the design"
                    .split(' ')
                    .collect(),
            ]
        );
        // Values are right-aligned under their cycle.
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].starts_with("    cycle "));
        assert!([1, 2, 4, 5, 6]
            .iter()
            .all(|i| lines[*i].len() == lines[0].len()));
        // The file ends with a step that repeats the last.
        let closed = format!("{VCD}#30\n1!\nb00000000000000000000000000000011 t\n");
        assert_eq!(table(&closed, SMT, &model, &assigns, 2).unwrap(), text);
        assert!(table(VCD, SMT, &model, &assigns, 3).is_none());
        assert!(table("$enddefinitions $end\n", SMT, &model, &assigns, 2).is_none());
    }

    #[test]
    fn leaves_a_long_or_wide_run_to_the_waveform() {
        let mut vcd = "$var integer 32 t smt_step $end\n$scope module Top $end\n".to_owned();
        let mut smt = "; yosys-smt2-module Top\n".to_owned();
        for i in 0..40 {
            vcd += &format!("$var wire 1 n{i} in{i} $end\n");
            smt += &format!("; yosys-smt2-input in{i} 1\n");
        }
        vcd += "$var wire 2 n40 phase $end\n$upscope $end\n";
        smt += "(declare-fun |Top#0| (|Top_s|) (_ BitVec 2)) ; \\phase\n\
                (define-fun |Top_n phase| ((state |Top_s|)) (_ BitVec 2) (|Top#0| state))\n";
        for step in 0..15 {
            vcd += &format!("#{}\nb{step:b} t\n", step * 10);
            for i in 0..40 {
                vcd += &format!("b1 n{i}\n");
            }
            vcd += &format!("b{:02b} n40\n", step % 4);
        }
        let assigns = [Assign {
            field: 0,
            back: 0,
            value: Value::Bool(true),
        }];
        let text = table(&vcd, &smt, &nets(&smt).unwrap(), &assigns, 14).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let cells = |l: &str| l.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        // The last 12 cycles, the first 31 inputs and the state.
        let mut head = vec!["cycle".to_owned()];
        head.extend((3..15).map(|c| c.to_string()));
        assert_eq!(cells(lines[0]), head);
        assert_eq!(lines.len(), 1 + 31 + 1 + 1 + 1);
        assert!(lines[31].trim_start().starts_with("in30 "));
        assert_eq!(lines[32].trim(), "--");
        assert_eq!(cells(lines[33])[..3], ["phase", "3", "0"]);
        assert_eq!(
            lines[34].trim(),
            "cycles before 3 are in the waveform; 9 more signals are in the waveform"
        );
    }
}
