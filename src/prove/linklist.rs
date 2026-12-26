use super::literal;
use arch::ast::{
    Direction, LinklistDecl, LinklistKind, ParamKind, ResetKind, ResetLevel, TypeExpr,
};
use miette::{bail, Result};

const TEMPLATE: &str = include_str!("../../proofs/lean_yosys/Prove/Linklist.lean.in");

/// A single-head queue: `insert_tail` and `delete_head` on a singly linked list.
pub(super) struct Shape {
    pub depth: u32,
    pub width: u32,
    low: bool,
    payload: String,
}

impl Shape {
    pub fn check(l: &LinklistDecl) -> Result<Self> {
        if !matches!(l.kind, LinklistKind::Singly) || !l.track_tail {
            bail!("arch prove supports `kind singly` linklists with `track tail: true`");
        }
        if l.params.iter().any(|p| p.name.name == "NUM_HEADS") {
            bail!("arch prove supports single-head linklists, without NUM_HEADS");
        }
        let ops: Vec<_> = l.ops.iter().map(|op| op.name.name.as_str()).collect();
        if ops != ["insert_tail", "delete_head"] {
            bail!(
                "arch prove supports linklists with exactly `op insert_tail` then `op delete_head`"
            );
        }
        let depth = l
            .params
            .iter()
            .find(|p| p.name.name == "DEPTH")
            .and_then(|p| p.default.as_ref())
            .and_then(literal)
            .filter(|d| d.is_power_of_two() && (4..=8).contains(d))
            .ok_or_else(|| miette::miette!("expected literal DEPTH of 4 or 8"))?;
        let Some((payload, width)) = l.params.iter().find_map(|p| match &p.kind {
            ParamKind::Type(TypeExpr::UInt(w)) if p.name.name == "DATA" => {
                Some((p.name.name.clone(), literal(w)))
            }
            _ => None,
        }) else {
            bail!("expected `param DATA: type = UInt<N>;`")
        };
        let Some(width) = width.filter(|w| (1..=64).contains(w)) else {
            bail!("expected literal UInt payload width in 1..=64");
        };
        let handle = depth.ilog2();
        let count = handle + 1;
        let mut low = false;
        let mut clocks = 0;
        for p in &l.ports {
            match (&p.name.name[..], &p.ty, p.direction) {
                ("clk", TypeExpr::Clock(_), Direction::In) => clocks += 1,
                ("rst", TypeExpr::Reset(kind, level), Direction::In) => {
                    if !matches!(kind, ResetKind::Sync) {
                        bail!("arch prove supports linklists with a synchronous reset");
                    }
                    low = matches!(level, ResetLevel::Low);
                }
                ("empty" | "full", TypeExpr::Bool, Direction::Out) => (),
                ("length", TypeExpr::UInt(w), Direction::Out) if literal(w) == Some(count) => (),
                (name, _, _) => bail!("unsupported linklist port {name}"),
            }
        }
        for name in ["rst", "empty", "full", "length"] {
            if !l.ports.iter().any(|p| p.name.name == name) {
                bail!("expected linklist port {name}")
            }
        }
        if clocks != 1 {
            bail!("expected one clock named clk")
        }
        let expect = |op: usize, ports: &[(&str, Direction, Option<u32>)]| -> Result<()> {
            let op = &l.ops[op];
            if op.latency != 2 || op.pipelined || op.ports.len() != ports.len() {
                bail!("unsupported ports or latency on op {}", op.name.name)
            }
            for (name, dir, bits) in ports {
                let ok = op.ports.iter().any(|p| {
                    p.name.name == *name
                        && p.direction == *dir
                        && match (&p.ty, bits) {
                            (TypeExpr::Bool, None) => true,
                            (TypeExpr::UInt(w), Some(0)) => literal(w) == Some(width),
                            (TypeExpr::UInt(w), Some(bits)) => literal(w) == Some(*bits),
                            (TypeExpr::Named(id), Some(0)) => id.name == payload,
                            _ => false,
                        }
                });
                if !ok {
                    bail!("unsupported or missing port {name} on op {}", op.name.name)
                }
            }
            Ok(())
        };
        // Width 0 stands for the payload type.
        expect(
            0,
            &[
                ("req_valid", Direction::In, None),
                ("req_ready", Direction::Out, None),
                ("req_data", Direction::In, Some(0)),
                ("resp_valid", Direction::Out, None),
                ("resp_handle", Direction::Out, Some(handle)),
            ],
        )?;
        expect(
            1,
            &[
                ("req_valid", Direction::In, None),
                ("req_ready", Direction::Out, None),
                ("resp_valid", Direction::Out, None),
                ("resp_data", Direction::Out, Some(0)),
            ],
        )?;
        Ok(Self {
            depth,
            width,
            low,
            payload,
        })
    }

    /// Yosys does not read type parameters, so fix the payload type in the
    /// emitted text. Nothing else in the module changes.
    pub fn specialize(&self, sv: &str) -> Result<String> {
        let name = &self.payload;
        let ty = format!("logic [{}:0]", self.width - 1);
        let mut out = String::new();
        let mut dropped = false;
        for line in sv.lines() {
            if line
                .trim_start()
                .starts_with(&format!("parameter type {name} "))
            {
                dropped = true;
                // The preceding parameter now ends the list.
                if !line.trim_end().ends_with(',') {
                    let end = out.trim_end().len();
                    if out[..end].ends_with(',') {
                        out.truncate(end - 1);
                        out.push('\n');
                    }
                }
                continue;
            }
            let mut rest = line;
            while let Some(i) = rest.find(name.as_str()) {
                let before = rest[..i].chars().next_back();
                let after = rest[i + name.len()..].chars().next();
                let word =
                    |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
                out.push_str(&rest[..i]);
                out.push_str(if word(before) || word(after) {
                    name
                } else {
                    &ty
                });
                rest = &rest[i + name.len()..];
            }
            out.push_str(rest);
            out.push('\n');
        }
        if !dropped {
            bail!("expected a payload type parameter in the emitted linklist")
        }
        Ok(out)
    }

    // Only numbers and fixed strings enter the Lean source.
    pub fn proof(&self) -> String {
        let d = self.depth;
        let handle = d.ilog2();
        let lookup = |mem: &str, index: &str| {
            let mut s = String::new();
            for i in 0..d - 1 {
                s.push_str(&format!("bif {index} == {i} then «n__{mem}[{i}]» s else "));
            }
            s + &format!("«n__{mem}[{}]» s", d - 1)
        };
        let mut nodes = String::new();
        for i in 1..d {
            nodes.push_str(&format!(
                "def node{i} (s : State) : Handle := next s (node{} s)\n",
                i - 1
            ));
        }
        nodes.push_str("def node (s : State) (i : Index) : Handle :=\n  ");
        for i in 0..d - 1 {
            nodes.push_str(&format!("bif i == {i} then node{i} s else "));
        }
        nodes.push_str(&format!("node{} s", d - 1));
        // Free entries, linked nodes and a slot awaiting its link never coincide.
        let mut items: Vec<(String, String)> = Vec::new();
        for j in 0..d {
            items.push((
                format!("(({j} : Index).ult (n__fl_cnt s))"),
                format!("freeSlot s {j}"),
            ));
        }
        for i in 0..d {
            items.push((
                format!("(({i} : Index).ult (linked s))"),
                format!("node{i} s"),
            ));
        }
        items.push(("inserting s".into(), "fresh s".into()));
        let mut distinct = Vec::new();
        for (x, a) in items.iter().enumerate() {
            for b in &items[x + 1..] {
                distinct.push(format!("(!({} && {}) || {} != {})", a.0, b.0, a.1, b.1));
            }
        }
        TEMPLATE
            .replace("@NEXT@", &lookup("next_mem", "h"))
            .replace("@DATA@", &lookup("data_mem", "h"))
            .replace("@FREE@", &lookup("fl_mem", "a"))
            .replace("@NODES@", &nodes)
            .replace("@DISTINCT@", &distinct.join(" &&\n  "))
            .replace("@HANDLE@", &handle.to_string())
            .replace("@COUNT@", &(handle + 1).to_string())
            .replace("@POW@", &(2 * d).to_string())
            .replace("@WIDTH@", &self.width.to_string())
            .replace("@DEPTH@", &d.to_string())
            .replace("@RESET@", if self.low { "!n_rst s" } else { "n_rst s" })
    }
}
