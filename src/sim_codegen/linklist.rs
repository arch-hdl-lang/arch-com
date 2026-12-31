//! `gen_linklist` emitter — extracted from `sim_codegen/mod.rs`. Follows
//! the same submodule pattern as fsm.rs / pipeline.rs / ram.rs / fifo.rs.

use super::*;
use super::{SimCodegen, SimModel};

impl<'a> SimCodegen<'a> {
    pub(crate) fn gen_linklist(&self, l: &crate::ast::LinklistDecl) -> SimModel {
        use crate::ast::{Direction, LinklistKind};

        let name = &l.name.name;
        let class = format!("V{name}");

        let depth = l.param_int("DEPTH", 8) as usize;
        let handle_mask = (1u64 << crate::width::clog2(depth as u64)) - 1;
        let cnt_mask = (1u64 << crate::width::clog2((depth + 1) as u64)) - 1;
        let last = depth - 1;

        // Multi-head linklist support — mirror of the SV codegen in
        // src/codegen.rs::emit_linklist. When NUM_HEADS > 1, head/tail
        // registers become per-head arrays, delete/insert ops gate on
        // per-head length, and each op latches `req_head_idx` at accept
        // for re-use at the busy cycle. Shared node pool + free list
        // stay exactly as today.
        let num_heads = crate::typecheck::linklist_num_heads(l) as usize;
        let multi_head = num_heads > 1;
        // Mirror of the SV backend: a list with `alloc` counts its linked
        // nodes in `_len_r`. Guards read `_len0`, the count sampled at the
        // edge, so an op declared later sees what the SV controllers see.
        let list_len = crate::typecheck::linklist_counts_nodes(l);
        // `track tail: true`, or an op that needs the last node.
        let keeps_tail = crate::typecheck::linklist_keeps_tail(l);
        // Lists with an op whose handle is checked against the chain.
        let checks_handles = crate::typecheck::linklist_checks_handles(l);
        // Head-addressed ops need per-head indexing + latch.
        let is_head_addr = |on: &str| {
            matches!(
                on,
                "insert_head" | "insert_tail" | "insert_after" | "delete_head" | "delete"
            )
        };
        // C++ expressions for head_r / tail_r access given either the
        // live port (`<op>_req_head_idx`) or the latched reg.
        let head_r_at = |idx_expr: &str| -> String {
            if multi_head {
                format!("_head_r[{idx_expr}]")
            } else {
                "_head_r".to_string()
            }
        };
        let tail_r_at = |idx_expr: &str| -> String {
            if multi_head {
                format!("_tail_r[{idx_expr}]")
            } else {
                "_tail_r".to_string()
            }
        };

        let data_te: Option<TypeExpr> =
            l.params
                .iter()
                .find(|p| p.name.name == "DATA")
                .and_then(|p| match &p.kind {
                    crate::ast::ParamKind::Type(te) => Some(te.clone()),
                    _ => None,
                });
        let data_cpp: String = data_te
            .as_ref()
            .map(|te| cpp_port_type_with_params(te, &l.params))
            .unwrap_or_else(|| "uint32_t".to_string());

        // Port-type emitter that resolves the `DATA` type-param to its
        // bound type (e.g. `UInt<32>`). Without this, ports declared with
        // type `DATA` emit literal `DATA` into generated C++, which the
        // compiler rejects as an unknown type name.
        let port_cpp_ty = |ty: &TypeExpr| -> String {
            if let TypeExpr::Named(n) = ty {
                if n.name == "DATA" {
                    return data_cpp.clone();
                }
            }
            cpp_port_type_with_params(ty, &l.params)
        };

        // Resolve the clock and reset port names *by type*, mirroring the SV
        // backend (codegen/linklist.rs) and `extract_reset_info`. The sim
        // backend previously hard-coded the member names `clk`/`rst`, so a
        // linklist whose reset port is named anything else (the common `rst_n`)
        // was emitted with a phantom always-zero `rst` member that the reset
        // logic read, while the driven port got its own separate member — the
        // two backends silently diverged (arch-com #1046, the #990 magic-name
        // class). Resolve once and thread the real names through declaration,
        // ctor init, port enumeration, the rising-edge gate, and the reset
        // guard. Fall back to the legacy literals only when no typed port is
        // present (matches the SV path's `.unwrap_or`).
        let clk_name = l
            .ports
            .iter()
            .find(|p| matches!(&p.ty, TypeExpr::Clock(_)))
            .map(|p| p.name.name.clone())
            .unwrap_or_else(|| "clk".to_string());
        let rst_name = l
            .ports
            .iter()
            .find(|p| matches!(&p.ty, TypeExpr::Reset(_, _)))
            .map(|p| p.name.name.clone())
            .unwrap_or_else(|| "rst".to_string());
        let is_clk_or_rst = |n: &str| n == clk_name || n == rst_name;

        let has_doubly = matches!(l.kind, LinklistKind::Doubly | LinklistKind::CircularDoubly);

        let is_out_data = |p: &crate::ast::PortDecl| {
            p.direction == Direction::Out
                && p.name.name != "req_ready"
                && p.name.name != "resp_valid"
        };

        // ── Header ────────────────────────────────────────────────────────────
        let mut h = String::new();
        let mut header_inc =
            "#pragma once\n#include <cstdint>\n#include <cstring>\n#include \"verilated.h\"\n\n"
                .to_string();
        if self.debug {
            header_inc = "#pragma once\n#include <cstdint>\n#include <cstring>\n#include <cstdio>\n#include \"verilated.h\"\n\n".to_string();
        }
        h.push_str(&header_inc);
        h.push_str(&format!("class {class} {{\npublic:\n"));
        h.push_str(&format!("  uint8_t {clk_name};\n  uint8_t {rst_name};\n"));
        for op in &l.ops {
            for p in &op.ports {
                h.push_str(&format!(
                    "  {} {}_{};\n",
                    port_cpp_ty(&p.ty),
                    op.name.name,
                    p.name.name
                ));
            }
        }
        for p in &l.ports {
            if is_clk_or_rst(&p.name.name) {
                continue;
            }
            h.push_str(&format!("  {} {};\n", port_cpp_ty(&p.ty), p.name.name));
        }
        h.push('\n');

        let mut ctor_inits: Vec<String> = vec![format!("{clk_name}(0)"), format!("{rst_name}(0)")];
        for op in &l.ops {
            for p in &op.ports {
                ctor_inits.push(format!("{}_{} (0)", op.name.name, p.name.name));
            }
        }
        for p in &l.ports {
            if is_clk_or_rst(&p.name.name) {
                continue;
            }
            ctor_inits.push(format!("{}(0)", p.name.name));
        }
        ctor_inits.extend([
            "_clk_prev(0)".into(),
            "_fl_rdp(0)".into(),
            "_fl_wrp(0)".into(),
            format!("_fl_cnt({depth})"),
        ]);
        // Scalar head/tail in single-head mode; arrays are zeroed in the
        // constructor body for multi-head mode.
        if !multi_head {
            ctor_inits.push("_head_r(0)".into());
            ctor_inits.push("_tail_r(0)".into());
        }
        if list_len {
            ctor_inits.push("_len_r(0)".into());
        }
        for op in &l.ops {
            let on = &op.name.name;
            if op.latency > 1 {
                ctor_inits.push(format!("_ctrl_{on}_busy(0)"));
            }
            if op.ports.iter().any(|p| p.name.name == "resp_valid") {
                ctor_inits.push(format!("_ctrl_{on}_resp_v(0)"));
            }
            for p in op.ports.iter().filter(|p| is_out_data(p)) {
                ctor_inits.push(format!("_ctrl_{on}_{}(0)", p.name.name));
            }
            if on == "delete_head" || on == "delete" {
                ctor_inits.push(format!("_ctrl_{on}_slot(0)"));
            }
            if on == "insert_tail" || on == "insert_head" {
                ctor_inits.push(format!("_ctrl_{on}_was_empty(0)"));
            }
            if on == "insert_after" {
                ctor_inits.push(format!("_ctrl_{on}_after_handle(0)"));
            }
            if on == "delete" {
                ctor_inits.push(format!("_ctrl_{on}_cur(0)"));
            }
            if multi_head && is_head_addr(on) && op.latency > 1 {
                ctor_inits.push(format!("_ctrl_{on}_head_idx(0)"));
            }
        }
        h.push_str(&format!("  {class}() : {} {{\n", ctor_inits.join(", ")));
        h.push_str(&format!(
            "    for (int _i = 0; _i < {depth}; _i++) _fl_mem[_i] = (uint8_t)_i;\n"
        ));
        h.push_str("    memset(_data_mem, 0, sizeof(_data_mem));\n");
        h.push_str("    memset(_next_mem, 0, sizeof(_next_mem));\n");
        if checks_handles {
            h.push_str("    memset(_chk_on, 0, sizeof(_chk_on));\n");
            h.push_str("    memset(_chk_head, 0, sizeof(_chk_head));\n");
        }
        if has_doubly {
            h.push_str("    memset(_prev_mem, 0, sizeof(_prev_mem));\n");
        }
        if multi_head {
            h.push_str("    memset(_head_r, 0, sizeof(_head_r));\n");
            h.push_str("    memset(_tail_r, 0, sizeof(_tail_r));\n");
            h.push_str("    memset(_length_r, 0, sizeof(_length_r));\n");
        }
        h.push_str("  }\n");
        h.push_str("  void eval();\n  void eval_comb();\n  void eval_posedge();\n  void final() { trace_close(); }\n");
        if self.debug {
            h.push_str("  void _debug_log_ports();\n");
        }
        h.push_str("\nprivate:\n");
        h.push_str("  uint8_t _clk_prev;\n");
        h.push_str(&format!("  uint8_t _fl_mem[{depth}];\n"));
        h.push_str(&format!("  {data_cpp} _data_mem[{depth}];\n"));
        h.push_str(&format!("  uint8_t _next_mem[{depth}];\n"));
        if checks_handles {
            // Which slot is on which chain: kept for checking handles only.
            h.push_str(&format!("  uint8_t _chk_on[{depth}];\n"));
            h.push_str(&format!("  uint8_t _chk_head[{depth}];\n"));
        }
        if has_doubly {
            h.push_str(&format!("  uint8_t _prev_mem[{depth}];\n"));
        }
        h.push_str("  uint8_t _fl_rdp, _fl_wrp;\n  uint8_t _fl_cnt;\n");
        if multi_head {
            h.push_str(&format!("  uint8_t _head_r[{num_heads}];\n"));
            h.push_str(&format!("  uint8_t _tail_r[{num_heads}];\n"));
            // Internal per-head occupancy for emptiness detection (same
            // semantics as the SV `_length_r [NUM_HEADS]` in codegen.rs).
            h.push_str(&format!("  uint8_t _length_r[{num_heads}];\n"));
        } else {
            h.push_str("  uint8_t _head_r, _tail_r;\n");
        }
        if list_len {
            h.push_str("  uint8_t _len_r;\n");
        }
        for op in &l.ops {
            let on = &op.name.name;
            if op.latency > 1 {
                h.push_str(&format!("  uint8_t _ctrl_{on}_busy;\n"));
            }
            if op.ports.iter().any(|p| p.name.name == "resp_valid") {
                h.push_str(&format!("  uint8_t _ctrl_{on}_resp_v;\n"));
            }
            for p in op.ports.iter().filter(|p| is_out_data(p)) {
                h.push_str(&format!(
                    "  {} _ctrl_{on}_{};\n",
                    port_cpp_ty(&p.ty),
                    p.name.name
                ));
            }
            if on == "delete_head" || on == "delete" {
                h.push_str(&format!("  uint8_t _ctrl_{on}_slot;\n"));
            }
            if on == "insert_tail" || on == "insert_head" {
                h.push_str(&format!("  uint8_t _ctrl_{on}_was_empty;\n"));
            }
            if on == "insert_after" {
                h.push_str(&format!("  uint8_t _ctrl_{on}_after_handle;\n"));
            }
            if on == "delete" {
                h.push_str(&format!("  uint8_t _ctrl_{on}_cur;\n"));
            }
            if multi_head && is_head_addr(on) && op.latency > 1 {
                h.push_str(&format!("  uint8_t _ctrl_{on}_head_idx;\n"));
            }
        }
        if self.debug {
            // Collect debug ports: main ports + op ports (flattened as op_port)
            let mut debug_ports: Vec<SimpleDebugPort> = Vec::new();
            for p in &l.ports {
                if is_clk_or_rst(&p.name.name) {
                    continue;
                }
                if matches!(&p.ty, TypeExpr::Clock(_)) {
                    continue;
                }
                if p.bus_info.is_some() || ty_references_named(&p.ty) {
                    continue;
                }
                let dir = match p.direction {
                    crate::ast::Direction::In => "in",
                    crate::ast::Direction::Out => "out",
                }
                .to_string();
                let bits = type_bits_te_with_params(&p.ty, &l.params);
                let cpp_ty = port_cpp_ty(&p.ty);
                debug_ports.push(SimpleDebugPort {
                    name: p.name.name.clone(),
                    cpp_ty,
                    bits,
                    dir,
                });
            }
            for op in &l.ops {
                for p in &op.ports {
                    let dir = match p.direction {
                        crate::ast::Direction::In => "in",
                        crate::ast::Direction::Out => "out",
                    }
                    .to_string();
                    if p.bus_info.is_some() || ty_references_named(&p.ty) {
                        continue;
                    }
                    let bits = type_bits_te_with_params(&p.ty, &l.params);
                    let cpp_ty = port_cpp_ty(&p.ty);
                    debug_ports.push(SimpleDebugPort {
                        name: format!("{}_{}", op.name.name, p.name.name),
                        cpp_ty,
                        bits,
                        dir,
                    });
                }
            }
            emit_simple_debug_header(&mut h, &debug_ports);
        }

        // ── Implementation ────────────────────────────────────────────────────
        let mut cpp = String::new();
        cpp.push_str(&format!(
            "#include \"{class}.h\"\n#include <cstdio>\n#include <cstdlib>\n\n"
        ));
        // eval(): edge detection lives inside eval_posedge() so that when
        // a parent module calls _inst_q.eval_posedge() directly, the
        // sub-instance still gates correctly on its own clock edge.
        if self.debug {
            cpp.push_str(&format!(
                "void {class}::eval() {{\n  if (!_trace_fp && Verilated::traceFile() && Verilated::claimTrace())\n    trace_open(Verilated::traceFile());\n  eval_posedge();\n  eval_comb();\n  _debug_log_ports();\n  if (_trace_fp) trace_dump(_trace_time++);\n}}\n\n"
            ));
        } else {
            cpp.push_str(&format!(
                "void {class}::eval() {{\n\
                 \n  if (!_trace_fp && Verilated::traceFile() && Verilated::claimTrace())\n\
                 \n    trace_open(Verilated::traceFile());\n\
                 \n  eval_posedge();\n\
                 \n  eval_comb();\n\
                 \n  if (_trace_fp) trace_dump(_trace_time++);\n}}\n\n"
            ));
        }

        // Mirror of the SV backend: outside the queue shapes, one
        // state-changing op is accepted at a time, and only while none is in
        // flight; the op declared first wins a tie. `_ll_rdy_<op>` and
        // `_ll_go_<op>` are computed from the state before the controllers
        // run, as the SV computes them from the state sampled at the edge.
        let serial = !crate::typecheck::linklist_queue_pair(l)
            && !crate::typecheck::linklist_multi_queue(l)
            && !crate::typecheck::linklist_stack_pair(l);
        let changes_state = |name: &str| {
            matches!(
                name,
                "alloc"
                    | "free"
                    | "insert_head"
                    | "insert_tail"
                    | "insert_after"
                    | "delete_head"
                    | "delete"
            )
        };
        let mut ll_accept = String::new();
        if serial {
            let busy: Vec<String> = l
                .ops
                .iter()
                .filter(|op| changes_state(&op.name.name) && op.latency > 1)
                .map(|op| format!("_ctrl_{}_busy", op.name.name))
                .collect();
            if busy.is_empty() {
                ll_accept.push_str("  bool _ll_idle = true;\n");
            } else {
                ll_accept.push_str(&format!("  bool _ll_idle = !({});\n", busy.join(" || ")));
            }
            let mut earlier: Vec<String> = Vec::new();
            for op in &l.ops {
                let on = &op.name.name;
                if !changes_state(on) {
                    continue;
                }
                let cond = match on.as_str() {
                    "free" => format!("_fl_cnt != {depth}"),
                    // An index that names no head must not read past the
                    // array; a request with one aborts at the clock edge.
                    "delete_head" | "delete" if multi_head && !num_heads.is_power_of_two() => {
                        format!(
                            "{on}_req_head_idx < {num_heads} && _length_r[{on}_req_head_idx] != 0"
                        )
                    }
                    "delete_head" | "delete" if multi_head => {
                        format!("_length_r[{on}_req_head_idx] != 0")
                    }
                    "delete_head" | "delete" if list_len => "_len_r != 0".to_string(),
                    "delete_head" | "delete" => format!("_fl_cnt != {depth}"),
                    // A slot to take, and a node to insert after.
                    "insert_after" if multi_head && !num_heads.is_power_of_two() => format!(
                        "_fl_cnt != 0 && {on}_req_head_idx < {num_heads} && _length_r[{on}_req_head_idx] != 0"
                    ),
                    "insert_after" if multi_head => {
                        format!("_fl_cnt != 0 && _length_r[{on}_req_head_idx] != 0")
                    }
                    "insert_after" if list_len => "_fl_cnt != 0 && _len_r != 0".to_string(),
                    "insert_after" => format!("_fl_cnt != 0 && _fl_cnt != {depth}"),
                    _ => "_fl_cnt != 0".to_string(),
                };
                let wins = if earlier.is_empty() {
                    String::new()
                } else {
                    format!(" && !({})", earlier.join(" || "))
                };
                ll_accept.push_str(&format!(
                    "  bool _ll_rdy_{on} = _ll_idle{wins} && {cond};\n"
                ));
                if op.ports.iter().any(|p| p.name.name == "req_valid") {
                    ll_accept.push_str(&format!(
                        "  bool _ll_go_{on} = {on}_req_valid && _ll_rdy_{on};\n"
                    ));
                } else {
                    ll_accept.push_str(&format!("  bool _ll_go_{on} = _ll_rdy_{on};\n"));
                }
                ll_accept.push_str(&format!("  (void)_ll_go_{on};\n"));
                earlier.push(format!("_ll_go_{on}"));
            }
        }

        cpp.push_str(&format!("void {class}::eval_comb() {{\n"));
        cpp.push_str(&ll_accept);
        // Only emit status assigns for status ports the linklist actually
        // declares. Previously the emitter always wrote `empty = ...;
        // full = ...; length = ...;` and relied on the linklist to have
        // those ports — fragile. Gate per-port.
        let has_status = |n: &str| l.ports.iter().any(|p| p.name.name == n);
        if has_status("empty") {
            if list_len {
                cpp.push_str("  empty  = (_len_r == 0);\n");
            } else {
                cpp.push_str(&format!("  empty  = (_fl_cnt == {depth});\n"));
            }
        }
        if has_status("full") {
            cpp.push_str("  full   = (_fl_cnt == 0);\n");
        }
        if has_status("length") {
            if list_len {
                cpp.push_str("  length = _len_r;\n");
            } else {
                cpp.push_str(&format!(
                    "  length = (uint8_t)(({depth} - _fl_cnt) & {cnt_mask:#x});\n"
                ));
            }
        }
        for op in &l.ops {
            let on = &op.name.name;
            // req_ready — only if the op declares it
            if op.ports.iter().any(|p| p.name.name == "req_ready") {
                let rdy: String = match on.as_str() {
                    _ if serial && changes_state(on) => format!("_ll_rdy_{on}"),
                    "alloc" => "(_fl_cnt != 0)".into(),
                    "free" => format!("(_fl_cnt != {depth})"),
                    "insert_tail" | "insert_head" | "insert_after" => {
                        format!("(!_ctrl_{on}_busy && _fl_cnt != 0)")
                    }
                    // An index that names no head must not read past the
                    // array; a request with one aborts at the clock edge.
                    "delete_head" | "delete" if multi_head && !num_heads.is_power_of_two() => {
                        format!("(!_ctrl_{on}_busy && {on}_req_head_idx < {num_heads} && _length_r[{on}_req_head_idx] != 0)")
                    }
                    "delete_head" | "delete" if multi_head => {
                        format!("(!_ctrl_{on}_busy && _length_r[{on}_req_head_idx] != 0)")
                    }
                    "delete_head" | "delete" if list_len => {
                        format!("(!_ctrl_{on}_busy && _len_r != 0)")
                    }
                    "delete_head" | "delete" => format!("(!_ctrl_{on}_busy && _fl_cnt != {depth})"),
                    _ => "1".into(),
                };
                cpp.push_str(&format!("  {on}_req_ready = {rdy};\n"));
            }
            // Route controller regs → output ports (always, regardless of req_ready)
            if op.ports.iter().any(|p| p.name.name == "resp_valid") {
                cpp.push_str(&format!("  {on}_resp_valid = _ctrl_{on}_resp_v;\n"));
            }
            for p in op.ports.iter().filter(|p| is_out_data(p)) {
                cpp.push_str(&format!(
                    "  {on}_{} = _ctrl_{on}_{};\n",
                    p.name.name, p.name.name
                ));
            }
        }
        cpp.push_str("}\n\n");

        cpp.push_str(&format!("void {class}::eval_posedge() {{\n"));
        // Rising-edge gate: parent modules call eval_posedge() directly on
        // each of their eval() invocations, so the inst must detect its own
        // clock edge here (not in eval()).
        cpp.push_str(&format!("  bool _rising = ({clk_name} && !_clk_prev);\n"));
        cpp.push_str(&format!("  _clk_prev = {clk_name};\n"));
        cpp.push_str("  if (!_rising) return;\n");
        // Honor reset polarity so the sim agrees with the SV backend (see
        // codegen/linklist.rs and arch-com #1043). An active-low reset asserts
        // when the `rst` signal is 0, so the guard is `!rst`. Hard-coding
        // `if (rst)` would invert an active-low reset.
        let rst_is_low = l
            .ports
            .iter()
            .any(|p| matches!(&p.ty, TypeExpr::Reset(_, crate::ast::ResetLevel::Low)));
        let rst_guard = if rst_is_low {
            format!("!{rst_name}")
        } else {
            rst_name.clone()
        };
        cpp.push_str(&format!("  if ({rst_guard}) {{\n"));
        cpp.push_str(&format!(
            "    for (int _i = 0; _i < {depth}; _i++) _fl_mem[_i] = (uint8_t)_i;\n"
        ));
        cpp.push_str("    _fl_rdp = 0; _fl_wrp = 0;\n");
        cpp.push_str(&format!("    _fl_cnt = {depth};\n"));
        if checks_handles {
            cpp.push_str("    memset(_chk_on, 0, sizeof(_chk_on));\n");
        }
        if multi_head {
            cpp.push_str(&format!("    for (int _i = 0; _i < {num_heads}; _i++) {{ _head_r[_i] = 0; _tail_r[_i] = 0; _length_r[_i] = 0; }}\n"));
        } else {
            cpp.push_str("    _head_r = 0; _tail_r = 0;\n");
        }
        if list_len {
            cpp.push_str("    _len_r = 0;\n");
        }
        for op in &l.ops {
            let on = &op.name.name;
            if op.latency > 1 {
                cpp.push_str(&format!("    _ctrl_{on}_busy = 0;\n"));
            }
            if op.ports.iter().any(|p| p.name.name == "resp_valid") {
                cpp.push_str(&format!("    _ctrl_{on}_resp_v = 0;\n"));
            }
        }
        cpp.push_str("  } else {\n");
        // A NUM_HEADS that is not a power of two leaves `req_head_idx` values
        // that name no head. A request with one is out of bounds, as a `Vec`
        // index would be; the SV backend emits the matching assertion.
        if multi_head && !num_heads.is_power_of_two() {
            for op in &l.ops {
                let on = &op.name.name;
                if !op.ports.iter().any(|p| p.name.name == "req_head_idx") {
                    continue;
                }
                cpp.push_str(&format!(
                    "    if ({on}_req_valid && {on}_req_head_idx >= {num_heads}) {{\n      fprintf(stderr, \"ARCH-ERROR: {name}.{on}_req_head_idx: index %u out of bounds [0..{num_heads})\\n\", (unsigned){on}_req_head_idx);\n      fflush(nullptr);\n      abort();\n    }}\n"
                ));
            }
        }
        cpp.push_str(
            &ll_accept
                .replace("\n  ", "\n    ")
                .replace("  bool _ll_idle", "    bool _ll_idle"),
        );
        // `insert_after` and a doubly linked `delete` act on the handle they
        // are given. A handle that is not a node of the chain is an error of
        // the caller, reported like an index out of bounds; the SV backend
        // emits the matching assertions over the same record.
        {
            if checks_handles {
                for op in &l.ops {
                    let on = op.name.name.as_str();
                    if on != "insert_after" && !(on == "delete" && has_doubly) {
                        continue;
                    }
                    let same = if multi_head {
                        format!(" && _chk_head[{on}_req_handle] == {on}_req_head_idx")
                    } else {
                        String::new()
                    };
                    cpp.push_str(&format!(
                        "    if (_ll_go_{on} && !(_chk_on[{on}_req_handle]{same})) {{\n      fprintf(stderr, \"ARCH-ERROR: {name}.{on}_req_handle: handle %u is not on the chain\\n\", (unsigned){on}_req_handle);\n      fflush(nullptr);\n      abort();\n    }}\n"
                    ));
                }
                for op in &l.ops {
                    let on = op.name.name.as_str();
                    let idx = if multi_head {
                        format!("{on}_req_head_idx")
                    } else {
                        "0".to_string()
                    };
                    match on {
                        "insert_head" | "insert_tail" | "insert_after" => cpp.push_str(&format!(
                            "    if (_ll_go_{on}) {{ uint8_t _s = _fl_mem[_fl_rdp & {handle_mask:#x}]; _chk_on[_s] = 1; _chk_head[_s] = {idx}; }}\n"
                        )),
                        "delete_head" => {
                            let head = head_r_at(&idx);
                            cpp.push_str(&format!(
                                "    if (_ll_go_{on}) _chk_on[{head}] = 0;\n"
                            ));
                        }
                        // A slot returned with `free` is no node either.
                        "delete" | "free" => cpp.push_str(&format!(
                            "    if (_ll_go_{on}) _chk_on[{on}_req_handle] = 0;\n"
                        )),
                        _ => {}
                    }
                }
            }
        }
        // The word a delete returns is read before the edge; a `write_data`
        // declared ahead of the delete must not reach it in the same cycle.
        if serial && l.ops.iter().any(|op| op.name.name == "delete_head") {
            let head = if multi_head {
                "_head_r[delete_head_req_head_idx]"
            } else {
                "_head_r"
            };
            cpp.push_str(&format!(
                "    auto _ll_head_word = _data_mem[_ll_go_delete_head ? {head} : 0];\n"
            ));
        }
        for op in &l.ops {
            let on = &op.name.name;
            if op.ports.iter().any(|p| p.name.name == "resp_valid") {
                cpp.push_str(&format!("    _ctrl_{on}_resp_v = 0;\n"));
            }
        }
        // Mirrors the SV backend: both controllers read the state sampled at
        // the edge, the first node wins over the head advance, and one update
        // carries both changes to the free count.
        let queue_pair = crate::typecheck::linklist_queue_pair(l);
        if list_len {
            cpp.push_str("    const uint8_t _len0 = _len_r;\n");
        }
        // `_len_r` moves with the free count: up when an insert is accepted,
        // down when a delete finishes.
        let (len_inc, len_dec) = if list_len {
            (" _len_r++;", " _len_r--;")
        } else {
            ("", "")
        };
        if queue_pair {
            let (first, second) = (depth - 1, depth.saturating_sub(2));
            cpp.push_str(&format!(
                "    // ── insert_tail and delete_head, overlapping\n\
                 \n    bool _ll_ins_busy = _ctrl_insert_tail_busy, _ll_del_busy = _ctrl_delete_head_busy;\n\
                 \n    uint8_t _ll_cnt = _fl_cnt, _ll_handle = _ctrl_insert_tail_resp_handle;\n\
                 \n    uint8_t _ll_tail = _tail_r, _ll_slot = _ctrl_delete_head_slot;\n\
                 \n    bool _ll_ins_take = !_ll_ins_busy && insert_tail_req_valid && _ll_cnt != 0;\n\
                 \n    bool _ll_del_take = !_ll_del_busy && delete_head_req_valid && _ll_cnt != {depth};\n\
                 \n    bool _ll_ins_first = (_ll_cnt == {first}) || (_ll_del_busy && _ll_cnt == {second});\n\
                 \n    uint8_t _ll_head = (_ll_ins_busy && _ll_cnt == {first}) ? _ll_handle : _head_r;\n\
                 \n    uint8_t _ll_next = _next_mem[_ll_slot];\n\
                 \n    if (_ll_del_take) {{\n\
                 \n      _ctrl_delete_head_resp_data = _data_mem[_ll_head]; _ctrl_delete_head_slot = _ll_head; _ctrl_delete_head_busy = 1;\n\
                 \n    }} else if (_ll_del_busy) {{\n\
                 \n      _fl_mem[_fl_wrp & {handle_mask:#x}] = _ll_slot;\n\
                 \n      _fl_wrp = (uint8_t)((_fl_wrp & {handle_mask:#x}) == {last} ? 0 : _fl_wrp + 1);\n\
                 \n      _head_r = _ll_next;\n\
                 \n      _ctrl_delete_head_resp_v = 1; _ctrl_delete_head_busy = 0;\n    }}\n\
                 \n    if (_ll_ins_take) {{\n\
                 \n      uint8_t _slot = _fl_mem[_fl_rdp & {handle_mask:#x}];\n\
                 \n      _ctrl_insert_tail_resp_handle = _slot; _data_mem[_slot] = insert_tail_req_data;\n\
                 \n      _fl_rdp = (uint8_t)((_fl_rdp & {handle_mask:#x}) == {last} ? 0 : _fl_rdp + 1); _ctrl_insert_tail_busy = 1;\n\
                 \n    }} else if (_ll_ins_busy) {{\n\
                 \n      if (!_ll_ins_first) _next_mem[_ll_tail] = _ll_handle;\n\
                 \n      _tail_r = _ll_handle;\n\
                 \n      if (_ll_ins_first) _head_r = _ll_handle;\n\
                 \n      _ctrl_insert_tail_resp_v = 1; _ctrl_insert_tail_busy = 0;\n    }}\n\
                 \n    _fl_cnt = (uint8_t)(_ll_cnt - (_ll_ins_take ? 1 : 0) + (_ll_del_busy ? 1 : 0));\n"
            ));
        }
        let multi_queue = crate::typecheck::linklist_multi_queue(l);
        if multi_queue {
            cpp.push_str(&format!(
                "    // ── insert_tail and delete_head on any heads, overlapping\n\
                 \n    bool _ll_ins_busy = _ctrl_insert_tail_busy, _ll_del_busy = _ctrl_delete_head_busy;\n\
                 \n    uint8_t _ll_cnt = _fl_cnt, _ll_handle = _ctrl_insert_tail_resp_handle, _ll_slot = _ctrl_delete_head_slot;\n\
                 \n    uint8_t _ll_ins = _ctrl_insert_tail_head_idx, _ll_del = _ctrl_delete_head_head_idx;\n\
                 \n    uint8_t _ll_tail = _tail_r[_ll_ins], _ll_len = _length_r[_ll_ins];\n\
                 \n    bool _ll_ins_take = !_ll_ins_busy && insert_tail_req_valid && _ll_cnt != 0;\n\
                 \n    bool _ll_del_take = !_ll_del_busy && delete_head_req_valid && _length_r[delete_head_req_head_idx] != 0;\n\
                 \n    bool _ll_same = _ll_ins_busy && _ll_del_busy && _ll_ins == _ll_del;\n\
                 \n    bool _ll_ins_first = (_ll_len == 0) || (_ll_same && _ll_len == 1);\n\
                 \n    uint8_t _ll_next = _next_mem[_ll_slot];\n\
                 \n    if (_ll_del_take) {{\n\
                 \n      uint8_t _head = _head_r[delete_head_req_head_idx];\n\
                 \n      _ctrl_delete_head_resp_data = _data_mem[_head]; _ctrl_delete_head_slot = _head;\n\
                 \n      _ctrl_delete_head_head_idx = delete_head_req_head_idx; _ctrl_delete_head_busy = 1;\n\
                 \n    }} else if (_ll_del_busy) {{\n\
                 \n      _fl_mem[_fl_wrp & {handle_mask:#x}] = _ll_slot;\n\
                 \n      _fl_wrp = (uint8_t)((_fl_wrp & {handle_mask:#x}) == {last} ? 0 : _fl_wrp + 1);\n\
                 \n      if (!(_ll_same && _ll_ins_first)) _head_r[_ll_del] = _ll_next;\n\
                 \n      if (!_ll_same) _length_r[_ll_del]--;\n\
                 \n      _ctrl_delete_head_resp_v = 1; _ctrl_delete_head_busy = 0;\n    }}\n\
                 \n    if (_ll_ins_take) {{\n\
                 \n      uint8_t _slot = _fl_mem[_fl_rdp & {handle_mask:#x}];\n\
                 \n      _ctrl_insert_tail_resp_handle = _slot; _data_mem[_slot] = insert_tail_req_data;\n\
                 \n      _ctrl_insert_tail_head_idx = insert_tail_req_head_idx;\n\
                 \n      _fl_rdp = (uint8_t)((_fl_rdp & {handle_mask:#x}) == {last} ? 0 : _fl_rdp + 1); _ctrl_insert_tail_busy = 1;\n\
                 \n    }} else if (_ll_ins_busy) {{\n\
                 \n      if (!_ll_ins_first) _next_mem[_ll_tail] = _ll_handle;\n\
                 \n      _tail_r[_ll_ins] = _ll_handle;\n\
                 \n      if (_ll_ins_first) _head_r[_ll_ins] = _ll_handle;\n\
                 \n      if (!_ll_same) _length_r[_ll_ins]++;\n\
                 \n      _ctrl_insert_tail_resp_v = 1; _ctrl_insert_tail_busy = 0;\n    }}\n\
                 \n    _fl_cnt = (uint8_t)(_ll_cnt - (_ll_ins_take ? 1 : 0) + (_ll_del_busy ? 1 : 0));\n"
            ));
        }
        let stack_pair = crate::typecheck::linklist_stack_pair(l);
        if stack_pair {
            // Mirrors the SV backend on the values sampled at the edge: a
            // delete accepted while an insert links takes the new node, and a
            // node linking while a delete finishes goes above the node below
            // the deleted one.
            let (first, second) = (depth - 1, depth.saturating_sub(2));
            let tail = if keeps_tail {
                format!(
                    "\n      if ((_ll_cnt == {first}) || (_ll_del_busy && _ll_cnt == {second})) _tail_r = _ll_handle;\n"
                )
            } else {
                "\n".to_string()
            };
            cpp.push_str(&format!(
                "    // ── insert_head and delete_head, overlapping\n\
                 \n    bool _ll_ins_busy = _ctrl_insert_head_busy, _ll_del_busy = _ctrl_delete_head_busy;\n\
                 \n    uint8_t _ll_cnt = _fl_cnt, _ll_handle = _ctrl_insert_head_resp_handle;\n\
                 \n    uint8_t _ll_slot = _ctrl_delete_head_slot, _ll_old = _head_r;\n\
                 \n    bool _ll_ins_take = !_ll_ins_busy && insert_head_req_valid && _ll_cnt != 0;\n\
                 \n    bool _ll_del_take = !_ll_del_busy && delete_head_req_valid && _ll_cnt != {depth};\n\
                 \n    uint8_t _ll_head = _ll_ins_busy ? _ll_handle : _ll_old;\n\
                 \n    uint8_t _ll_next = _next_mem[_ll_slot];\n\
                 \n    if (_ll_del_take) {{\n\
                 \n      _ctrl_delete_head_resp_data = _data_mem[_ll_head]; _ctrl_delete_head_slot = _ll_head; _ctrl_delete_head_busy = 1;\n\
                 \n    }} else if (_ll_del_busy) {{\n\
                 \n      _fl_mem[_fl_wrp & {handle_mask:#x}] = _ll_slot;\n\
                 \n      _fl_wrp = (uint8_t)((_fl_wrp & {handle_mask:#x}) == {last} ? 0 : _fl_wrp + 1);\n\
                 \n      _ctrl_delete_head_resp_v = 1; _ctrl_delete_head_busy = 0;\n    }}\n\
                 \n    if (_ll_ins_take) {{\n\
                 \n      uint8_t _slot = _fl_mem[_fl_rdp & {handle_mask:#x}];\n\
                 \n      _ctrl_insert_head_resp_handle = _slot; _data_mem[_slot] = insert_head_req_data;\n\
                 \n      _fl_rdp = (uint8_t)((_fl_rdp & {handle_mask:#x}) == {last} ? 0 : _fl_rdp + 1); _ctrl_insert_head_busy = 1;\n\
                 \n    }} else if (_ll_ins_busy) {{\n\
                 \n      _next_mem[_ll_handle] = _ll_del_busy ? _ll_next : _ll_old;{tail}\
                 \n      _ctrl_insert_head_resp_v = 1; _ctrl_insert_head_busy = 0;\n    }}\n\
                 \n    if (_ll_ins_busy) _head_r = _ll_handle;\n\
                 \n    else if (_ll_del_busy) _head_r = _ll_next;\n\
                 \n    _fl_cnt = (uint8_t)(_ll_cnt - (_ll_ins_take ? 1 : 0) + (_ll_del_busy ? 1 : 0));\n"
            ));
        }
        // `next`, `prev` and `read_data` answer from the state before the
        // edge, as the SV does, so they run before any op that writes.
        let reads_only = |name: &str| matches!(name, "next" | "prev" | "read_data");
        let in_order = [true, false]
            .into_iter()
            .flat_map(|first| l.ops.iter().map(move |op| (first, op)));
        for (first, op) in in_order {
            if queue_pair || multi_queue || stack_pair {
                break;
            }
            let on = &op.name.name;
            if reads_only(on) != first {
                continue;
            }
            cpp.push_str(&format!("    // ── {on}\n"));
            match on.as_str() {
                "alloc" => cpp.push_str(&format!(
                    "    if (_ll_go_{on}) {{\n\
                     \n      uint8_t _slot = _fl_mem[_fl_rdp & {handle_mask:#x}];\n\
                     \n      _fl_rdp = (uint8_t)((_fl_rdp & {handle_mask:#x}) == {last} ? 0 : _fl_rdp + 1);\n\
                     \n      _fl_cnt--; _ctrl_{on}_resp_v = 1; _ctrl_{on}_resp_handle = _slot;\n    }}\n"
                )),
                "free" => cpp.push_str(&format!(
                    "    if (_ll_go_{on}) {{\n\
                     \n      _fl_mem[_fl_wrp & {handle_mask:#x}] = {on}_req_handle;\n\
                     \n      _fl_wrp = (uint8_t)((_fl_wrp & {handle_mask:#x}) == {last} ? 0 : _fl_wrp + 1); _fl_cnt++;\n    }}\n"
                )),
                "insert_head" | "insert_tail" if op.latency < 2 => {
                    // One cycle: every write lands at the accept edge.
                    let head = head_r_at(&format!("{on}_req_head_idx"));
                    let tail = tail_r_at(&format!("{on}_req_head_idx"));
                    let empty = if multi_head {
                        format!("(_length_r[{on}_req_head_idx] == 0)")
                    } else if list_len {
                        "(_len0 == 0)".to_string()
                    } else {
                        format!("(_fl_cnt == {depth})")
                    };
                    let inc_len = if multi_head {
                        format!(" _length_r[{on}_req_head_idx]++;")
                    } else {
                        String::new()
                    };
                    let link = if on == "insert_head" {
                        let prev = if has_doubly {
                            format!(" if (!_was_empty) _prev_mem[{head}] = _slot;")
                        } else {
                            String::new()
                        };
                        format!(
                            "_next_mem[_slot] = {head};{prev} {head} = _slot;\n      if (_was_empty) {tail} = _slot;"
                        )
                    } else {
                        let prev = if has_doubly {
                            format!(" _prev_mem[_slot] = {tail};")
                        } else {
                            String::new()
                        };
                        format!(
                            "if (!_was_empty) _next_mem[{tail}] = _slot;{prev} {tail} = _slot;\n      if (_was_empty) {head} = _slot;"
                        )
                    };
                    cpp.push_str(&format!(
                        "    if (_ll_go_{on}) {{\n\
                         \n      uint8_t _slot = _fl_mem[_fl_rdp & {handle_mask:#x}];\n\
                         \n      bool _was_empty = {empty};\n\
                         \n      _ctrl_{on}_resp_handle = _slot; _data_mem[_slot] = {on}_req_data;\n\
                         \n      {link}\n\
                         \n      _fl_rdp = (uint8_t)((_fl_rdp & {handle_mask:#x}) == {last} ? 0 : _fl_rdp + 1); _fl_cnt--;{len_inc}{inc_len}\n\
                         \n      _ctrl_{on}_resp_v = 1;\n    }}\n"
                    ));
                }
                "delete_head" if op.latency < 2 => {
                    // One cycle: the head moves and its slot is freed at the
                    // accept edge.
                    let head = head_r_at(&format!("{on}_req_head_idx"));
                    let dec_len = if multi_head {
                        format!(" _length_r[{on}_req_head_idx]--;")
                    } else {
                        String::new()
                    };
                    cpp.push_str(&format!(
                        "    if (_ll_go_{on}) {{\n\
                         \n      uint8_t _slot = {head};\n\
                         \n      _ctrl_{on}_resp_data = _ll_head_word;\n\
                         \n      _fl_mem[_fl_wrp & {handle_mask:#x}] = _slot;\n\
                         \n      _fl_wrp = (uint8_t)((_fl_wrp & {handle_mask:#x}) == {last} ? 0 : _fl_wrp + 1); _fl_cnt++;{len_dec}{dec_len}\n\
                         \n      {head} = _next_mem[_slot];\n\
                         \n      _ctrl_{on}_resp_v = 1;\n    }}\n"
                    ));
                }
                "insert_tail" => {
                    let head_busy = head_r_at(&format!("_ctrl_{on}_head_idx"));
                    let tail_busy = tail_r_at(&format!("_ctrl_{on}_head_idx"));
                    let empty_accept = if multi_head {
                        format!("(_length_r[{on}_req_head_idx] == 0)")
                    } else if list_len {
                        "(_len0 == 0)".to_string()
                    } else { format!("(_fl_cnt == {depth})") };
                    let latch_idx = if multi_head {
                        format!(" _ctrl_{on}_head_idx = {on}_req_head_idx;")
                    } else { String::new() };
                    let inc_len = if multi_head {
                        format!("_length_r[_ctrl_{on}_head_idx]++; ")
                    } else { String::new() };
                    let doubly = if has_doubly {
                        format!("_prev_mem[_ctrl_{on}_resp_handle] = {tail_busy};\n      ")
                    } else { String::new() };
                    cpp.push_str(&format!(
                        "    if (_ll_go_{on}) {{\n\
                         \n      uint8_t _slot = _fl_mem[_fl_rdp & {handle_mask:#x}];\n\
                         \n      _ctrl_{on}_resp_handle = _slot; _data_mem[_slot] = {on}_req_data;\n\
                         \n      _ctrl_{on}_was_empty = {empty_accept};{latch_idx}\n\
                         \n      _fl_rdp = (uint8_t)((_fl_rdp & {handle_mask:#x}) == {last} ? 0 : _fl_rdp + 1); _fl_cnt--;{len_inc} _ctrl_{on}_busy = 1;\n\
                         \n    }} else if (_ctrl_{on}_busy) {{\n\
                         \n      if (!_ctrl_{on}_was_empty) _next_mem[{tail_busy}] = _ctrl_{on}_resp_handle;\n\
                         \n      {doubly}\
                         \n      {tail_busy} = _ctrl_{on}_resp_handle;\n\
                         \n      if (_ctrl_{on}_was_empty) {head_busy} = _ctrl_{on}_resp_handle;\n\
                         \n      {inc_len}_ctrl_{on}_resp_v = 1; _ctrl_{on}_busy = 0;\n    }}\n"
                    ));
                }
                "insert_head" => {
                    let head_busy = head_r_at(&format!("_ctrl_{on}_head_idx"));
                    let tail_busy = tail_r_at(&format!("_ctrl_{on}_head_idx"));
                    let empty_accept = if multi_head {
                        format!("(_length_r[{on}_req_head_idx] == 0)")
                    } else if list_len {
                        "(_len0 == 0)".to_string()
                    } else { format!("(_fl_cnt == {depth})") };
                    let latch_idx = if multi_head {
                        format!(" _ctrl_{on}_head_idx = {on}_req_head_idx;")
                    } else { String::new() };
                    let inc_len = if multi_head {
                        format!("_length_r[_ctrl_{on}_head_idx]++; ")
                    } else { String::new() };
                    let doubly_insert_head = if has_doubly {
                        format!("if (!_ctrl_{on}_was_empty) _prev_mem[{head_busy}] = _ctrl_{on}_resp_handle;\n      ")
                    } else { String::new() };
                    cpp.push_str(&format!(
                        "    if (_ll_go_{on}) {{\n\
                         \n      uint8_t _slot = _fl_mem[_fl_rdp & {handle_mask:#x}];\n\
                         \n      _ctrl_{on}_resp_handle = _slot; _data_mem[_slot] = {on}_req_data;\n\
                         \n      _ctrl_{on}_was_empty = {empty_accept};{latch_idx}\n\
                         \n      _fl_rdp = (uint8_t)((_fl_rdp & {handle_mask:#x}) == {last} ? 0 : _fl_rdp + 1); _fl_cnt--;{len_inc} _ctrl_{on}_busy = 1;\n\
                         \n    }} else if (_ctrl_{on}_busy) {{\n\
                         \n      _next_mem[_ctrl_{on}_resp_handle] = {head_busy};\n\
                         \n      {doubly_insert_head}\
                         \n      {head_busy} = _ctrl_{on}_resp_handle;\n\
                         \n      if (_ctrl_{on}_was_empty) {tail_busy} = _ctrl_{on}_resp_handle;\n\
                         \n      {inc_len}_ctrl_{on}_resp_v = 1; _ctrl_{on}_busy = 0;\n    }}\n"
                    ));
                }
                "insert_after" => {
                    let latch_idx = if multi_head {
                        format!(" _ctrl_{on}_head_idx = {on}_req_head_idx;")
                    } else { String::new() };
                    let inc_len = if multi_head {
                        format!("_length_r[_ctrl_{on}_head_idx]++; ")
                    } else { String::new() };
                    // After the tail there is no successor: the new node is
                    // the tail, and its `next`, copied from the old tail, is
                    // stale.
                    let tail_busy = tail_r_at(&format!("_ctrl_{on}_head_idx"));
                    let mut doubly_insert_after = if has_doubly {
                        format!(
                            "_prev_mem[_ctrl_{on}_resp_handle] = _after;\n\
                             \n      if (!_at_tail) _prev_mem[_succ] = _ctrl_{on}_resp_handle;\n      "
                        )
                    } else { String::new() };
                    if keeps_tail {
                        doubly_insert_after.push_str(&format!(
                            "if (_at_tail) {tail_busy} = _ctrl_{on}_resp_handle;\n      "
                        ));
                    }
                    cpp.push_str(&format!(
                        "    if (_ll_go_{on}) {{\n\
                         \n      uint8_t _slot = _fl_mem[_fl_rdp & {handle_mask:#x}];\n\
                         \n      _ctrl_{on}_resp_handle = _slot; _data_mem[_slot] = {on}_req_data;\n\
                         \n      _ctrl_{on}_after_handle = {on}_req_handle;{latch_idx}\n\
                         \n      _next_mem[_slot] = _next_mem[{on}_req_handle];\n\
                         \n      _fl_rdp = (uint8_t)((_fl_rdp & {handle_mask:#x}) == {last} ? 0 : _fl_rdp + 1); _fl_cnt--;{len_inc} _ctrl_{on}_busy = 1;\n\
                         \n    }} else if (_ctrl_{on}_busy) {{\n\
                         \n      uint8_t _after = _ctrl_{on}_after_handle, _succ = _next_mem[_ctrl_{on}_resp_handle];\n\
                         \n      bool _at_tail = (_after == {tail_busy});\n\
                         \n      (void)_succ; (void)_at_tail;\n\
                         \n      _next_mem[_after] = _ctrl_{on}_resp_handle;\n\
                         \n      {doubly_insert_after}\
                         \n      {inc_len}_ctrl_{on}_resp_v = 1; _ctrl_{on}_busy = 0;\n    }}\n"
                    ));
                }
                "delete_head" => {
                    let head_acc = head_r_at(&format!("{on}_req_head_idx"));
                    let head_busy = head_r_at(&format!("_ctrl_{on}_head_idx"));
                    let latch_idx = if multi_head {
                        format!("_ctrl_{on}_head_idx = {on}_req_head_idx; ")
                    } else { String::new() };
                    let dec_len = if multi_head {
                        format!("_length_r[_ctrl_{on}_head_idx]--; ")
                    } else { String::new() };
                    let accept_suffix = if multi_head {
                        format!("; {latch_idx}_ctrl_{on}_busy = 1")
                    } else {
                        format!("; _ctrl_{on}_busy = 1")
                    };
                    cpp.push_str(&format!(
                        "    if (_ll_go_{on}) {{\n\
                         \n      _ctrl_{on}_resp_data = _ll_head_word; _ctrl_{on}_slot = {head_acc}{accept_suffix};\n\
                         \n    }} else if (_ctrl_{on}_busy) {{\n\
                         \n      _fl_mem[_fl_wrp & {handle_mask:#x}] = _ctrl_{on}_slot;\n\
                         \n      _fl_wrp = (uint8_t)((_fl_wrp & {handle_mask:#x}) == {last} ? 0 : _fl_wrp + 1); _fl_cnt++;{len_dec}\n\
                         \n      {head_busy} = _next_mem[_ctrl_{on}_slot];\n\
                         \n      {dec_len}_ctrl_{on}_resp_v = 1; _ctrl_{on}_busy = 0;\n    }}\n"
                    ));
                }
                "delete" => {
                    // Unlink the node with the given handle, then free its
                    // slot. Mirrors the SV: a doubly linked node is unlinked
                    // in the cycle after the accept; a singly linked one
                    // after a walk from the head, one node a cycle.
                    let head_acc = head_r_at(&format!("{on}_req_head_idx"));
                    let head_busy = head_r_at(&format!("_ctrl_{on}_head_idx"));
                    let tail_busy = tail_r_at(&format!("_ctrl_{on}_head_idx"));
                    let latch_idx = if multi_head {
                        format!(" _ctrl_{on}_head_idx = {on}_req_head_idx;")
                    } else { String::new() };
                    let dec_len = if multi_head {
                        format!("_length_r[_ctrl_{on}_head_idx]--; ")
                    } else { String::new() };
                    let free = format!(
                        "_fl_mem[_fl_wrp & {handle_mask:#x}] = _slot;\n\
                         \n        _fl_wrp = (uint8_t)((_fl_wrp & {handle_mask:#x}) == {last} ? 0 : _fl_wrp + 1); _fl_cnt++;{len_dec}\n\
                         \n        {dec_len}_ctrl_{on}_resp_v = 1; _ctrl_{on}_busy = 0;"
                    );
                    if has_doubly {
                        cpp.push_str(&format!(
                            "    if (_ll_go_{on}) {{\n\
                             \n      _ctrl_{on}_slot = {on}_req_handle;{latch_idx} _ctrl_{on}_busy = 1;\n\
                             \n    }} else if (_ctrl_{on}_busy) {{\n\
                             \n      {{\n\
                             \n        uint8_t _slot = _ctrl_{on}_slot, _n = _next_mem[_slot], _p = _prev_mem[_slot];\n\
                             \n        bool _at_head = (_slot == {head_busy}), _at_tail = (_slot == {tail_busy});\n\
                             \n        if (_at_head) {head_busy} = _n; else _next_mem[_p] = _n;\n\
                             \n        if (_at_tail) {tail_busy} = _p; else _prev_mem[_n] = _p;\n\
                             \n        {free}\n\
                             \n      }}\n    }}\n"
                        ));
                    } else {
                        cpp.push_str(&format!(
                            "    if (_ll_go_{on}) {{\n\
                             \n      _ctrl_{on}_slot = {on}_req_handle;{latch_idx} _ctrl_{on}_cur = {head_acc}; _ctrl_{on}_busy = 1;\n\
                             \n    }} else if (_ctrl_{on}_busy) {{\n\
                             \n      uint8_t _slot = _ctrl_{on}_slot, _cur = _ctrl_{on}_cur, _n = _next_mem[_slot];\n\
                             \n      bool _at_head = (_slot == {head_busy}), _at_tail = (_slot == {tail_busy});\n\
                             \n      bool _end = (_cur == {tail_busy});\n\
                             \n      if (_at_head || (!_end && _next_mem[_cur] == _slot)) {{\n\
                             \n        if (_at_head) {head_busy} = _n;\n\
                             \n        else {{ _next_mem[_cur] = _n; if (_at_tail) {tail_busy} = _cur; }}\n\
                             \n        {free}\n\
                             \n      }} else if (_end) {{\n\
                             \n        fprintf(stderr, \"ARCH-ERROR: {name}.{on}_req_handle: handle %u is not on the chain\\n\", (unsigned)_slot);\n\
                             \n        fflush(nullptr);\n\
                             \n        abort();\n\
                             \n      }} else {{\n\
                             \n        _ctrl_{on}_cur = _next_mem[_cur];\n\
                             \n      }}\n    }}\n"
                        ));
                    }
                }
                "read_data" | "write_data" | "next" | "prev"
                    if on.as_str() != "prev" || has_doubly =>
                {
                    // `resp_valid` is optional on these read/write ops — a
                    // `write_data` needs no response at all (spec §12.3), and a
                    // read op may be declared without the valid pulse. Emit the
                    // `_ctrl_<op>_resp_v = 1;` assignment only when the port
                    // exists; otherwise that member is never declared (every
                    // `_ctrl_<op>_resp_*` field is gated on its port) and the
                    // generated C++ fails to compile. The SV emitter already
                    // omits each response signal it has no port for, so this
                    // keeps the two backends in step.
                    let set_v = if op.ports.iter().any(|p| p.name.name == "resp_valid") {
                        format!(" _ctrl_{on}_resp_v = 1;")
                    } else {
                        String::new()
                    };
                    let body = match on.as_str() {
                        "read_data" => {
                            format!("_ctrl_{on}_resp_data = _data_mem[{on}_req_handle];{set_v}")
                        }
                        "write_data" => {
                            format!("_data_mem[{on}_req_handle] = {on}_req_data;{set_v}")
                        }
                        "next" => {
                            format!("_ctrl_{on}_resp_handle = _next_mem[{on}_req_handle];{set_v}")
                        }
                        // prev (doubly only, guarded by the arm pattern)
                        _ => {
                            format!("_ctrl_{on}_resp_handle = _prev_mem[{on}_req_handle];{set_v}")
                        }
                    };
                    cpp.push_str(&format!(
                        "    if ({on}_req_valid) {{\n\
                         \n      {body}\n    }}\n"
                    ))
                }
                _ => {}
            }
        }
        cpp.push_str("  }\n}\n");

        if self.debug {
            let mut debug_ports: Vec<SimpleDebugPort> = Vec::new();
            for p in &l.ports {
                if is_clk_or_rst(&p.name.name) {
                    continue;
                }
                if matches!(&p.ty, TypeExpr::Clock(_)) {
                    continue;
                }
                if p.bus_info.is_some() || ty_references_named(&p.ty) {
                    continue;
                }
                let dir = match p.direction {
                    crate::ast::Direction::In => "in",
                    crate::ast::Direction::Out => "out",
                }
                .to_string();
                let bits = type_bits_te_with_params(&p.ty, &l.params);
                let cpp_ty = port_cpp_ty(&p.ty);
                debug_ports.push(SimpleDebugPort {
                    name: p.name.name.clone(),
                    cpp_ty,
                    bits,
                    dir,
                });
            }
            for op in &l.ops {
                for p in &op.ports {
                    if p.bus_info.is_some() || ty_references_named(&p.ty) {
                        continue;
                    }
                    let dir = match p.direction {
                        crate::ast::Direction::In => "in",
                        crate::ast::Direction::Out => "out",
                    }
                    .to_string();
                    let bits = type_bits_te_with_params(&p.ty, &l.params);
                    let cpp_ty = port_cpp_ty(&p.ty);
                    debug_ports.push(SimpleDebugPort {
                        name: format!("{}_{}", op.name.name, p.name.name),
                        cpp_ty,
                        bits,
                        dir,
                    });
                }
            }
            emit_simple_debug_impl(&mut cpp, &class, name, &debug_ports, Some(&clk_name));
        }

        let extra_sigs: Vec<(&str, &str, u32)> = vec![];
        add_trace_to_simple_construct(
            &mut h,
            &mut cpp,
            &class,
            name,
            &l.ports,
            &extra_sigs,
            &l.params,
        );
        h.push_str("};\n");

        SimModel {
            class_name: class,
            header: h,
            impl_: cpp,
        }
    }
}
