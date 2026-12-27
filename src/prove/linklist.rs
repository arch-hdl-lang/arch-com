use super::literal;
use arch::ast::{
    Direction, LinklistDecl, LinklistKind, ParamKind, ResetKind, ResetLevel, TypeExpr,
};
use miette::{bail, Result};

/// Bits in a slot handle and in the free count, as the emitted RTL sizes them.
fn widths(depth: u32) -> (u32, u32) {
    (
        depth.next_power_of_two().ilog2(),
        (depth + 1).next_power_of_two().ilog2(),
    )
}

/// Largest depth measured to prove at the widest payload (150 to 200 s of
/// CPU time and 5 GB at depth 128, width 64). See doc/arch_prove.md.
const MAX_DEPTH: u32 = 128;

/// Depth limit for a queue that shares its pool with `alloc` and `free`.
/// Its proof still writes out every node and every pair of slot owners, and
/// the held handles add a case per slot. Depth 12 took 117 s of CPU time;
/// depth 16 proved too, in 333 s, which leaves little of the 600 s solver
/// budget on a busy machine. See doc/arch_prove.md.
const MAX_POOL_DEPTH: u32 = 12;

/// Most queues on one pool: each proof run covers every head in one solver call.
const MAX_HEADS: u32 = 8;

const TEMPLATE: &str = include_str!("../../proofs/lean_yosys/Prove/Linklist.lean.in");
const STACK_TEMPLATE: &str = include_str!("../../proofs/lean_yosys/Prove/LinklistStack.lean.in");
const MULTI_TEMPLATE: &str = include_str!("../../proofs/lean_yosys/Prove/LinklistMulti.lean.in");
const POOL_TEMPLATE: &str = include_str!("../../proofs/lean_yosys/Prove/LinklistPool.lean.in");

/// A queue: `insert_tail` and `delete_head` on a singly linked list, alone,
/// after `alloc` and `free` on the same pool, or as several queues on one pool.
/// Or a stack: `insert_head` and `delete_head`.
pub(super) struct Shape {
    pub depth: u32,
    pub width: u32,
    /// 1 for a single queue, else `NUM_HEADS`.
    pub heads: u32,
    /// The list also declares `alloc` and `free`.
    pub pool: bool,
    /// `insert_head` in place of `insert_tail`: last in, first out.
    pub stack: bool,
    low: bool,
    payload: String,
}

impl Shape {
    pub fn check(l: &LinklistDecl) -> Result<Self> {
        if !matches!(l.kind, LinklistKind::Singly) {
            bail!("arch prove supports `kind singly` linklists");
        }
        let heads = match l.params.iter().find(|p| p.name.name == "NUM_HEADS") {
            None => 1,
            Some(p) => {
                let heads = p
                    .default
                    .as_ref()
                    .and_then(literal)
                    .filter(|k| (2..=MAX_HEADS).contains(k) && k.is_power_of_two());
                // A request for a head past the last one would index outside
                // the head registers, which the emitted RTL leaves undefined.
                heads.ok_or_else(|| {
                    miette::miette!(
                        "expected literal NUM_HEADS that is a power of two in 2..={MAX_HEADS}"
                    )
                })?
            }
        };
        let ops: Vec<_> = l.ops.iter().map(|op| op.name.name.as_str()).collect();
        let pool = ops == ["alloc", "free", "insert_tail", "delete_head"];
        if pool && heads > 1 {
            bail!("arch prove supports `op alloc` and `op free` on single-head linklists only");
        }
        let stack = ops == ["insert_head", "delete_head"];
        if stack && heads > 1 {
            bail!("arch prove supports `op insert_head` on single-head linklists only");
        }
        if !pool && !stack && ops != ["insert_tail", "delete_head"] {
            bail!(
                "arch prove supports linklists with exactly `op insert_tail` then `op delete_head`, \
                 alone or after `op alloc` then `op free`, or with exactly `op insert_head` then \
                 `op delete_head`"
            );
        }
        // A stack never reads its tail register.
        if !stack && !l.track_tail {
            bail!("arch prove supports a linklist queue with `track tail: true`");
        }
        let max_depth = if pool { MAX_POOL_DEPTH } else { MAX_DEPTH };
        let depth = l
            .params
            .iter()
            .find(|p| p.name.name == "DEPTH")
            .and_then(|p| p.default.as_ref())
            .and_then(literal)
            .ok_or_else(|| miette::miette!("expected literal DEPTH in 2..={max_depth}"))?;
        if depth < 2 {
            bail!("expected literal DEPTH in 2..={max_depth}: one slot has no handle bits");
        }
        if depth > max_depth {
            if pool {
                bail!(
                    "expected literal DEPTH in 2..={max_depth}: the proof writes out every \
                     node and slot pair, and larger depths are outside the measured solver budget"
                );
            }
            bail!(
                "expected literal DEPTH in 2..={max_depth}: the solver reads every memory \
                 word, and no larger depth has been measured to prove"
            );
        }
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
        let (handle, count) = widths(depth);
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
            let latency = match op.name.name.as_str() {
                "alloc" | "free" => 1,
                _ => 2,
            };
            // With several heads each queue op also names its head.
            let index = usize::from(heads > 1);
            if op.latency != latency || op.pipelined || op.ports.len() != ports.len() + index {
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
            let head = op.ports.iter().any(|p| {
                p.name.name == "req_head_idx"
                    && p.direction == Direction::In
                    && matches!(&p.ty, TypeExpr::UInt(w) if literal(w) == Some(heads.ilog2()))
            });
            if heads > 1 && !head {
                bail!(
                    "unsupported or missing port req_head_idx on op {}",
                    op.name.name
                )
            }
            Ok(())
        };
        // Width 0 stands for the payload type.
        let queue = if pool { 2 } else { 0 };
        if pool {
            expect(
                0,
                &[
                    ("req_valid", Direction::In, None),
                    ("req_ready", Direction::Out, None),
                    ("resp_valid", Direction::Out, None),
                    ("resp_handle", Direction::Out, Some(handle)),
                ],
            )?;
            expect(
                1,
                &[
                    ("req_valid", Direction::In, None),
                    ("req_ready", Direction::Out, None),
                    ("req_handle", Direction::In, Some(handle)),
                ],
            )?;
        }
        expect(
            queue,
            &[
                ("req_valid", Direction::In, None),
                ("req_ready", Direction::Out, None),
                ("req_data", Direction::In, Some(0)),
                ("resp_valid", Direction::Out, None),
                ("resp_handle", Direction::Out, Some(handle)),
            ],
        )?;
        expect(
            queue + 1,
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
            heads,
            pool,
            stack,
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
        let lookup = |mem: &str, index: &str, cast: &str| {
            let mut s = String::new();
            for i in 0..d - 1 {
                s.push_str(&format!(
                    "bif {index} == {i} then {cast} («n__{mem}[{i}]» s) else "
                ));
            }
            s + &format!("{cast} («n__{mem}[{}]» s)", d - 1)
        };
        if self.pool {
            return self.pool_proof(&lookup);
        }
        if self.heads > 1 {
            return self.multi_proof(&lookup);
        }
        let template = if self.stack { STACK_TEMPLATE } else { TEMPLATE };
        self.fill(
            template
                .replace("@NEXT@", &lookup("next_mem", "h", "handle"))
                .replace("@DATA@", &lookup("data_mem", "h", "word"))
                .replace("@FREE@", &lookup("fl_mem", "a", "handle")),
        )
    }

    /// The proof for several queues on one pool. Each queue has its own head,
    /// tail and length register, selected by a head index.
    fn multi_proof(&self, lookup: &dyn Fn(&str, &str, &str) -> String) -> String {
        let k = self.heads;
        let bits = k.ilog2();
        let (_, count) = widths(self.depth);
        let sum = count + bits + 1;
        let per_head = |reg: &str, cast: &str| {
            let mut s = String::new();
            for i in 0..k - 1 {
                s.push_str(&format!(
                    "bif a == {i} then {cast} («n__{reg}[{i}]» s) else "
                ));
            }
            s + &format!("{cast} («n__{reg}[{}]» s)", k - 1)
        };
        let total = (0..k)
            .map(|i| format!("(«n__length_r[{i}]» s).setWidth {sum}"))
            .collect::<Vec<_>>()
            .join(" + ");
        let raw = if bits == 1 { "Bool" } else { "Head" };
        let cast = if bits == 1 { "BitVec.ofBool x" } else { "x" };
        self.fill(
            MULTI_TEMPLATE
                .replace("@NEXT@", &lookup("next_mem", "h", "handle"))
                .replace("@DATA@", &lookup("data_mem", "h", "word"))
                .replace("@FREE@", &lookup("fl_mem", "a", "handle"))
                .replace("@HD@", &per_head("head_r", "handle"))
                .replace("@TL@", &per_head("tail_r", "handle"))
                .replace("@LEN@", &per_head("length_r", ""))
                .replace("@SUM@", &total)
                .replace("@KRAW@", raw)
                .replace("@KCAST@", cast)
                .replace("@KW@", &bits.to_string())
                .replace("@SUMW@", &sum.to_string())
                .replace("@HEADS@", &k.to_string()),
        )
    }

    /// The proof for a queue that shares its pool with `alloc` and `free`.
    /// A handle held through `alloc` is one more kind of slot owner.
    fn pool_proof(&self, lookup: &dyn Fn(&str, &str, &str) -> String) -> String {
        let d = self.depth;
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
        let chain = |each: &dyn Fn(u32) -> String| {
            let mut s = String::new();
            for v in 0..d - 1 {
                s.push_str(&format!("bif h == {v} then {} else ", each(v)));
            }
            s + &each(d - 1)
        };
        let population: Vec<String> = (0..d).map(|v| format!("bit (a.getLsbD {v})")).collect();
        let mut distinct: Vec<String> = items
            .iter()
            .map(|(guard, handle)| format!("(!{guard} || inPool ({handle}))"))
            .collect();
        for v in 0..d {
            items.push((format!("a.getLsbD {v}"), format!("({v} : Handle)")));
        }
        for (x, a) in items.iter().enumerate() {
            for b in &items[x + 1..] {
                // Two held handles are two different numbers.
                if a.0.starts_with("a.getLsbD") {
                    continue;
                }
                distinct.push(format!("(!({} && {}) || {} != {})", a.0, b.0, a.1, b.1));
            }
        }
        // The four ways the free list moves.
        let movers = ["allocBeat s", "freeBeat s", "putBeat s", "deleting s"];
        let mut env = Vec::new();
        for (x, a) in movers.iter().enumerate() {
            for b in &movers[x + 1..] {
                env.push(format!("!({a} && {b})"));
            }
        }
        // With one word stored, an insert and a delete in flight together
        // read a head or a link that the other is writing.
        env.push("!(putBeat s && takeBeat s && depth s == 1)".into());
        env.push("!(takeBeat s && inserting s && depth s == 1)".into());
        env.push("(!freeBeat s || (inPool (freed s) && held a (freed s)))".into());
        self.fill(
            POOL_TEMPLATE
                .replace("@NEXT@", &lookup("next_mem", "h", "handle"))
                .replace("@DATA@", &lookup("data_mem", "h", "word"))
                .replace("@FREE@", &lookup("fl_mem", "a", "handle"))
                .replace("@NODES@", &nodes)
                .replace("@MASKBIT@", &chain(&|v| format!("a.getLsbD {v}")))
                .replace("@ONEHOT@", &chain(&|v| format!("{}", 1u32 << v)))
                .replace("@POPULATION@", &population.join(" + "))
                .replace("@ENV@", &env.join(" &&\n  "))
                .replace("@DISTINCT@", &distinct.join(" &&\n  ")),
        )
    }

    fn fill(&self, text: String) -> String {
        let d = self.depth;
        let (handle, count) = widths(d);
        let raw = |bits: u32, ty: &'static str| if bits == 1 { "Bool" } else { ty };
        let cast = |bits: u32| if bits == 1 { "BitVec.ofBool x" } else { "x" };
        text.replace("@HRAW@", raw(handle, "Handle"))
            .replace("@HCAST@", cast(handle))
            .replace("@WRAW@", raw(self.width, "Word"))
            .replace("@WCAST@", cast(self.width))
            .replace("@HANDLE@", &handle.to_string())
            .replace("@COUNT@", &count.to_string())
            .replace("@WIDE@", &(count + 1).to_string())
            .replace("@POW@", &(1u32 << count).to_string())
            .replace("@WIDTH@", &self.width.to_string())
            .replace("@DEPTH@", &d.to_string())
            .replace("@RESET@", if self.low { "!n_rst s" } else { "n_rst s" })
    }
}
