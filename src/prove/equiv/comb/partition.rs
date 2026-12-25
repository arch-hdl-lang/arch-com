//! Local obligations form a DAG. Only input equalities appear in the public
//! theorem. A cut may depend on earlier cuts, never itself or a later cut.
use super::*;
use crate::prove::trace;

const COMMON: &str = include_str!("../../../../proofs/lean_yosys/Prove/Partition.lean.in");
const PRODUCE: &str = include_str!("../../../../proofs/lean_yosys/Prove/ProduceLRAT.lean.in");

#[derive(Clone)]
pub(super) struct Cut {
    pub gold: String,
    pub gate: String,
}

pub(super) fn cuts(names: &[String], design: &Design) -> Result<Vec<Cut>> {
    let mut left = BTreeSet::new();
    let mut right = BTreeSet::new();
    let mut pairs = vec![];
    for pair in names {
        let (gold, gate) = pair.split_once('=').unwrap_or((pair, pair));
        for id in [gold, gate] {
            if !valid(id) || design.ports.contains_key(id) {
                bail!("--cut expects internal signal names, got {id:?}")
            }
        }
        if !left.insert(gold) || !right.insert(gate) {
            bail!("duplicate --cut mapping {pair}")
        }
        pairs.push(Cut {
            gold: gold.into(),
            gate: gate.into(),
        });
    }
    Ok(pairs)
}

// Preserve the requested internal signals in the actual models. The SAT
// benchmark can use exactly these same scripts up to write_smt2.
pub(super) fn lowering(names: &[&str]) -> (String, String) {
    if names.is_empty() {
        return (String::new(), String::new());
    }
    let mut keep = String::new();
    let mut hide = String::from(" w:*");
    for name in names {
        writeln!(
            keep,
            "select -assert-count 1 w:{name}\nsetattr -set keep 1 w:{name}"
        )
        .unwrap();
        write!(hide, " w:{name} %d").unwrap();
    }
    // Bring widened operations back to the cut width so the corresponding
    // expression can be abstracted without optimizing don't-care values.
    keep.push_str("wreduce -keepdc\n");
    (keep, hide)
}

struct Builder {
    params: String,
    args: String,
    links: String,
    proved: String,
    abstract_links: String,
    body: String,
    count: usize,
    roles: Vec<Option<usize>>,
}

impl Builder {
    fn local(&mut self, label: &str, goal: &str) -> String {
        let i = self.count;
        self.count += 1;
        self.roles.push(None);
        writeln!(
            self.body,
            r#"theorem part_{i} {}{} :
    {goal} := by
  cases x
  cases y
  trace "Partition {i}: {label}"
  unfold_circuits
{}  all_goals @CERT@
"#,
            self.params, self.links, self.abstract_links
        )
        .unwrap();
        format!("(part_{i} {}{})", self.args, self.proved)
    }

    fn cut(&mut self, i: usize, cut: &Cut) {
        let goal = format!("Gold.n_{} x = Gate.n_{} y", cut.gold, cut.gate);
        let term = self.local(&format!("cut {}={}", cut.gold, cut.gate), &goal);
        *self.roles.last_mut().unwrap() = Some(i);
        writeln!(
            self.body,
            "theorem cut_{i} {} :\n    {goal} :=\n  {term}\n",
            self.params
        )
        .unwrap();
        write!(self.links, "\n    (link{i} : {goal})").unwrap();
        write!(self.proved, " (cut_{i} {})", self.args).unwrap();
        // Abstract consumers before their dependencies.
        self.abstract_links = format!("  all_goals abstract_cut link{i}\n{}", self.abstract_links);
    }

    fn output(&mut self, id: &str, goal: &str, width: u32, chunk: u32) {
        let proof = if width <= chunk {
            self.local(id, goal)
        } else {
            let mut slices = Vec::new();
            for start in (0..width).step_by(chunk as usize) {
                let len = chunk.min(width - start);
                let eq = format!("(Gold.n_{id} x).extractLsb' {start} {len} = (Gate.n_{id} y).extractLsb' {start} {len}");
                slices.push(self.local(&format!("{id}[{}:{start}]", start + len - 1), &eq));
            }
            let mut chain = String::from("(fun i lo hi => by omega)");
            for term in slices.iter().rev() {
                chain = format!("(cover {term}\n      {chain})");
            }
            format!("BitVec.eq_of_getLsbD_eq fun i hi =>\n    {chain} i (Nat.zero_le _) hi")
        };
        writeln!(
            self.body,
            "theorem output_{id} {} :\n    {goal} :=\n  {proof}\n",
            self.params
        )
        .unwrap();
    }
}

/// Local obligations and their composition, before a proof mode is chosen.
pub(super) struct Script {
    template: String,
    /// For each local obligation, the cut it proves, if any.
    pub roles: Vec<Option<usize>>,
}

pub(super) fn script(
    design: &Design,
    widths: &BTreeMap<String, u32>,
    cuts: &[Cut],
    chunk: u32,
) -> Script {
    let (params, args_for, goals) = interface(design);
    let mut builder = Builder {
        params,
        args: args_for,
        links: String::new(),
        proved: String::new(),
        abstract_links: String::new(),
        body: String::new(),
        count: 0,
        roles: Vec::new(),
    };
    for (i, cut) in cuts.iter().enumerate() {
        builder.cut(i, cut);
    }
    for (id, eq) in &goals {
        builder.output(id, eq, widths[*id], chunk);
    }
    Script {
        template: assemble(
            &builder.params,
            &builder.args,
            &goals,
            format!("{COMMON}\n@PRODUCER@\n{}", builder.body),
        ),
        roles: builder.roles,
    }
}

impl Script {
    // Generate and replay exactly the same statements and composition proof.
    // The replay file contains neither the solver tactic nor its implementation.
    pub(super) fn render(&self, dir: &Path, generate: bool) -> (String, usize) {
        let mut text = String::new();
        let mut count = 0;
        let mut pieces = self.template.split("@CERT@");
        text.push_str(pieces.next().unwrap());
        for (i, tail) in pieces.enumerate() {
            let path = format!("part_{i}.lrat");
            if generate {
                write!(text, "produce_lrat \"{path}\"").unwrap();
            } else if dir.join(&path).is_file() {
                count += 1;
                write!(text, "bv_check \"{path}\"").unwrap();
            } else {
                // No SAT call for goals closed by definitional equality or normalization.
                text.push_str("bv_normalize");
            }
            text.push_str(tail);
        }
        (
            text.replace("@PRODUCER@", if generate { PRODUCE } else { "" }),
            count,
        )
    }
}

pub(super) fn verify(
    args: &Args,
    dir: &Path,
    design: &Design,
    widths: &BTreeMap<String, u32>,
    cuts: &[Cut],
    plan: &trace::Plan,
) -> Result<()> {
    let script = script(design, widths, cuts, args.partition_bits.unwrap_or(4));
    let generator = dir.join("Generate.lean");
    fs::write(&generator, script.render(dir, true).0).into_diagnostic()?;
    check_lean(&args.lean_project, &generator, false, false, plan).wrap_err(
        "partition proof failed (a cut obligation can be stronger than output equivalence)",
    )?;
    let (replay, count) = script.render(dir, false);
    let file = dir.join("Equiv.lean");
    fs::write(&file, replay).into_diagnostic()?;
    check_lean(&args.lean_project, &file, false, false, plan)?;
    println!("Checked {} partitions ({} matched cuts, {count} LRAT certificates), composed by Equiv.combinational",script.roles.len(),cuts.len());
    Ok(())
}
