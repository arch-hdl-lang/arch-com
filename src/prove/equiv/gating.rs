//! Clock gating. Compare a design with the same RTL after every clock gate
//! has been replaced by a wire, with the clock as a free input.
use super::{check_lean, output, run_check_multi, Args, Codegen, Direction, Item, MultiSource};
use crate::prove::{export_model, trace};
use arch::ast::{ModuleBodyItem as Body, ModuleDecl, ResetLevel, TypeExpr};
use miette::{bail, miette, IntoDiagnostic, Result, WrapErr};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

const TEMPLATE: &str = include_str!("../../../proofs/lean_yosys/Prove/Gating.lean.in");

fn sources(path: &Path) -> Result<Vec<PathBuf>> {
    if !path.is_dir() {
        return Ok(vec![path.to_owned()]);
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(path).into_diagnostic()? {
        let file = entry.into_diagnostic()?.path();
        if file.extension().is_some_and(|e| e == "arch") {
            files.push(file);
        }
    }
    files.sort();
    if files.is_empty() {
        bail!("no ARCH sources in {}", path.display())
    }
    Ok(files)
}

fn top<'a>(items: &'a [Item], requested: Option<&str>) -> Result<&'a ModuleDecl> {
    let mut children = BTreeSet::new();
    let mut modules = Vec::new();
    for item in items {
        if let Item::Module(m) = item {
            modules.push(m);
            for b in &m.body {
                if let Body::Inst(i) = b {
                    children.insert(i.module_name.name.as_str());
                }
            }
        }
    }
    modules.retain(|m| {
        requested.map_or_else(
            || !children.contains(m.name.name.as_str()),
            |t| t == m.name.name,
        )
    });
    match modules.as_slice() {
        [m] => Ok(*m),
        _ => bail!("expected one root module, use --top to select it"),
    }
}

// The emitted cell is a header followed by its latch or AND. Keep the header.
fn ungate(sv: &str, name: &str, input: &str, out: &str) -> Result<String> {
    let head = format!("module {name} (");
    let (Some(start), None) = (sv.find(&head), sv.match_indices(&head).nth(1)) else {
        bail!("expected one emitted module for clock gate {name}")
    };
    let ports = sv[start..]
        .find(");")
        .ok_or_else(|| miette!("malformed clock gate {name}"))?
        + start
        + 2;
    let end = sv[ports..]
        .find("endmodule")
        .ok_or_else(|| miette!("malformed clock gate {name}"))?
        + ports;
    Ok(format!(
        "{}\n  assign {out} = {input};\n{}",
        &sv[..ports],
        &sv[end..]
    ))
}

struct Model {
    inputs: Vec<String>,
    outputs: Vec<String>,
    registers: BTreeSet<String>,
    gated: usize,
}

fn export(dir: &Path, stem: &str, sv: &str, top: &str, clock: &str) -> Result<Model> {
    // clk2fflogic keeps the clock level, so a gate output is an ordinary net
    // whose edges the downstream registers observe.
    export_model(
        dir,
        stem,
        sv,
        &format!(
            "hierarchy -check -top {top}
setattr -set keep 1 w:*
prep -flatten -top {top}
check -assert
memory_map
select -write {stem}.regs t:$*ff* t:$dlatch* %u %x:+[Q] t:* %d
select -write {stem}.gated t:$*ff* w:{clock} %co1:+[CLK] %d
clk2fflogic
opt -keepdc"
        ),
    )
    .wrap_err(
        "Yosys could not export the free-clock model. A combinational path through a gated clock cannot be modelled",
    )?;
    let read = |ext: &str| fs::read_to_string(dir.join(format!("{stem}.{ext}"))).into_diagnostic();
    let mut model = Model {
        inputs: Vec::new(),
        outputs: Vec::new(),
        registers: BTreeSet::new(),
        gated: read("gated")?.lines().count(),
    };
    let mut wires = BTreeSet::new();
    for line in read("smt2")?.lines() {
        let Some(info) = line.strip_prefix("; yosys-smt2-") else {
            continue;
        };
        let mut parts = info.split_whitespace();
        let (Some(kind), Some(id)) = (parts.next(), parts.next()) else {
            continue;
        };
        match kind {
            "input" => model.inputs.push(id.to_owned()),
            "output" => model.outputs.push(id.to_owned()),
            "wire" => {
                wires.insert(id.to_owned());
            }
            "memory" => bail!("unexpected memory {id} in {stem} model"),
            _ => {}
        }
    }
    // Compare state by RTL name. Yosys temporaries have no stable name, and
    // a real register among them leaves the step unprovable, never unsound.
    for line in read("regs")?.lines() {
        let name = line.split_once('/').map_or(line, |p| p.1);
        let name = name.strip_prefix('\\').unwrap_or(name);
        if !name.contains('$') && wires.contains(name) {
            if name.contains(['«', '»']) {
                bail!("unsupported register name {name}")
            }
            model.registers.insert(name.to_owned());
        }
    }
    Ok(model)
}

// One Lean proposition over `s : Gate.State`. It is emitted inside
// parentheses that the text cannot close, so it stays a single term and
// cannot introduce a command, a variable or an assumption.
fn invariant(path: Option<&Path>) -> Result<String> {
    let Some(path) = path else {
        return Ok("  True".to_owned());
    };
    let text = fs::read_to_string(path)
        .into_diagnostic()
        .wrap_err("cannot read --invariant")?;
    let code: String = text
        .lines()
        .map(|l| l.split("--").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    let reject = |what: &str| -> Result<String> {
        bail!("--invariant must be one Lean proposition over s, found {what}")
    };
    if code.trim().is_empty() {
        return reject("nothing");
    }
    // Strings, block comments and character literals could hide a parenthesis.
    for token in ["\"", "/-", "-/", "'(", "')", "sorry"] {
        if code.contains(token) {
            return reject(&format!("`{token}`"));
        }
    }
    let (mut depth, mut quoted) = (0usize, false);
    for c in code.chars() {
        match c {
            '«' | '»' if quoted != (c == '«') => quoted = !quoted,
            '«' | '»' => return reject("a malformed name"),
            '(' if !quoted => depth += 1,
            ')' if !quoted => {
                let Some(d) = depth.checked_sub(1) else {
                    return reject("an unmatched `)`");
                };
                depth = d;
            }
            _ => {}
        }
    }
    if depth != 0 || quoted {
        return reject("an unmatched `(`");
    }
    let body: Vec<_> = code.lines().map(|l| format!("    {l}")).collect();
    Ok(format!("  (\n{}\n  )", body.join("\n")))
}

struct Design {
    name: String,
    clock: String,
    reset: String,
    high: bool,
    sv: String,
    plain: String,
    gates: usize,
}

fn compile(path: &Path, requested: Option<&str>) -> Result<Design> {
    let ms = MultiSource::from_files(&sources(path)?)?;
    let (ast, symbols, overloads) = run_check_multi(&ms)?;
    let m = top(&ast.items, requested)?;
    let gates: Vec<_> = ast
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Clkgate(c) => Some(c),
            _ => None,
        })
        .collect();
    // A gated clock that leaves the design is an output like any other.
    let inputs = || m.ports.iter().filter(|p| p.direction == Direction::In);
    let clocks: Vec<_> = inputs()
        .filter(|p| matches!(p.ty, TypeExpr::Clock(_)))
        .collect();
    let resets: Vec<_> = inputs()
        .filter_map(|p| match &p.ty {
            TypeExpr::Reset(_, level) => Some((p, *level == ResetLevel::High)),
            _ => None,
        })
        .collect();
    let ([clock], [(reset, high)]) = (clocks.as_slice(), resets.as_slice()) else {
        bail!("expected one clock and one reset input on {}", m.name.name)
    };
    let sv = Codegen::new(&symbols, &ast, overloads)
        .with_suppress_auto_sva(true)
        .generate_items(&ast.items);
    let mut plain = sv.clone();
    for g in &gates {
        let port = |dir| {
            g.ports
                .iter()
                .find(|p| matches!(p.ty, TypeExpr::Clock(_)) && p.direction == dir)
                .map(|p| p.name.name.as_str())
                .ok_or_else(|| miette!("clock gate {} needs clock ports", g.name.name))
        };
        plain = ungate(
            &plain,
            &g.name.name,
            port(Direction::In)?,
            port(Direction::Out)?,
        )?;
    }
    Ok(Design {
        name: m.name.name.clone(),
        clock: clock.name.name.clone(),
        reset: reset.name.name.clone(),
        high: *high,
        sv,
        plain,
        gates: gates.len(),
    })
}

pub(super) fn run(args: Args) -> Result<()> {
    let design = compile(&args.gate, args.top.as_deref()).wrap_err("invalid gated design")?;
    if design.gates == 0 {
        bail!("no clkgate in the gated design, nothing to compare")
    }
    // Without --gold the reference is the design with transparent gates.
    // That is the right claim only when gating is meant to be invisible.
    let reference = match &args.gold {
        Some(path) => {
            let gold = compile(path, args.top.as_deref()).wrap_err("invalid ungated design")?;
            if (&gold.name, &gold.clock, &gold.reset, gold.high)
                != (&design.name, &design.clock, &design.reset, design.high)
            {
                bail!("gold and gate need the same top, clock and reset")
            }
            gold.sv
        }
        None => design.plain.clone(),
    };
    let property = invariant(args.invariant.as_deref())?;
    let (_tmp, dir) = output(&args.lean_project, args.out_dir)?;
    let (name, clk) = (&design.name, &design.clock);
    let gate = export(&dir, "gate", &design.sv, name, clk).wrap_err("invalid gated design")?;
    let gold = export(&dir, "gold", &reference, name, clk).wrap_err("invalid ungated design")?;
    if gate.gated == 0 {
        bail!("no register is clocked from a clock gate, nothing to compare")
    }
    // A clock derived without a clkgate stays in both models. Only the
    // registers that the reference moves back to the clock port are compared
    // against an ungated form.
    if gold.gated >= gate.gated {
        bail!(
            "the reference has no fewer registers off the clock port than the gated design, nothing to compare"
        )
    }
    if gold.inputs != gate.inputs || gold.outputs != gate.outputs {
        bail!("gold and gate ports differ")
    }
    let registers: Vec<_> = gold.registers.intersection(&gate.registers).collect();
    if registers.is_empty() || gate.outputs.is_empty() {
        bail!("expected registers with common names and at least one output")
    }
    let same = |ids: &mut dyn Iterator<Item = &String>| {
        let all: Vec<_> = ids
            .map(|id| format!("Gold.«n_{id}» x = Gate.«n_{id}» y"))
            .collect();
        all.join(" ∧\n  ")
    };
    let lean = TEMPLATE
        .replace("@INVARIANT@", &property)
        .replace("@INPUTS@", &same(&mut gate.inputs.iter()))
        .replace("@REGISTERS@", &same(&mut registers.iter().copied()))
        .replace("@OUTPUTS@", &same(&mut gate.outputs.iter()))
        .replace("@CLOCK@", clk)
        .replace("@RESET@", &design.reset)
        .replace("@ACTIVE@", if design.high { "true" } else { "false" });
    let file = dir.join("Equiv.lean");
    fs::write(&file, lean).into_diagnostic()?;
    // The reachability search assumes one clocked model. This proof has two
    // free-clock models, so a failed step reports the raw assignment only.
    check_lean(
        &args.lean_project,
        &file,
        false,
        false,
        &trace::Plan::none(),
    )?;
    println!(
        "PROVED clock gating via Lean for {name}: {} gated register cells, {} registers and {} outputs \
equal to {} at every sample, for every clock waveform and input sequence, \
from equal register contents{}",
        gate.gated - gold.gated,
        registers.len(),
        gate.outputs.len(),
        if args.gold.is_some() {
            "the ungated reference"
        } else {
            "the same design without clock gates"
        },
        if args.invariant.is_some() {
            " that satisfy the invariant, which a reset edge establishes"
        } else {
            ""
        }
    );
    Ok(())
}
