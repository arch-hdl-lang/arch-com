//! `.archi` interface file generation.
//!
//! Emits a minimal ARCH source containing only the module signature
//! (params + ports, no body) for use in separate compilation.

use crate::ast::*;
use std::collections::{HashMap, HashSet};

/// Emit `.archi` content for a single AST item.
/// Returns `Some(content)` for items that have an external interface
/// (module, fsm, counter, pipeline, fifo, ram, arbiter, regfile, …),
/// `None` for the rest. Dispatch goes through `Item::as_construct().emit_interface()`
/// which is implemented per-construct in `src/ast.rs`.
pub fn emit_interface(item: &Item) -> Option<String> {
    item.as_construct().emit_interface()
}

/// `use P;` lines an item's `.archi` needs so a consumer can resolve it.
///
/// Package names are visible only to files that `use` (or declare) the
/// package (spec §3.12, enforced since #1065). A `.archi` is loaded as its own
/// file, so it must carry the imports its interface text depends on: every
/// package the item's source file imports or declares whose member names
/// (domains, enums, structs, buses, aliases, functions, params; an extern
/// package's types) appear in `content`. Packages the interface never mentions
/// are left out so a consumer is not made to import them. Sorted for
/// deterministic output.
pub fn interface_uses(
    item: &Item,
    items: &[Item],
    file_scopes: &[std::ops::Range<usize>],
    content: &str,
) -> Vec<String> {
    let start = item.span().start;
    let scope = file_scopes.iter().find(|r| r.contains(&start));
    let in_scope = |sp: usize| scope.map(|r| r.contains(&sp)).unwrap_or(true);
    let mentions = |name: &str| {
        content.match_indices(name).any(|(i, _)| {
            let before = content[..i].chars().next_back();
            let after = content[i + name.len()..].chars().next();
            let word = |c: Option<char>| c.map_or(false, |c| c.is_alphanumeric() || c == '_');
            !word(before) && !word(after)
        })
    };
    let mut visible: Vec<&str> = Vec::new();
    for it in items {
        match it {
            Item::Use(u) if in_scope(it.span().start) => visible.push(&u.name.name),
            Item::Package(p) if in_scope(it.span().start) => visible.push(&p.name.name),
            Item::ExternPackage(p) if in_scope(it.span().start) => visible.push(&p.name.name),
            _ => {}
        }
    }
    let mut needed: Vec<String> = Vec::new();
    for pkg in visible {
        let members: Vec<&str> = items
            .iter()
            .flat_map(|it| match it {
                Item::Package(p) if p.name.name == pkg => p
                    .domains
                    .iter()
                    .map(|d| d.name.name.as_str())
                    .chain(p.enums.iter().map(|e| e.name.name.as_str()))
                    .chain(p.structs.iter().map(|s| s.name.name.as_str()))
                    .chain(p.buses.iter().map(|b| b.name.name.as_str()))
                    .chain(p.aliases.iter().map(|a| a.name.name.as_str()))
                    .chain(p.functions.iter().map(|f| f.name.name.as_str()))
                    .chain(p.params.iter().map(|pp| pp.name.name.as_str()))
                    .collect::<Vec<_>>(),
                Item::ExternPackage(p) if p.name.name == pkg => {
                    p.types.iter().map(|t| t.name.as_str()).collect()
                }
                _ => Vec::new(),
            })
            .collect();
        if (members.iter().any(|m| mentions(m)) || mentions(&format!("{pkg}::")))
            && !needed.iter().any(|n| n == pkg)
        {
            needed.push(pkg.to_string());
        }
    }
    needed.sort();
    needed
}

/// Regfile uses the generic shape (no construct-specific fields beyond
/// params + ports). Wrapper kept here so the trait impl can take a
/// uniform `fn(&RegfileDecl) -> String`.
pub(crate) fn emit_regfile_interface(r: &RegfileDecl) -> String {
    let name = &r.name.name;
    let mut s = format!("regfile {name}\n");
    emit_params(&mut s, &r.params);
    emit_ports(&mut s, &r.ports);
    // `ports[N] read` / `ports[M] write` carry the whole access surface; the
    // generic emitter dropped them, so a consumer saw only the scalar ports.
    for pa in [&r.read_ports, &r.write_ports].into_iter().flatten() {
        emit_port_array(&mut s, pa);
    }
    s.push_str(&format!("end regfile {name}\n"));
    s
}

pub(crate) fn emit_module_interface(m: &ModuleDecl) -> String {
    let name = &m.name.name;
    let mut s = format!("module {name}\n");
    emit_params(&mut s, &m.params);
    // Compute precise per-output comb-dep sets from the module body so
    // the .archi reflects the actual dataflow shape (issue #246 Phase 2).
    // The opaque "every comb input feeds every comb output" over-
    // approximation is avoided as long as the module has a body.
    let deps = crate::comb_graph::per_output_comb_deps(m);
    emit_ports_with_deps(&mut s, &m.ports, Some(&deps));
    s.push_str(&format!("end module {name}\n"));
    s
}

pub(crate) fn emit_fsm_interface(f: &FsmDecl) -> String {
    let name = &f.name.name;
    let mut s = format!("fsm {name}\n");
    emit_params(&mut s, &f.params);
    // Compute precise per-output comb-dep sets from the FSM body so
    // the .archi reflects the actual dataflow shape (issue #246 Phase 4,
    // mirror of the module path in `emit_module_interface`). The
    // opaque "every comb input feeds every comb output" over-
    // approximation is avoided as long as the fsm has a body.
    let deps = crate::comb_graph::per_output_comb_deps_fsm(f);
    emit_ports_with_deps(&mut s, &f.ports, Some(&deps));
    s.push_str(&format!("end fsm {name}\n"));
    s
}

pub(crate) fn emit_counter_interface(c: &CounterDecl) -> String {
    let name = &c.name.name;
    let mut s = format!("counter {name}\n");
    emit_params(&mut s, &c.params);
    emit_ports(&mut s, &c.ports);
    s.push_str(&format!("end counter {name}\n"));
    s
}

pub(crate) fn emit_cam_interface(c: &CamDecl) -> String {
    // CAM has no construct-specific fields beyond name + params +
    // ports at the interface level (the cam-specific store /
    // match-policy attributes live in the body, not visible to
    // consumers). Generic shape suffices.
    emit_generic("cam", &c.name.name, &c.params, &c.ports)
}

pub(crate) fn emit_pipeline_interface(p: &PipelineDecl) -> String {
    let name = &p.name.name;
    let mut s = format!("pipeline {name}\n");
    emit_params(&mut s, &p.params);
    emit_ports(&mut s, &p.ports);
    s.push_str(&format!("end pipeline {name}\n"));
    s
}

pub(crate) fn emit_bus_interface(b: &BusDecl) -> String {
    let name = &b.name.name;
    let mut s = format!("bus {name}\n");
    emit_params(&mut s, &b.params);
    // Bus members are bare `name: dir Type;` — that is how `parse_bus_signal`
    // reads them. The generic `emit_ports` would prefix each with `port `,
    // producing a `.archi` the parser rejects ("'port' is a reserved
    // keyword"), so the emitted bus interface could never be read back.
    for sig in &b.signals {
        let dir = match sig.direction {
            Direction::In => "in",
            Direction::Out => "out",
        };
        s.push_str(&format!(
            "  {}: {dir} {};\n",
            sig.name.name,
            type_str(&sig.ty)
        ));
    }
    for method in &b.tlm_methods {
        emit_bus_tlm_method(&mut s, method, "  ");
    }
    for group in &b.generates {
        s.push_str(&format!("  generate_if {}\n", expr_str(&group.cond)));
        for sig in &group.then_signals {
            let dir = match sig.direction {
                Direction::In => "in",
                Direction::Out => "out",
            };
            s.push_str(&format!(
                "    {}: {dir} {};\n",
                sig.name.name,
                type_str(&sig.ty)
            ));
        }
        for method in &group.then_tlm_methods {
            emit_bus_tlm_method(&mut s, method, "    ");
        }
        if !group.else_signals.is_empty() || !group.else_tlm_methods.is_empty() {
            s.push_str("  generate_else\n");
            for sig in &group.else_signals {
                let dir = match sig.direction {
                    Direction::In => "in",
                    Direction::Out => "out",
                };
                s.push_str(&format!(
                    "    {}: {dir} {};\n",
                    sig.name.name,
                    type_str(&sig.ty)
                ));
            }
            for method in &group.else_tlm_methods {
                emit_bus_tlm_method(&mut s, method, "    ");
            }
        }
        s.push_str("  end generate_if\n");
    }
    // Rules and their ghost code go in verbatim: a module compiled against
    // this stub gets the same assertions as one compiled against the source.
    for text in &b.rules_source {
        s.push_str(&format!("  {text}\n"));
    }
    s.push_str(&format!("end bus {name}\n"));
    s
}

fn emit_bus_tlm_method(out: &mut String, method: &TlmMethodMeta, indent: &str) {
    let args = method
        .args
        .iter()
        .map(|(name, ty)| format!("{}: {}", name.name, type_str(ty)))
        .collect::<Vec<_>>()
        .join(", ");
    let ret = method
        .ret
        .as_ref()
        .map(|ty| format!(" -> {}", type_str(ty)))
        .unwrap_or_default();
    let tags = method
        .out_of_order_tags
        .as_ref()
        .map(|e| format!(" tags {}", expr_str(e)))
        .unwrap_or_default();
    out.push_str(&format!(
        "{indent}tlm_method {}({args}){ret}: {}{tags};\n",
        method.name.name, method.mode.name
    ));
}

/// Generic emitter for constructs with name + params + ports (regfile, etc.)
/// Constructs with additional semantic fields (kind, policy, latency) use
/// their own per-type emitter instead — see emit_synchronizer_interface etc.
pub(crate) fn emit_generic(
    keyword: &str,
    name: &str,
    params: &[ParamDecl],
    ports: &[PortDecl],
) -> String {
    let mut s = format!("{keyword} {name}\n");
    emit_params(&mut s, params);
    emit_ports(&mut s, ports);
    s.push_str(&format!("end {keyword} {name}\n"));
    s
}

pub(crate) fn emit_synchronizer_interface(sync: &SynchronizerDecl) -> String {
    let name = &sync.name.name;
    let kind = match sync.kind {
        SyncKind::Ff => "ff",
        SyncKind::Gray => "gray",
        SyncKind::Handshake => "handshake",
        SyncKind::Reset => "reset",
        SyncKind::Pulse => "pulse",
    };
    let mut s = format!("synchronizer {name}\n");
    s.push_str(&format!("  kind {kind};\n"));
    emit_params(&mut s, &sync.params);
    emit_ports(&mut s, &sync.ports);
    s.push_str(&format!("end synchronizer {name}\n"));
    s
}

pub(crate) fn emit_fifo_interface(f: &FifoDecl) -> String {
    let name = &f.name.name;
    let mut s = format!("fifo {name}\n");
    // FifoKind::Fifo is the default (sync/async detected from clock ports); only emit `kind lifo`
    if f.kind == FifoKind::Lifo {
        s.push_str("  kind lifo;\n");
    }
    if f.latency != 0 {
        s.push_str(&format!("  latency {};\n", f.latency));
    }
    emit_params(&mut s, &f.params);
    emit_ports(&mut s, &f.ports);
    s.push_str(&format!("end fifo {name}\n"));
    s
}

pub(crate) fn emit_ram_interface(r: &RamDecl) -> String {
    let name = &r.name.name;
    let kind = match r.kind {
        RamKind::Single => "single",
        RamKind::SimpleDual => "simple_dual",
        RamKind::TrueDual => "true_dual",
        RamKind::Rom => "rom",
    };
    let mut s = format!("ram {name}\n");
    s.push_str(&format!("  kind {kind};\n"));
    s.push_str(&format!("  latency {};\n", r.latency));
    emit_params(&mut s, &r.params);
    emit_ports(&mut s, &r.ports);
    // Access-port groups (`ports rd { addr; en; data; }`). These are the ram's
    // real signal surface — omitting them left a stub the compiler rejects
    // outright ("ram `X` has no port groups"), so no ram could be consumed
    // through separate compilation at all. Mirrors the arbiter port-array emit
    // below.
    emit_port_group(&mut s, &r.port_groups);
    s.push_str(&format!("end ram {name}\n"));
    s
}

/// Emit `ports <name> … end ports <name>` blocks for constructs whose signal
/// surface lives in a group rather than in `ConstructCommon.ports`.
fn emit_port_group(s: &mut String, groups: &[RamPortGroup]) {
    for pg in groups {
        s.push_str(&format!("  ports {}\n", pg.name.name));
        for sig in &pg.signals {
            let dir = match sig.direction {
                Direction::In => "in",
                Direction::Out => "out",
            };
            s.push_str(&format!(
                "    {}: {dir} {};\n",
                sig.name.name,
                type_str(&sig.ty)
            ));
        }
        s.push_str(&format!("  end ports {}\n", pg.name.name));
    }
}

/// Emit an indexed `ports[N] <name> … end ports <name>` array, as used by
/// arbiter requesters and regfile read/write ports.
fn emit_port_array(s: &mut String, pa: &PortArrayDecl) {
    s.push_str(&format!(
        "  ports[{}] {}\n",
        expr_str(&pa.count_expr),
        pa.name.name
    ));
    for sig in &pa.signals {
        let dir = match sig.direction {
            Direction::In => "in",
            Direction::Out => "out",
        };
        s.push_str(&format!(
            "    {}: {dir} {};\n",
            sig.name.name,
            type_str(&sig.ty)
        ));
    }
    s.push_str(&format!("  end ports {}\n", pa.name.name));
}

pub(crate) fn emit_arbiter_interface(a: &ArbiterDecl) -> String {
    let name = &a.name.name;
    let policy = match &a.policy {
        ArbiterPolicy::RoundRobin => "round_robin".to_string(),
        ArbiterPolicy::Priority => "priority".to_string(),
        ArbiterPolicy::Lru => "lru".to_string(),
        ArbiterPolicy::Weighted(w) => format!("weighted<{}>", expr_str(w)),
        // Source syntax is a bare `policy <FnName>;` — there is no `custom`
        // keyword, and emitting one produced a stub the parser rejects.
        ArbiterPolicy::Custom(fn_name) => fn_name.name.clone(),
    };
    let mut s = format!("arbiter {name}\n");
    s.push_str(&format!("  policy {policy};\n"));
    if a.latency > 0 {
        s.push_str(&format!("  latency {};\n", a.latency));
    }
    emit_params(&mut s, &a.params);
    emit_ports(&mut s, &a.ports);
    // Per-requester ports group (`ports[N] request { valid; ready; }`).
    // Without this, the .archi shows only the scalar control ports
    // and a downstream consumer can't see that this arbiter exposes
    // an array of per-requester valid/ready signals — which is
    // information the inst-site connection writer needs.
    for pa in &a.port_arrays {
        emit_port_array(&mut s, pa);
    }
    s.push_str(&format!("end arbiter {name}\n"));
    s
}

pub(crate) fn emit_clkgate_interface(c: &ClkGateDecl) -> String {
    let name = &c.name.name;
    let kind = match c.kind {
        ClkGateKind::Latch => "latch",
        ClkGateKind::And => "and",
    };
    let mut s = format!("clkgate {name}\n");
    s.push_str(&format!("  kind {kind};\n"));
    emit_params(&mut s, &c.params);
    emit_ports(&mut s, &c.ports);
    s.push_str(&format!("end clkgate {name}\n"));
    s
}

pub(crate) fn emit_linklist_interface(l: &LinklistDecl) -> String {
    let name = &l.name.name;
    let kind = match l.kind {
        LinklistKind::Singly => "singly",
        LinklistKind::Doubly => "doubly",
        LinklistKind::CircularSingly => "circular_singly",
        LinklistKind::CircularDoubly => "circular_doubly",
    };
    let mut s = format!("linklist {name}\n");
    s.push_str(&format!("  kind {kind};\n"));
    if l.track_tail {
        s.push_str("  track tail: true;\n");
    }
    if l.track_length {
        s.push_str("  track length: true;\n");
    }
    emit_params(&mut s, &l.params);
    emit_ports(&mut s, &l.ports);
    // `op` blocks are most of a linklist's surface — each contributes flattened
    // `<op>_<port>` pins at the inst site. Dropping them left consumers unable
    // to see (or connect) any of them.
    for op in &l.ops {
        s.push_str(&format!("  op {}\n", op.name.name));
        s.push_str(&format!("    latency: {};\n", op.latency));
        if op.pipelined {
            s.push_str("    pipelined: true;\n");
        }
        for p in &op.ports {
            let dir = match p.direction {
                Direction::In => "in",
                Direction::Out => "out",
            };
            s.push_str(&format!(
                "    port {}: {dir} {};\n",
                p.name.name,
                type_str(&p.ty)
            ));
        }
        s.push_str(&format!("  end op {}\n", op.name.name));
    }
    s.push_str(&format!("end linklist {name}\n"));
    s
}

pub(crate) fn emit_struct(s: &StructDecl) -> String {
    let name = &s.name.name;
    let mut out = format!("struct {name}\n");
    for f in &s.fields {
        out.push_str(&format!("  {}: {};\n", f.name.name, type_str(&f.ty)));
    }
    out.push_str(&format!("end struct {name}\n"));
    out
}

pub(crate) fn emit_enum(e: &EnumDecl) -> String {
    let name = &e.name.name;
    let mut out = format!("enum {name}\n");
    // Variants are comma-separated with no trailing comma — `;` terminators
    // produced a stub the parser rejects, which also made every `package`
    // containing an enum unreadable.
    for (i, v) in e.variants.iter().enumerate() {
        let sep = if i + 1 == e.variants.len() { "" } else { "," };
        if let Some(Some(ref val)) = e.values.get(i) {
            out.push_str(&format!("  {} = {}{sep}\n", v.name, expr_str(val)));
        } else {
            out.push_str(&format!("  {}{sep}\n", v.name));
        }
    }
    out.push_str(&format!("end enum {name}\n"));
    out
}

pub(crate) fn emit_params(s: &mut String, params: &[ParamDecl]) {
    for p in params {
        let local = if p.is_local { "local " } else { "" };
        let name = &p.name.name;
        match &p.kind {
            ParamKind::Const => {
                let where_str = p
                    .constraint
                    .as_ref()
                    .map(|c| format!(" where {}", expr_str(c)))
                    .unwrap_or_default();
                if let Some(ref def) = p.default {
                    s.push_str(&format!(
                        "  {local}param {name}: const = {}{where_str};\n",
                        expr_str(def)
                    ));
                } else {
                    s.push_str(&format!("  {local}param {name}: const{where_str};\n"));
                }
            }
            ParamKind::WidthConst(hi, lo) => {
                let default_str = p
                    .default
                    .as_ref()
                    .map(|d| format!(" = {}", expr_str(d)))
                    .unwrap_or_default();
                let unpacked = p
                    .unpacked_size
                    .as_ref()
                    .map(|s| format!(" [{}]", expr_str(s)))
                    .unwrap_or_default();
                let where_str = p
                    .constraint
                    .as_ref()
                    .map(|c| format!(" where {}", expr_str(c)))
                    .unwrap_or_default();
                s.push_str(&format!(
                    "  {local}param {name}[{}:{}]: const{unpacked}{default_str}{where_str};\n",
                    expr_str(hi),
                    expr_str(lo)
                ));
            }
            ParamKind::Type(ty) => {
                s.push_str(&format!(
                    "  {local}param {name}: type = {};\n",
                    type_str(ty)
                ));
            }
            ParamKind::EnumConst(enum_name) => {
                let default_str = p
                    .default
                    .as_ref()
                    .map(|d| format!(" = {}", expr_str(d)))
                    .unwrap_or_default();
                let unpacked = p
                    .unpacked_size
                    .as_ref()
                    .map(|s| format!(" [{}]", expr_str(s)))
                    .unwrap_or_default();
                s.push_str(&format!(
                    "  {local}param {name}: {enum_name}{unpacked}{default_str};\n"
                ));
            }
            ParamKind::ConstVec(ty) => {
                let default_str = p
                    .default
                    .as_ref()
                    .map(|d| format!(" = {}", expr_str(d)))
                    .unwrap_or_default();
                s.push_str(&format!(
                    "  {local}param {name}: {}{default_str};\n",
                    type_str(ty)
                ));
            }
            ParamKind::Logic(ty) => {
                let default_str = p
                    .default
                    .as_ref()
                    .map(|d| format!(" = {}", expr_str(d)))
                    .unwrap_or_default();
                let unpacked = p
                    .unpacked_size
                    .as_ref()
                    .map(|s| format!(" [{}]", expr_str(s)))
                    .unwrap_or_default();
                s.push_str(&format!(
                    "  {local}param {name}: {}{unpacked}{default_str};\n",
                    type_str(ty)
                ));
            }
        }
    }
}

pub(crate) fn emit_ports(s: &mut String, ports: &[PortDecl]) {
    emit_ports_with_deps(s, ports, None)
}

/// Like `emit_ports` but augments comb-driven output ports with an
/// optional `comb_dep_on(...)` annotation computed by
/// `comb_graph::per_output_comb_deps`. Module-shaped constructs pass
/// `Some(&deps)`; constructs without a comb-driven body shape (counter,
/// arbiter, regfile, ...) pass `None`, in which case the annotation is
/// not emitted (so consumers fall back to the opaque interpretation).
pub(crate) fn emit_ports_with_deps(
    s: &mut String,
    ports: &[PortDecl],
    per_output_deps: Option<&HashMap<String, HashSet<String>>>,
) {
    for p in ports {
        let dir = match p.direction {
            Direction::In => "in",
            Direction::Out => "out",
        };
        let name = &p.name.name;

        if let Some(ref bi) = p.bus_info {
            let persp = match bi.perspective {
                BusPerspective::Initiator => "initiator",
                BusPerspective::Target => "target",
            };
            let bus_name = &bi.bus_name.name;
            // Bus-port param assignments (`BusAxi4<WRITE=0>`) must round-trip
            // through `.archi`: they decide which `generate_if`-gated channels
            // the flattened port set actually contains, so a consumer reading
            // the `.archi` (e.g. harc modeling the DUT interface) sees the same
            // ports `arch build` emits. Dropping them made a port-level override
            // invisible across the interface boundary. Type-param overrides use
            // the `ty` spelling; value params use the value expression.
            let params_str = if bi.params.is_empty() {
                String::new()
            } else {
                let inner = bi
                    .params
                    .iter()
                    .map(|pa| {
                        let rhs = match &pa.ty {
                            Some(t) => type_str(t),
                            None => expr_str(&pa.value),
                        };
                        format!("{}={}", pa.name.name, rhs)
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("<{inner}>")
            };
            // `count` ⇒ array-of-bus port: the params bind to the element bus
            // and the whole thing is wrapped `Vec<BusName<...>, N>`, matching
            // the source form the parser accepts.
            let bus_ty = match &bi.count {
                Some(n) => format!("Vec<{bus_name}{params_str}, {}>", expr_str(n)),
                None => format!("{bus_name}{params_str}"),
            };
            s.push_str(&format!("  port {name}: {persp} {bus_ty};\n"));
        } else {
            let ty = type_str(&p.ty);
            // Preserve the `unpacked` modifier (SV unpacked-array port
            // shape) so .archi reflects the same SV emit as .sv. Without
            // this, downstream consumers reading the .archi to decide
            // port shape would silently see packed-Vec when the source
            // is unpacked-Vec, causing port-shape mismatches at the
            // SV inst boundary.
            let unpacked_kw = match (p.unpacked, p.unpacked_ascending) {
                (true, true) => "unpacked ascending ",
                (true, false) => "unpacked ",
                _ => "",
            };
            // Registered output ports are emitted in the canonical
            // `pipe_reg<T, N>` spelling. This includes legacy `port reg`
            // source declarations and compiler-synthesized thread ports;
            // `.archi` files should expose latency in the port signature.
            if let Some(ref ri) = p.reg_info {
                let reg_ty = format!("pipe_reg<{unpacked_kw}{ty}, {}>", ri.latency);
                match &ri.reset {
                    RegReset::Inherit(rst, val) | RegReset::Explicit(rst, _, _, val) => {
                        let rst_name = &rst.name;
                        let rst_val = expr_str(val);
                        s.push_str(&format!(
                            "  port {name}: {dir} {reg_ty} reset {rst_name} => {rst_val};\n"
                        ));
                    }
                    RegReset::None => {
                        s.push_str(&format!("  port {name}: {dir} {reg_ty};\n"));
                    }
                }
            } else {
                // Compute comb_dep_on(...) annotation for comb-driven
                // outputs when a per-output dep map is available.
                // Priority: caller-supplied (computed) map > preserved
                // user-written `p.comb_deps`. The preserved field path
                // covers .archi round-trip (parse → re-emit) without
                // recomputing.
                let dep_suffix = if p.direction == Direction::Out {
                    if let Some(map) = per_output_deps {
                        if let Some(set) = map.get(name) {
                            let mut sorted: Vec<&String> = set.iter().collect();
                            sorted.sort();
                            let inner: String = sorted
                                .iter()
                                .map(|s| s.as_str())
                                .collect::<Vec<_>>()
                                .join(", ");
                            format!(" comb_dep_on({inner})")
                        } else {
                            String::new()
                        }
                    } else if let Some(deps) = &p.comb_deps {
                        let mut sorted: Vec<&String> = deps.iter().map(|i| &i.name).collect();
                        sorted.sort();
                        let inner: String = sorted
                            .iter()
                            .map(|s| s.as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!(" comb_dep_on({inner})")
                    } else {
                        String::new()
                    }
                } else {
                    String::new()
                };
                s.push_str(&format!(
                    "  port {name}: {dir} {unpacked_kw}{ty}{dep_suffix};\n"
                ));
            }
        }
    }
}

/// Format a TypeExpr as ARCH syntax.
fn type_str(ty: &TypeExpr) -> String {
    match ty {
        TypeExpr::UInt(w) => format!("UInt<{}>", expr_str(w)),
        TypeExpr::SInt(w) => format!("SInt<{}>", expr_str(w)),
        TypeExpr::Bool => "Bool".to_string(),
        TypeExpr::Bit => "Bit".to_string(),
        TypeExpr::FP32 => "FP32".to_string(),
        TypeExpr::BF16 => "BF16".to_string(),
        TypeExpr::FP8E4M3 => "FP8E4M3".to_string(),
        TypeExpr::FP8E5M2 => "FP8E5M2".to_string(),
        TypeExpr::FP4E2M1 => "FP4E2M1".to_string(),
        TypeExpr::FP6E2M3 => "FP6E2M3".to_string(),
        TypeExpr::FP6E3M2 => "FP6E3M2".to_string(),
        TypeExpr::E8M0 => "E8M0".to_string(),
        TypeExpr::UE4M3 => "UE4M3".to_string(),
        TypeExpr::Clock(domain) => format!("Clock<{}>", domain.name),
        TypeExpr::Reset(kind, level) => {
            let k = match kind {
                ResetKind::Sync => "Sync",
                ResetKind::Async => "Async",
            };
            let l = match level {
                ResetLevel::High => "",
                ResetLevel::Low => ", Low",
            };
            format!("Reset<{k}{l}>")
        }
        TypeExpr::Vec(elem, count) => format!("Vec<{}, {}>", type_str(elem), expr_str(count)),
        TypeExpr::ScaledVec(elem, count, scale) => format!(
            "ScaledVec<{}, {}, {}>",
            type_str(elem),
            expr_str(count),
            type_str(scale)
        ),
        TypeExpr::Named(n) => n.name.clone(),
    }
}

/// Format an Expr as ARCH syntax (simplified — handles common width expressions).
pub(crate) fn expr_str(expr: &Expr) -> String {
    match &expr.kind {
        ExprKind::Literal(lit) => match lit {
            LitKind::Dec(v) => v.to_string(),
            LitKind::Hex(v) => format!("0x{:X}", v),
            LitKind::Bin(v) => format!("0b{:b}", v),
            LitKind::Sized(width, val) => format!("{width}'d{val}"),
            LitKind::ParamSized(name, val) => format!("{name}'d{val}"),
            LitKind::Float(bits) => {
                let v = f64::from_bits(*bits);
                if v.fract() == 0.0 {
                    format!("{v:.1}")
                } else {
                    v.to_string()
                }
            }
            // Re-emit as plain ARCH source: a decimal float literal carrying
            // the already-rounded value. `.archi` consumers re-elaborate from
            // source, so `coerce_typed_float_literals` re-derives the same
            // `TypedFloat` (rounding an exactly-representable value is a
            // no-op) if the slot is still known-float-typed there.
            LitKind::TypedFloat(fmt, bits) => {
                let v = match fmt {
                    FloatLitFmt::Fp32 => f32::from_bits(*bits as u32) as f64,
                    // bf16 is the top 16 bits of the equivalent f32 pattern.
                    FloatLitFmt::Bf16 => f32::from_bits((*bits as u32) << 16) as f64,
                    FloatLitFmt::E4m3 => crate::fp_lit::e4m3_bits_to_f64(*bits as u8),
                    FloatLitFmt::E5m2 => crate::fp_lit::e5m2_bits_to_f64(*bits as u8),
                    FloatLitFmt::E2m1 => crate::fp_lit::e2m1_bits_to_f64(*bits as u8),
                    FloatLitFmt::E2m3 => crate::fp_lit::e2m3_bits_to_f64(*bits as u8),
                    FloatLitFmt::E3m2 => crate::fp_lit::e3m2_bits_to_f64(*bits as u8),
                };
                if v.fract() == 0.0 {
                    format!("{v:.1}")
                } else {
                    v.to_string()
                }
            }
        },
        ExprKind::Bool(b) => {
            if *b {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        ExprKind::Ident(name) => name.clone(),
        ExprKind::Binary(op, l, r) => format!("({} {} {})", expr_str(l), op, expr_str(r)),
        // Keep conditional parameter expressions intact across the `.archi`
        // boundary.  The parentheses are required both for nested ternaries
        // and when this expression is embedded in a type such as `UInt<D>`.
        // Falling through to the generic fallback here silently changed a
        // derived width to zero, so a consumer of the interface could no
        // longer elaborate the same module as its source.
        ExprKind::Ternary(cond, then_expr, else_expr) => format!(
            "({} ? {} : {})",
            expr_str(cond),
            expr_str(then_expr),
            expr_str(else_expr)
        ),
        ExprKind::Clog2(inner) => format!("clog2({})", expr_str(inner)),
        _ => "0".to_string(), // fallback for complex expressions
    }
}
