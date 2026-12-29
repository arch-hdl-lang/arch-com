//! `gen_pipeline` emitter + its helpers — extracted from
//! `sim_codegen/mod.rs`. Lives in a submodule of `sim_codegen` so
//! `super::` keeps visibility of the shared free-function helpers without
//! widening visibility modifiers on them.

use std::collections::{HashMap, HashSet};

use super::*;
use super::{SimCodegen, SimModel};
use crate::ast::*;

/// Width used for integer masks in the native pipeline model. Aggregate C++
/// values (notably named structs) are assigned directly and must not receive
/// the legacy 32-bit scalar fallback mask.
fn pipeline_scalar_bits(ty: &TypeExpr, params: &[ParamDecl]) -> u32 {
    match ty {
        TypeExpr::UInt(_)
        | TypeExpr::SInt(_)
        | TypeExpr::Bool
        | TypeExpr::Bit
        | TypeExpr::FP32
        | TypeExpr::BF16
        | TypeExpr::FP8E4M3
        | TypeExpr::FP8E5M2
        | TypeExpr::FP4E2M1
        | TypeExpr::FP6E2M3
        | TypeExpr::FP6E3M2
        | TypeExpr::E8M0
        | TypeExpr::UE4M3
        | TypeExpr::ScaledVec(_, _, _) => type_bits_te_with_params(ty, params),
        _ => 0,
    }
}

impl<'a> SimCodegen<'a> {
    pub(crate) fn gen_pipeline(&self, p: &PipelineDecl) -> SimModel {
        // Float formats for this pipeline's scope: ports, stage decls, and
        // cross-stage `Stage.reg` compound keys. Drives float-op dispatch
        // in pipeline_sim_expr — without it, FP32 stage math emitted
        // integer ops on the bit patterns.
        {
            let mut fm: HashMap<String, FpFmt> = HashMap::new();
            for port in &p.common.ports {
                if let Some(f) = type_float_fmt(&port.ty) {
                    fm.insert(port.name.name.clone(), f);
                }
            }
            for st in &p.stages {
                for bi in &st.body {
                    match bi {
                        ModuleBodyItem::RegDecl(r) => {
                            if let Some(f) = type_float_fmt(&r.ty) {
                                fm.insert(r.name.name.clone(), f);
                                fm.insert(format!("{}.{}", st.name.name, r.name.name), f);
                            }
                        }
                        ModuleBodyItem::WireDecl(w) => {
                            if let Some(f) = type_float_fmt(&w.ty) {
                                fm.insert(w.name.name.clone(), f);
                            }
                        }
                        ModuleBodyItem::LetBinding(l) => {
                            if let Some(f) = l.ty.as_ref().and_then(type_float_fmt) {
                                fm.insert(l.name.name.clone(), f);
                            }
                        }
                        _ => {}
                    }
                }
            }
            *self.pipeline_float_names.borrow_mut() = fm;
        }
        // Single-dimension `Vec<scalar, N>` input ports → element array +
        // element-access lowering (arch-com#1194). Narrow scope: scalar
        // element type with a foldable width ≤64b and a foldable count.
        // Nested Vec, struct/named elements, wide (>64b) elements, and
        // output Vec ports keep the legacy scalar member/bit-select path.
        {
            let mut vp: HashMap<String, (String, u32, u64)> = HashMap::new();
            for port in &p.common.ports {
                if port.bus_info.is_some() || port.direction != Direction::In {
                    continue;
                }
                let TypeExpr::Vec(elem, count_expr) = &port.ty else {
                    continue;
                };
                // Reject nested Vec and aggregate element types.
                if !matches!(
                    elem.as_ref(),
                    TypeExpr::UInt(_) | TypeExpr::SInt(_) | TypeExpr::Bool | TypeExpr::Bit
                ) {
                    continue;
                }
                let elem_bits = type_bits_te_with_params(elem, &p.common.params);
                if elem_bits == 0 || elem_bits > 64 {
                    continue;
                }
                let Some(count) = try_eval_const_expr_with_params(count_expr, &p.common.params)
                else {
                    continue;
                };
                let elem_cpp = cpp_internal_type_with_params(elem, &p.common.params);
                vp.insert(port.name.name.clone(), (elem_cpp, elem_bits, count));
            }
            *self.pipeline_vec_ports.borrow_mut() = vp;
        }
        let name = &p.name.name;
        let class = format!("V{name}");
        let _enum_map = build_enum_map(self.symbols);

        let port_names: HashSet<String> = p.ports.iter().map(|pt| pt.name.name.clone()).collect();
        let stage_names: Vec<String> = p.stages.iter().map(|s| s.name.name.clone()).collect();
        let stage_prefixes: Vec<String> = stage_names.iter().map(|s| s.to_lowercase()).collect();
        let wait_stage_flags: Vec<bool> =
            p.stages.iter().map(Self::pipeline_stage_has_wait).collect();
        let has_any_wait_stage = wait_stage_flags.iter().any(|f| *f);

        // Flatten stage registers and let bindings
        struct StageReg {
            prefixed: String,
            ty: String,
            init_val: String,
            reset_val: Option<String>,
            reset_cond: Option<String>,
            reset_is_async: bool,
            bits: u32,
            is_let: bool,
        }
        let mut all_regs: Vec<StageReg> = Vec::new();
        let mut stage_reg_names: Vec<HashSet<String>> = Vec::new();

        for (si, stage) in p.stages.iter().enumerate() {
            let prefix = &stage_prefixes[si];
            let mut names_set = HashSet::new();
            for item in &stage.body {
                match item {
                    ModuleBodyItem::RegDecl(r) => {
                        let prefixed = format!("{}_{}", prefix, r.name.name);
                        let ty = cpp_internal_type_with_params(&r.ty, &p.common.params);
                        let bits = pipeline_scalar_bits(&r.ty, &p.common.params);
                        let init_val = r
                            .init
                            .as_ref()
                            .map(|expr| {
                                Self::pipeline_value_expr(expr, &p.common.params, &_enum_map)
                            })
                            .unwrap_or_else(|| "0".to_string());
                        let reset_val =
                            Self::pipeline_reset_value(&r.reset, &p.common.params, &_enum_map);
                        let reset_info = resolve_reg_reset_info(&r.reset, &p.ports);
                        let reset_cond = reset_info.as_ref().map(|(signal, _, is_low)| {
                            if *is_low {
                                format!("(!{signal})")
                            } else {
                                signal.clone()
                            }
                        });
                        let reset_is_async = reset_info.is_some_and(|(_, is_async, _)| is_async);
                        names_set.insert(r.name.name.clone());
                        all_regs.push(StageReg {
                            prefixed,
                            ty,
                            init_val,
                            reset_val,
                            reset_cond,
                            reset_is_async,
                            bits,
                            is_let: false,
                        });
                    }
                    ModuleBodyItem::LetBinding(l) => {
                        // ty=None means assignment to existing port/wire — skip as new binding
                        if l.ty.is_none() {
                            continue;
                        }
                        let prefixed = format!("{}_{}", prefix, l.name.name);
                        let ty = if let Some(ref te) = l.ty {
                            cpp_internal_type_with_params(te, &p.common.params)
                        } else {
                            "uint32_t".to_string()
                        };
                        let bits = if let Some(ref te) = l.ty {
                            pipeline_scalar_bits(te, &p.common.params)
                        } else {
                            32
                        };
                        names_set.insert(l.name.name.clone());
                        all_regs.push(StageReg {
                            prefixed,
                            ty,
                            init_val: String::new(),
                            reset_val: None,
                            reset_cond: None,
                            reset_is_async: false,
                            bits,
                            is_let: true,
                        });
                    }
                    _ => {}
                }
            }
            stage_reg_names.push(names_set);
        }

        let mut reg_names: HashSet<String> = HashSet::new();
        let mut let_names: HashSet<String> = HashSet::new();
        let mut widths: HashMap<String, u32> = HashMap::new();
        for sr in &all_regs {
            if sr.is_let {
                let_names.insert(sr.prefixed.clone());
            } else {
                reg_names.insert(sr.prefixed.clone());
            }
            widths.insert(sr.prefixed.clone(), sr.bits);
        }
        for (si, prefix) in stage_prefixes.iter().enumerate() {
            reg_names.insert(format!("{}_valid_r", prefix));
            widths.insert(format!("{}_valid_r", prefix), 1);
            if wait_stage_flags[si] {
                reg_names.insert(format!("{}_fsm_state", prefix));
                widths.insert(format!("{}_fsm_state", prefix), 32);
            }
        }
        // Add port widths. A `Vec<scalar, N>` input port is registered at its
        // packed total (`elem_bits * N`) so the shared `cpp_expr` width
        // inference recovers the element width as total/count; all other
        // ports keep the scalar width (0 for aggregates). arch-com#1194.
        {
            let vp = self.pipeline_vec_ports.borrow();
            for pt in &p.ports {
                let bits = if let Some((_, elem_bits, count)) = vp.get(&pt.name.name) {
                    (*elem_bits as u64 * *count) as u32
                } else {
                    pipeline_scalar_bits(&pt.ty, &p.common.params)
                };
                widths.insert(pt.name.name.clone(), bits);
            }
        }

        // ── Collect implicit wires (comb-block LHS targets + inst output
        // connection targets that aren't ports/regs/lets). These need to
        // be declared as members so eval_comb-emitted writes and seq-block
        // reads both compile. Type is inferred by walking the stage body
        // to find a consumer register or matching sub-port type.
        struct ImplicitWire {
            name: String,
            prefixed: String,
            ty_cpp: String,
            bits: u32,
        }
        let mut implicit_wires: Vec<Vec<ImplicitWire>> = Vec::new();
        for (si, stage) in p.stages.iter().enumerate() {
            let prefix = &stage_prefixes[si];
            let mut wires: Vec<ImplicitWire> = Vec::new();
            // Helper: find a consumer reg's TypeExpr (e.g. `alu_result <= alu_out`).
            let consumer_ty = |target: &str| -> Option<TypeExpr> {
                for it in &stage.body {
                    if let ModuleBodyItem::RegBlock(rb) = it {
                        for stmt in &rb.stmts {
                            if let Stmt::Assign(a) = stmt {
                                if let ExprKind::Ident(rhs) = &a.value.kind {
                                    if rhs == target {
                                        if let ExprKind::Ident(lhs) = &a.target.kind {
                                            for it2 in &stage.body {
                                                if let ModuleBodyItem::RegDecl(r) = it2 {
                                                    if r.name.name == *lhs {
                                                        return Some(r.ty.clone());
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                None
            };
            // Pass 1: comb-block LHS targets.
            fn walk_comb_targets(stmts: &[Stmt], out: &mut Vec<String>) {
                for s in stmts {
                    match s {
                        Stmt::Assign(a) => {
                            if let ExprKind::Ident(n) = &a.target.kind {
                                out.push(n.clone());
                            }
                        }
                        Stmt::IfElse(ie) => {
                            walk_comb_targets(&ie.then_stmts, out);
                            walk_comb_targets(&ie.else_stmts, out);
                        }
                        Stmt::For(f) => {
                            walk_comb_targets(&f.body, out);
                        }
                        _ => {}
                    }
                }
            }
            let is_known = |n: &str, wires: &Vec<ImplicitWire>| -> bool {
                port_names.contains(n)
                    || stage_reg_names[si].contains(n)
                    || wires.iter().any(|w| w.name == n)
            };
            for it in &stage.body {
                if let ModuleBodyItem::CombBlock(cb) = it {
                    let mut targets = Vec::new();
                    walk_comb_targets(&cb.stmts, &mut targets);
                    for t in targets {
                        if is_known(&t, &wires) {
                            continue;
                        }
                        let ty_te = consumer_ty(&t).unwrap_or(TypeExpr::UInt(Box::new(Expr::new(
                            ExprKind::Literal(LitKind::Dec(32)),
                            p.span,
                        ))));
                        let bits = pipeline_scalar_bits(&ty_te, &p.common.params);
                        let ty_cpp = cpp_internal_type_with_params(&ty_te, &p.common.params);
                        wires.push(ImplicitWire {
                            name: t.clone(),
                            prefixed: format!("{prefix}_{t}"),
                            ty_cpp,
                            bits,
                        });
                    }
                }
            }
            // Pass 2: inst-output connection targets.
            for it in &stage.body {
                if let ModuleBodyItem::Inst(inst) = it {
                    let sub_ports = self.lookup_inst_ports(&inst.module_name.name);
                    for conn in &inst.connections {
                        if conn.direction != ConnectDir::Output {
                            continue;
                        }
                        let ExprKind::Ident(target) = &conn.signal.kind else {
                            continue;
                        };
                        if is_known(target, &wires) {
                            continue;
                        }
                        // Type from sub-module's matching port, fall back to consumer reg.
                        let ty_te = sub_ports
                            .iter()
                            .find(|sp| sp.name.name == conn.port_name.name)
                            .map(|sp| sp.ty.clone())
                            .or_else(|| consumer_ty(target))
                            .unwrap_or(TypeExpr::UInt(Box::new(Expr::new(
                                ExprKind::Literal(LitKind::Dec(32)),
                                p.span,
                            ))));
                        let bits = pipeline_scalar_bits(&ty_te, &p.common.params);
                        let ty_cpp = cpp_internal_type_with_params(&ty_te, &p.common.params);
                        wires.push(ImplicitWire {
                            name: target.clone(),
                            prefixed: format!("{prefix}_{target}"),
                            ty_cpp,
                            bits,
                        });
                    }
                }
            }
            implicit_wires.push(wires);
        }
        // Register implicit wires in name-resolution sets so reads/writes
        // resolve to `<prefix>_<name>` (matching the let-binding convention).
        for (si, wires) in implicit_wires.iter().enumerate() {
            for w in wires {
                stage_reg_names[si].insert(w.name.clone());
                let_names.insert(w.prefixed.clone());
                widths.insert(w.prefixed.clone(), w.bits);
            }
        }

        // Collect insts per stage for codegen.
        let stage_insts: Vec<Vec<&InstDecl>> = p
            .stages
            .iter()
            .map(|s| {
                s.body
                    .iter()
                    .filter_map(|it| {
                        if let ModuleBodyItem::Inst(i) = it {
                            Some(i)
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .collect();

        let (rst_name, rst_is_async, is_low) = extract_reset_info(&p.ports);
        let rst_cond = if is_low {
            format!("(!{})", rst_name)
        } else {
            rst_name.clone()
        };
        let clk_name = p
            .ports
            .iter()
            .find(|pt| matches!(pt.ty, TypeExpr::Clock(_)))
            .map(|pt| pt.name.name.clone())
            .unwrap_or("clk".to_string());

        // ── Header ──
        let mut h = String::new();
        h.push_str(
            "#pragma once\n#include <cstdint>\n#include <cstdio>\n#include <cstring>\n#include \"verilated.h\"\n",
        );
        let has_structs = p.ports.iter().any(|port| ty_references_named(&port.ty))
            || p.stages.iter().any(|stage| {
                stage.body.iter().any(|item| match item {
                    ModuleBodyItem::RegDecl(reg) => ty_references_named(&reg.ty),
                    ModuleBodyItem::WireDecl(wire) => ty_references_named(&wire.ty),
                    ModuleBodyItem::LetBinding(binding) => {
                        binding.ty.as_ref().is_some_and(ty_references_named)
                    }
                    _ => false,
                })
            });
        if has_structs {
            h.push_str("#include \"VStructs.h\"\n");
        }
        if self.source_has_functions() {
            h.push_str("#include \"VFunctions.h\"\n");
        }
        // Include sub-module headers for any insts inside stages.
        let mut included: HashSet<String> = HashSet::new();
        for stage_list in &stage_insts {
            for inst in stage_list {
                if included.insert(inst.module_name.name.clone()) {
                    h.push_str(&format!("#include \"V{}.h\"\n", inst.module_name.name));
                }
            }
        }
        h.push('\n');
        let mut pipeline_param_macros: Vec<(String, u64)> = Vec::new();
        for param in &p.params {
            if matches!(param.kind, ParamKind::Const | ParamKind::WidthConst(..)) {
                if let Some(ref def) = param.default {
                    let val = eval_const_expr_with_params(def, &p.common.params);
                    pipeline_param_macros.push((param.name.name.clone(), val));
                    h.push_str(&format!(
                        "#ifndef {}\n#define {} {val}ULL\n#define ARCH_SIM_{class}_DEFINED_{}\n#endif\n",
                        param.name.name, param.name.name, param.name.name
                    ));
                }
            }
        }
        h.push_str(&format!("\nclass {class} {{\npublic:\n"));
        {
            let vp = self.pipeline_vec_ports.borrow();
            for pt in &p.ports {
                if let Some((elem_cpp, _bits, count)) = vp.get(&pt.name.name) {
                    // Vec input port: source-level array `name[N]` plus the
                    // historical flat lane names (`name_0`, …) as references
                    // into that array, mirroring the module emitter so C++/
                    // HARC testbenches can drive either form.
                    h.push_str(&format!("  {elem_cpp} {}[{count}];\n", pt.name.name));
                    for i in 0..*count {
                        h.push_str(&format!("  {elem_cpp}& {}_{i};\n", pt.name.name));
                    }
                } else {
                    h.push_str(&format!(
                        "  {} {};\n",
                        cpp_port_type_with_params(&pt.ty, &p.common.params),
                        pt.name.name
                    ));
                }
            }
        }
        h.push('\n');

        // Constructor. Vec input ports contribute per-element alias inits
        // (`name_0(name[0])`, …) in declaration order; the backing array is
        // zeroed in the ctor body (a C array is not list-initializable here).
        let mut inits: Vec<String> = Vec::new();
        {
            let vp = self.pipeline_vec_ports.borrow();
            for pt in &p.ports {
                if let Some((_elem_cpp, _bits, count)) = vp.get(&pt.name.name) {
                    for i in 0..*count {
                        inits.push(format!("{}_{i}({}[{i}])", pt.name.name, pt.name.name));
                    }
                } else {
                    inits.push(format!("{}(0)", pt.name.name));
                }
            }
        }
        inits.push("_clk_prev(0)".to_string());
        for sr in &all_regs {
            if !sr.is_let {
                inits.push(format!("_{}({})", sr.prefixed, sr.init_val));
            }
        }
        for prefix in &stage_prefixes {
            inits.push(format!("_{}_valid_r(0)", prefix));
        }
        for (si, prefix) in stage_prefixes.iter().enumerate() {
            if wait_stage_flags[si] {
                inits.push(format!("_{}_fsm_state(0)", prefix));
            }
        }
        for stage_wires in &implicit_wires {
            for w in stage_wires {
                inits.push(format!("{}(0)", w.prefixed));
            }
        }
        let ctor_body = {
            let vp = self.pipeline_vec_ports.borrow();
            let mut body = String::new();
            for pt in &p.ports {
                if vp.contains_key(&pt.name.name) {
                    body.push_str(&format!(
                        " memset({n}, 0, sizeof({n})); memset(_{n}, 0, sizeof(_{n}));",
                        n = pt.name.name
                    ));
                }
            }
            body
        };
        h.push_str(&format!(
            "  {class}() : {} {{{ctor_body} }}\n\n",
            inits.join(", ")
        ));

        h.push_str("  void eval();\n  void eval_posedge();\n  void eval_comb();\n");
        h.push_str("  void _do_reset();\n  void final_() {}\n");
        h.push_str("  void trace_open(const char*) {}\n  void trace_dump(uint64_t) {}\n  void trace_close() {}\n");
        if self.debug {
            h.push_str("  void _debug_log_ports();\n");
        }
        h.push_str("\nprivate:\n");
        h.push_str("  uint8_t _clk_prev;\n");
        // Internal backing array for each Vec input port. Body reads resolve
        // to `_name[i]` (via `resolve_name`'s port∩vec branch); `eval_comb`
        // refreshes it from the public `name[]` array each pass. Mirrors the
        // module emitter (arch-com#1194).
        {
            let vp = self.pipeline_vec_ports.borrow();
            for pt in &p.ports {
                if let Some((elem_cpp, _bits, count)) = vp.get(&pt.name.name) {
                    h.push_str(&format!("  {elem_cpp} _{}[{count}];\n", pt.name.name));
                }
            }
        }
        for sr in &all_regs {
            if !sr.is_let {
                h.push_str(&format!("  {} _{};\n", sr.ty, sr.prefixed));
            }
        }
        for prefix in &stage_prefixes {
            h.push_str(&format!("  uint8_t _{}_valid_r;\n", prefix));
        }
        for (si, prefix) in stage_prefixes.iter().enumerate() {
            if wait_stage_flags[si] {
                h.push_str(&format!("  uint32_t _{}_fsm_state;\n", prefix));
            }
        }
        // Implicit wires (comb-block LHS targets and inst-output drivers).
        for stage_wires in &implicit_wires {
            for w in stage_wires {
                h.push_str(&format!("  {} {};\n", w.ty_cpp, w.prefixed));
            }
        }
        // Sub-instance members (one per inst inside any stage).
        for stage_list in &stage_insts {
            for inst in stage_list {
                h.push_str(&format!(
                    "  V{} _inst_{};\n",
                    inst.module_name.name, inst.name.name
                ));
            }
        }
        if self.debug {
            let debug_ports = collect_simple_debug_ports(&p.ports, &p.common.params);
            emit_simple_debug_header(&mut h, &debug_ports);
        }
        h.push_str("};\n");
        for (name, _) in &pipeline_param_macros {
            h.push_str(&format!(
                "#ifdef ARCH_SIM_{class}_DEFINED_{name}\n#undef {name}\n#undef ARCH_SIM_{class}_DEFINED_{name}\n#endif\n"
            ));
        }

        // ── Implementation ──
        let mut cpp = String::new();
        cpp.push_str(&format!("#include \"V{name}.h\"\n\n"));
        for (name, value) in &pipeline_param_macros {
            cpp.push_str(&format!(
                "#ifndef {name}\n#define {name} {value}ULL\n#endif\n"
            ));
        }
        if !pipeline_param_macros.is_empty() {
            cpp.push('\n');
        }
        if self.debug {
            cpp.push_str(&format!(
                "void {class}::eval() {{ eval_comb(); eval_posedge(); eval_comb(); _debug_log_ports(); }}\n\n"
            ));
        } else {
            cpp.push_str(&format!(
                "void {class}::eval() {{ eval_comb(); eval_posedge(); eval_comb(); }}\n\n"
            ));
        }

        // reset()
        cpp.push_str(&format!("void {class}::_do_reset() {{\n"));
        for prefix in &stage_prefixes {
            cpp.push_str(&format!("  _{}_valid_r = 0;\n", prefix));
        }
        for (si, prefix) in stage_prefixes.iter().enumerate() {
            if wait_stage_flags[si] {
                cpp.push_str(&format!("  _{}_fsm_state = 0;\n", prefix));
            }
        }
        cpp.push_str("}\n\n");

        // eval_posedge()
        cpp.push_str(&format!("void {class}::eval_posedge() {{\n"));
        cpp.push_str(&format!(
            "  bool _rising = ({clk_name} && !_clk_prev);\n  _clk_prev = {clk_name};\n"
        ));
        // Async resets take effect on assertion even when there is no clock
        // edge. They are also emitted inside the rising-edge block below so
        // reset keeps priority over normal stage updates on a coincident edge.
        for sr in &all_regs {
            if !sr.reset_is_async {
                continue;
            }
            let (Some(cond), Some(value)) = (&sr.reset_cond, &sr.reset_val) else {
                continue;
            };
            cpp.push_str(&format!(
                "  if ({cond}) {{ _{} = {value}; }}\n",
                sr.prefixed
            ));
        }
        if rst_is_async {
            cpp.push_str(&format!("  if ({rst_cond}) {{ _do_reset(); }}\n"));
        }
        cpp.push_str("  if (_rising) {\n");

        // Evaluate let bindings first (they are combinational and may be referenced in seq blocks)
        for (si, stage) in p.stages.iter().enumerate() {
            let prefix = &stage_prefixes[si];
            for item in &stage.body {
                if let ModuleBodyItem::LetBinding(l) = item {
                    let val = self.pipeline_sim_expr(
                        &l.value,
                        prefix,
                        si,
                        &stage_names,
                        &stage_prefixes,
                        &stage_reg_names,
                        &port_names,
                        &reg_names,
                        &let_names,
                        &widths,
                        &_enum_map,
                        &p.common.params,
                    );
                    let ty = if let Some(ref te) = l.ty {
                        cpp_internal_type_with_params(te, &p.common.params)
                    } else {
                        "uint32_t".to_string()
                    };
                    let bits = if let Some(ref te) = l.ty {
                        pipeline_scalar_bits(te, &p.common.params)
                    } else {
                        32
                    };
                    let mask = if bits > 0 && bits < 64 {
                        format!(" & 0x{:X}ULL", (1u64 << bits) - 1)
                    } else {
                        String::new()
                    };
                    cpp.push_str(&format!(
                        "      {ty} {}_{} = ({val}){mask};\n",
                        prefix, l.name.name
                    ));
                }
            }
        }

        // ── Stall signals ────────────────────────────────────────────────
        // Mirrors src/codegen/pipeline.rs: per-stage stall is the union of
        // its `stall when` condition, the pipeline-wide global stalls, and
        // any downstream stage's stall (back-pressure). Computed in reverse
        // stage order so each stage sees its downstream's resolved value.
        let has_per_stage_stall = p.stages.iter().any(|s| s.stall_cond.is_some());
        let has_global_stall = !p.stall_conds.is_empty();
        let has_any_stall = has_per_stage_stall || has_global_stall || has_any_wait_stage;
        if has_global_stall {
            let parts: Vec<String> = p
                .stall_conds
                .iter()
                .map(|c| {
                    self.pipeline_sim_expr(
                        &c.condition,
                        "",
                        0,
                        &stage_names,
                        &stage_prefixes,
                        &stage_reg_names,
                        &port_names,
                        &reg_names,
                        &let_names,
                        &widths,
                        &_enum_map,
                        &p.common.params,
                    )
                })
                .collect();
            cpp.push_str(&format!(
                "      bool _pipeline_stall = ({});\n",
                parts.join(" || ")
            ));
        }
        if has_any_stall {
            for si in (0..p.stages.len()).rev() {
                let prefix = &stage_prefixes[si];
                let mut parts: Vec<String> = Vec::new();
                if let Some(ref cond) = p.stages[si].stall_cond {
                    let s = self.pipeline_sim_expr(
                        cond,
                        prefix,
                        si,
                        &stage_names,
                        &stage_prefixes,
                        &stage_reg_names,
                        &port_names,
                        &reg_names,
                        &let_names,
                        &widths,
                        &_enum_map,
                        &p.common.params,
                    );
                    parts.push(format!("({s})"));
                }
                if wait_stage_flags[si] {
                    parts.push(format!("(_{prefix}_fsm_state != 0)"));
                }
                if has_global_stall {
                    parts.push("_pipeline_stall".to_string());
                }
                if si + 1 < p.stages.len() {
                    parts.push(format!("_{}_stall", stage_prefixes[si + 1]));
                }
                let expr = if parts.is_empty() {
                    "false".to_string()
                } else {
                    parts.join(" || ")
                };
                cpp.push_str(&format!("      bool _{prefix}_stall = ({expr});\n"));
            }
        }

        // Sample flush predicates before updating any stage.
        for (index, flush) in p.flush_directives.iter().enumerate() {
            let cond = self.pipeline_sim_expr(
                &flush.condition,
                "",
                0,
                &stage_names,
                &stage_prefixes,
                &stage_reg_names,
                &port_names,
                &reg_names,
                &let_names,
                &widths,
                &_enum_map,
                &p.common.params,
            );
            cpp.push_str(&format!("      const bool _flush_{index} = ({cond});\n"));
        }

        // Process stages in reverse order so later stages read old values
        // (mimics SV non-blocking assignment semantics)
        for si in (0..p.stages.len()).rev() {
            let stage = &p.stages[si];
            let prefix = &stage_prefixes[si];
            if wait_stage_flags[si] {
                self.emit_pipeline_sim_wait_stage(
                    &mut cpp,
                    stage,
                    prefix,
                    si,
                    &stage_names,
                    &stage_prefixes,
                    &stage_reg_names,
                    &port_names,
                    &reg_names,
                    &let_names,
                    &widths,
                    &_enum_map,
                    &p.common.params,
                    6,
                );
                continue;
            }
            // When stall is in play, this stage advances only if not stalled.
            // valid_r propagation: if upstream is stalled, insert a bubble.
            let (open_guard, close_guard, indent_extra) = if has_any_stall {
                (
                    format!("      if (!_{prefix}_stall) {{\n"),
                    "      }\n".to_string(),
                    2,
                )
            } else {
                (String::new(), String::new(), 0)
            };
            cpp.push_str(&open_guard);
            let pad = " ".repeat(6 + indent_extra);
            if si == 0 {
                cpp.push_str(&format!("{pad}_{prefix}_valid_r = 1;\n"));
            } else {
                let prev = &stage_prefixes[si - 1];
                if has_any_stall {
                    // Bubble when prev stage is stalled (upstream can't deliver).
                    cpp.push_str(&format!(
                        "{pad}_{prefix}_valid_r = _{prev}_stall ? 0 : _{prev}_valid_r;\n"
                    ));
                } else {
                    cpp.push_str(&format!("{pad}_{prefix}_valid_r = _{prev}_valid_r;\n"));
                }
            }
            // Stage `log(...)` statements mirror the SV *control* process: they
            // run only when not in reset and read stage registers at their
            // pre-edge value. Emit the logs-only pass (data assigns dropped)
            // gated by `!rst` and BEFORE the data loop below, which performs the
            // blocking `=` updates. Reversing this order would print the
            // post-update value and diverge from SV's NBA read. (#1131)
            let logs_present = stage.body.iter().any(|item| {
                matches!(item, ModuleBodyItem::RegBlock(rb)
                    if rb.stmts.iter().any(Self::pipeline_stmt_contains_log))
            });
            if logs_present {
                cpp.push_str(&format!("{pad}if (!({rst_cond})) {{\n"));
                for item in &stage.body {
                    if let ModuleBodyItem::RegBlock(rb) = item {
                        for stmt in &rb.stmts {
                            self.emit_pipeline_sim_stage_log(
                                &mut cpp,
                                stmt,
                                prefix,
                                si,
                                &stage_names,
                                &stage_prefixes,
                                &stage_reg_names,
                                &port_names,
                                &reg_names,
                                &let_names,
                                &widths,
                                &_enum_map,
                                &p.common.params,
                                8 + indent_extra,
                            );
                        }
                    }
                }
                cpp.push_str(&format!("{pad}}}\n"));
            }
            for item in &stage.body {
                if let ModuleBodyItem::RegBlock(rb) = item {
                    for stmt in &rb.stmts {
                        self.emit_pipeline_sim_stmt(
                            &mut cpp,
                            stmt,
                            prefix,
                            si,
                            &stage_names,
                            &stage_prefixes,
                            &stage_reg_names,
                            &port_names,
                            &reg_names,
                            &let_names,
                            &widths,
                            &_enum_map,
                            &p.common.params,
                            6 + indent_extra,
                        );
                    }
                }
            }
            cpp.push_str(&close_guard);
        }
        for (index, flush) in p.flush_directives.iter().enumerate() {
            let Some(si) = stage_names
                .iter()
                .position(|name| *name == flush.target_stage.name)
            else {
                continue;
            };
            let target = &stage_prefixes[si];
            cpp.push_str(&format!(
                "      if (_flush_{index}) {{\n        _{target}_valid_r = 0;\n"
            ));
            if wait_stage_flags[si] {
                cpp.push_str(&format!("        _{target}_fsm_state = 0;\n"));
            }
            if flush.clear {
                for item in &p.stages[si].body {
                    if let ModuleBodyItem::RegDecl(r) = item {
                        if let Some(value) =
                            Self::pipeline_reset_value(&r.reset, &p.common.params, &_enum_map)
                        {
                            cpp.push_str(&format!(
                                "        _{target}_{} = {value};\n",
                                r.name.name
                            ));
                        }
                    }
                }
            }
            cpp.push_str("      }\n");
        }
        // Per-register reset semantics: normal stage updates occur on every
        // rising edge, then each declared reset overrides only its register.
        // `reset none` therefore continues updating during unrelated resets.
        for sr in &all_regs {
            let (Some(cond), Some(value)) = (&sr.reset_cond, &sr.reset_val) else {
                continue;
            };
            cpp.push_str(&format!(
                "    if ({cond}) {{ _{} = {value}; }}\n",
                sr.prefixed
            ));
        }
        // Generated valid/FSM state remains owned by the pipeline control reset.
        cpp.push_str(&format!("    if ({rst_cond}) {{ _do_reset(); }}\n"));
        cpp.push_str("  }\n}\n\n");

        // eval_comb()
        cpp.push_str(&format!("void {class}::eval_comb() {{\n"));
        // Public → internal bridge for Vec input ports: refresh `_name[]` from
        // the testbench-facing `name[]` array before any body read. Runs at
        // the top of eval_comb, which precedes eval_posedge in eval()
        // (arch-com#1194).
        {
            let vp = self.pipeline_vec_ports.borrow();
            for pt in &p.ports {
                if let Some((_elem_cpp, _bits, count)) = vp.get(&pt.name.name) {
                    for i in 0..*count {
                        cpp.push_str(&format!("  _{n}[{i}] = {n}[{i}];\n", n = pt.name.name));
                    }
                }
            }
        }
        for (si, stage) in p.stages.iter().enumerate() {
            let prefix = &stage_prefixes[si];
            for item in &stage.body {
                match item {
                    ModuleBodyItem::LetBinding(l) => {
                        // ty=None means assignment to existing port/wire — skip as new binding
                        if l.ty.is_none() {
                            continue;
                        }
                        let val = self.pipeline_sim_expr(
                            &l.value,
                            prefix,
                            si,
                            &stage_names,
                            &stage_prefixes,
                            &stage_reg_names,
                            &port_names,
                            &reg_names,
                            &let_names,
                            &widths,
                            &_enum_map,
                            &p.common.params,
                        );
                        let ty = if let Some(ref te) = l.ty {
                            cpp_internal_type_with_params(te, &p.common.params)
                        } else {
                            "uint32_t".to_string()
                        };
                        let bits = if let Some(ref te) = l.ty {
                            pipeline_scalar_bits(te, &p.common.params)
                        } else {
                            32
                        };
                        let mask = if bits > 0 && bits < 64 {
                            format!(" & 0x{:X}ULL", (1u64 << bits) - 1)
                        } else {
                            String::new()
                        };
                        cpp.push_str(&format!(
                            "  {ty} {}_{} = ({val}){mask};\n",
                            prefix, l.name.name
                        ));
                    }
                    ModuleBodyItem::CombBlock(cb) => {
                        for stmt in &cb.stmts {
                            self.emit_pipeline_sim_comb_stmt(
                                &mut cpp,
                                stmt,
                                prefix,
                                si,
                                &stage_names,
                                &stage_prefixes,
                                &stage_reg_names,
                                &port_names,
                                &reg_names,
                                &let_names,
                                &widths,
                                &_enum_map,
                                &p.common.params,
                                2,
                            );
                        }
                    }
                    ModuleBodyItem::Inst(inst) => {
                        let sub_ports = self.lookup_inst_ports(&inst.module_name.name);
                        // Inputs first.
                        for conn in &inst.connections {
                            if conn.direction != ConnectDir::Input {
                                continue;
                            }
                            let val = self.pipeline_sim_expr(
                                &conn.signal,
                                prefix,
                                si,
                                &stage_names,
                                &stage_prefixes,
                                &stage_reg_names,
                                &port_names,
                                &reg_names,
                                &let_names,
                                &widths,
                                &_enum_map,
                                &p.common.params,
                            );
                            cpp.push_str(&format!(
                                "  _inst_{}.{} = {val};\n",
                                inst.name.name, conn.port_name.name
                            ));
                        }
                        // Eval the sub-instance.
                        cpp.push_str(&format!("  _inst_{}.eval();\n", inst.name.name));
                        // Outputs to driver wires.
                        for conn in &inst.connections {
                            if conn.direction != ConnectDir::Output {
                                continue;
                            }
                            let ExprKind::Ident(target) = &conn.signal.kind else {
                                continue;
                            };
                            let lhs = if port_names.contains(target) {
                                target.clone()
                            } else {
                                format!("{}_{}", prefix, target)
                            };
                            // Mask to match the implicit-wire width when narrower than 64.
                            let bits = sub_ports
                                .iter()
                                .find(|sp| sp.name.name == conn.port_name.name)
                                .map(|sp| pipeline_scalar_bits(&sp.ty, &p.common.params))
                                .unwrap_or(32);
                            let mask = if bits > 0 && bits < 64 {
                                format!(" & 0x{:X}ULL", (1u64 << bits) - 1)
                            } else {
                                String::new()
                            };
                            cpp.push_str(&format!(
                                "  {lhs} = (_inst_{}.{}){mask};\n",
                                inst.name.name, conn.port_name.name
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
        cpp.push_str("}\n\n");
        if self.debug {
            let debug_ports = collect_simple_debug_ports(&p.ports, &p.common.params);
            let clk_port = p
                .ports
                .iter()
                .find(|pt| matches!(&pt.ty, TypeExpr::Clock(_)))
                .map(|pt| pt.name.name.as_str());
            emit_simple_debug_impl(&mut cpp, &class, name, &debug_ports, clk_port);
        }

        SimModel {
            class_name: class,
            header: h,
            impl_: cpp,
        }
    }

    fn pipeline_stage_has_wait(stage: &StageDecl) -> bool {
        stage.body.iter().any(|item| {
            if let ModuleBodyItem::RegBlock(rb) = item {
                Self::pipeline_stmts_contain_wait(&rb.stmts)
            } else {
                false
            }
        })
    }

    fn pipeline_stmts_contain_wait(stmts: &[Stmt]) -> bool {
        stmts.iter().any(|stmt| match stmt {
            Stmt::WaitUntil(..) | Stmt::DoUntil { .. } => true,
            Stmt::IfElse(ie) => {
                Self::pipeline_stmts_contain_wait(&ie.then_stmts)
                    || Self::pipeline_stmts_contain_wait(&ie.else_stmts)
            }
            Stmt::For(f) => Self::pipeline_stmts_contain_wait(&f.body),
            _ => false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_pipeline_sim_wait_stage(
        &self,
        cpp: &mut String,
        stage: &StageDecl,
        prefix: &str,
        si: usize,
        sn: &[String],
        sp: &[String],
        srn: &[HashSet<String>],
        pn: &HashSet<String>,
        rn: &HashSet<String>,
        ln: &HashSet<String>,
        w: &HashMap<String, u32>,
        em: &HashMap<String, Vec<(String, u64)>>,
        params: &[ParamDecl],
        indent: usize,
    ) {
        let mut seq_stmts: &[Stmt] = &[];
        for item in &stage.body {
            if let ModuleBodyItem::RegBlock(rb) = item {
                seq_stmts = &rb.stmts;
                break;
            }
        }

        struct WaitGroup<'a> {
            pre_assigns: Vec<&'a Stmt>,
            cond: &'a Expr,
            hold_assigns: Vec<&'a Stmt>,
        }

        let mut groups = Vec::new();
        let mut cur_assigns = Vec::new();
        for stmt in seq_stmts {
            match stmt {
                Stmt::WaitUntil(cond, _) => {
                    groups.push(WaitGroup {
                        pre_assigns: std::mem::take(&mut cur_assigns),
                        cond,
                        hold_assigns: Vec::new(),
                    });
                }
                Stmt::DoUntil { body, cond, .. } => {
                    groups.push(WaitGroup {
                        pre_assigns: std::mem::take(&mut cur_assigns),
                        cond,
                        hold_assigns: body.iter().collect(),
                    });
                }
                other => cur_assigns.push(other),
            }
        }
        let trailing = std::mem::take(&mut cur_assigns);
        if groups.is_empty() {
            return;
        }

        let pad = " ".repeat(indent);
        let pad2 = " ".repeat(indent + 2);
        let upstream_valid = if si > 0 {
            format!("_{}_valid_r", sp[si - 1])
        } else {
            "1".to_string()
        };

        cpp.push_str(&format!("{pad}switch (_{prefix}_fsm_state) {{\n"));

        // Idle state: accepts new data when upstream is valid. If the first
        // wait condition is already true, fast-path through it; otherwise
        // enter state 1 and run do-until hold assignments once.
        let first = &groups[0];
        let first_cond = self.pipeline_sim_expr(
            first.cond, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
        );
        cpp.push_str(&format!("{pad2}case 0: {{\n"));
        // Stall terms are sampled before the reverse-order stage updates.
        // A new dispatch requires both an advancing input and a free slot.
        let transfer = if si == 0 {
            format!("!_{prefix}_stall")
        } else {
            format!("{upstream_valid} && !_{}_stall", sp[si - 1])
        };
        cpp.push_str(&format!("{pad2}  if ({transfer}) {{\n"));
        for stmt in &first.pre_assigns {
            self.emit_pipeline_sim_stmt(
                cpp,
                stmt,
                prefix,
                si,
                sn,
                sp,
                srn,
                pn,
                rn,
                ln,
                w,
                em,
                params,
                indent + 4,
            );
        }
        cpp.push_str(&format!("{pad2}    if ({first_cond}) {{\n"));
        if groups.len() == 1 {
            for stmt in &trailing {
                self.emit_pipeline_sim_stmt(
                    cpp,
                    stmt,
                    prefix,
                    si,
                    sn,
                    sp,
                    srn,
                    pn,
                    rn,
                    ln,
                    w,
                    em,
                    params,
                    indent + 6,
                );
            }
            cpp.push_str(&format!(
                "{pad2}      _{prefix}_valid_r = {upstream_valid};\n"
            ));
        } else {
            // Multiple wait groups: fast-path from idle straight into the
            // second wait group, so it must run that group's pre-assigns
            // here too (mirrors the state N -> N+1 case below) — otherwise
            // any inter-wait assignment between the first and second wait
            // is silently dropped whenever the first wait's condition is
            // already true on dispatch (see issue #590).
            let next_group = &groups[1];
            for stmt in &next_group.pre_assigns {
                self.emit_pipeline_sim_stmt(
                    cpp,
                    stmt,
                    prefix,
                    si,
                    sn,
                    sp,
                    srn,
                    pn,
                    rn,
                    ln,
                    w,
                    em,
                    params,
                    indent + 6,
                );
            }
            cpp.push_str(&format!("{pad2}      _{prefix}_fsm_state = 2;\n"));
        }
        cpp.push_str(&format!("{pad2}    }} else {{\n"));
        cpp.push_str(&format!("{pad2}      _{prefix}_fsm_state = 1;\n"));
        for stmt in &first.hold_assigns {
            self.emit_pipeline_sim_stmt(
                cpp,
                stmt,
                prefix,
                si,
                sn,
                sp,
                srn,
                pn,
                rn,
                ln,
                w,
                em,
                params,
                indent + 6,
            );
        }
        cpp.push_str(&format!("{pad2}    }}\n"));
        cpp.push_str(&format!("{pad2}  }}\n"));
        // Clear only after sampling the old valid bit in the entry actions.
        cpp.push_str(&format!(
            "{pad2}  if (!_{prefix}_stall && (!({transfer}) || _{prefix}_fsm_state != 0)) \
             _{prefix}_valid_r = 0;\n"
        ));
        cpp.push_str(&format!("{pad2}  break;\n"));
        cpp.push_str(&format!("{pad2}}}\n"));

        for (gi, group) in groups.iter().enumerate() {
            let state = gi + 1;
            let cond = self.pipeline_sim_expr(
                group.cond, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
            );
            cpp.push_str(&format!("{pad2}case {state}: {{\n"));
            for stmt in &group.hold_assigns {
                self.emit_pipeline_sim_stmt(
                    cpp,
                    stmt,
                    prefix,
                    si,
                    sn,
                    sp,
                    srn,
                    pn,
                    rn,
                    ln,
                    w,
                    em,
                    params,
                    indent + 4,
                );
            }
            cpp.push_str(&format!("{pad2}  if ({cond}) {{\n"));
            let is_last = gi + 1 >= groups.len();
            if is_last {
                for stmt in &trailing {
                    self.emit_pipeline_sim_stmt(
                        cpp,
                        stmt,
                        prefix,
                        si,
                        sn,
                        sp,
                        srn,
                        pn,
                        rn,
                        ln,
                        w,
                        em,
                        params,
                        indent + 4,
                    );
                }
                cpp.push_str(&format!("{pad2}    _{prefix}_fsm_state = 0;\n"));
                cpp.push_str(&format!("{pad2}    _{prefix}_valid_r = 1;\n"));
            } else {
                let next_group = &groups[gi + 1];
                for stmt in &next_group.pre_assigns {
                    self.emit_pipeline_sim_stmt(
                        cpp,
                        stmt,
                        prefix,
                        si,
                        sn,
                        sp,
                        srn,
                        pn,
                        rn,
                        ln,
                        w,
                        em,
                        params,
                        indent + 4,
                    );
                }
                cpp.push_str(&format!("{pad2}    _{prefix}_fsm_state = {};\n", state + 1));
            }
            cpp.push_str(&format!("{pad2}  }}\n"));
            cpp.push_str(&format!("{pad2}  break;\n"));
            cpp.push_str(&format!("{pad2}}}\n"));
        }

        cpp.push_str(&format!("{pad2}default: _{prefix}_fsm_state = 0; break;\n"));
        cpp.push_str(&format!("{pad}}}\n"));
    }

    fn emit_pipeline_sim_stmt(
        &self,
        cpp: &mut String,
        stmt: &Stmt,
        prefix: &str,
        si: usize,
        sn: &[String],
        sp: &[String],
        srn: &[HashSet<String>],
        pn: &HashSet<String>,
        rn: &HashSet<String>,
        ln: &HashSet<String>,
        w: &HashMap<String, u32>,
        em: &HashMap<String, Vec<(String, u64)>>,
        params: &[ParamDecl],
        indent: usize,
    ) {
        let pad = " ".repeat(indent);
        match stmt {
            Stmt::Assign(a) => {
                let tgt = if let ExprKind::Ident(n) = &a.target.kind {
                    if pn.contains(n) {
                        n.clone()
                    } else {
                        format!("_{}_{}", prefix, n)
                    }
                } else {
                    self.pipeline_sim_expr(
                        &a.target, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                    )
                };
                let val = self.pipeline_sim_expr(
                    &a.value, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                );
                // An output-port target is emitted bare and keyed bare in the
                // width map, so drop the stage prefix for a port (mirrors the
                // comb arm and the #1114 residual note). Stage-local idents
                // keep the `{prefix}_{n}` key unchanged.
                let tgt_key = if let ExprKind::Ident(n) = &a.target.kind {
                    if pn.contains(n) {
                        n.clone()
                    } else {
                        format!("{}_{}", prefix, n)
                    }
                } else {
                    String::new()
                };
                let mask = w
                    .get(&tgt_key)
                    .and_then(|&b| {
                        if b > 0 && b < 64 {
                            Some(format!(" & 0x{:X}ULL", (1u64 << b) - 1))
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default();
                cpp.push_str(&format!("{pad}{tgt} = ({val}){mask};\n"));
            }
            Stmt::IfElse(ie) => {
                let cond = self.pipeline_sim_expr(
                    &ie.cond, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                );
                cpp.push_str(&format!("{pad}if ({cond}) {{\n"));
                for s in &ie.then_stmts {
                    self.emit_pipeline_sim_stmt(
                        cpp,
                        s,
                        prefix,
                        si,
                        sn,
                        sp,
                        srn,
                        pn,
                        rn,
                        ln,
                        w,
                        em,
                        params,
                        indent + 2,
                    );
                }
                if !ie.else_stmts.is_empty() {
                    cpp.push_str(&format!("{pad}}} else {{\n"));
                    for s in &ie.else_stmts {
                        self.emit_pipeline_sim_stmt(
                            cpp,
                            s,
                            prefix,
                            si,
                            sn,
                            sp,
                            srn,
                            pn,
                            rn,
                            ln,
                            w,
                            em,
                            params,
                            indent + 2,
                        );
                    }
                }
                cpp.push_str(&format!("{pad}}}\n"));
            }
            Stmt::For(f) => {
                if let ForRange::Range(ref lo_expr, ref hi_expr) = f.range {
                    let lo = self.pipeline_sim_expr(
                        lo_expr, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                    );
                    let hi = self.pipeline_sim_expr(
                        hi_expr, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                    );
                    cpp.push_str(&format!(
                        "{pad}for (int {v} = {lo}; {v} <= {hi}; {v}++) {{\n",
                        v = f.var.name
                    ));
                    for s in &f.body {
                        self.emit_pipeline_sim_stmt(
                            cpp,
                            s,
                            prefix,
                            si,
                            sn,
                            sp,
                            srn,
                            pn,
                            rn,
                            ln,
                            w,
                            em,
                            params,
                            indent + 2,
                        );
                    }
                    cpp.push_str(&format!("{pad}}}\n"));
                }
            }
            Stmt::Match(m) => {
                self.emit_pipeline_sim_match(
                    cpp, m, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params, indent, false,
                );
            }
            _ => {}
        }
    }

    fn emit_pipeline_sim_comb_stmt(
        &self,
        cpp: &mut String,
        stmt: &Stmt,
        prefix: &str,
        si: usize,
        sn: &[String],
        sp: &[String],
        srn: &[HashSet<String>],
        pn: &HashSet<String>,
        rn: &HashSet<String>,
        ln: &HashSet<String>,
        w: &HashMap<String, u32>,
        em: &HashMap<String, Vec<(String, u64)>>,
        params: &[ParamDecl],
        indent: usize,
    ) {
        let pad = " ".repeat(indent);
        match stmt {
            Stmt::Assign(a) => {
                let tgt = if let ExprKind::Ident(n) = &a.target.kind {
                    if pn.contains(n) {
                        n.clone()
                    } else {
                        format!("{}_{}", prefix, n)
                    }
                } else {
                    self.pipeline_sim_expr(
                        &a.target, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                    )
                };
                let val = self.pipeline_sim_expr(
                    &a.value, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                );
                // Width-mask to the target's declared width, mirroring the
                // seq-block emitter (`emit_pipeline_sim_stmt`). Without this an
                // overflowing/wrapping comb value (e.g. `a +% b`) keeps its
                // extra high bits in native sim while SV truncates to the
                // declared width — a sim≠SV miscompile (#1111). The width-map
                // key is `format!("{prefix}_{n}")` for a plain ident in both
                // arms (implicit wires/lets/regs are stored under that key);
                // non-ident targets build an empty key and stay unmasked, as
                // in the seq arm.
                //
                // Output ports live in the width map under their *bare* name
                // (see "Add port widths"), and the emitted target above is bare
                // for a port too, so the key must drop the stage prefix for a
                // port — otherwise `result = a +% b;` to a `UInt<W>` output
                // port misses the width map and stays unmasked while SV
                // truncates it (#1114 residual).
                let tgt_key = if let ExprKind::Ident(n) = &a.target.kind {
                    if pn.contains(n) {
                        n.clone()
                    } else {
                        format!("{}_{}", prefix, n)
                    }
                } else {
                    String::new()
                };
                let mask = w
                    .get(&tgt_key)
                    .and_then(|&b| {
                        if b > 0 && b < 64 {
                            Some(format!(" & 0x{:X}ULL", (1u64 << b) - 1))
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default();
                cpp.push_str(&format!("{pad}{tgt} = ({val}){mask};\n"));
            }
            Stmt::IfElse(ie) => {
                let cond = self.pipeline_sim_expr(
                    &ie.cond, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                );
                cpp.push_str(&format!("{pad}if ({cond}) {{\n"));
                for s in &ie.then_stmts {
                    self.emit_pipeline_sim_comb_stmt(
                        cpp,
                        s,
                        prefix,
                        si,
                        sn,
                        sp,
                        srn,
                        pn,
                        rn,
                        ln,
                        w,
                        em,
                        params,
                        indent + 2,
                    );
                }
                if !ie.else_stmts.is_empty() {
                    cpp.push_str(&format!("{pad}}} else {{\n"));
                    for s in &ie.else_stmts {
                        self.emit_pipeline_sim_comb_stmt(
                            cpp,
                            s,
                            prefix,
                            si,
                            sn,
                            sp,
                            srn,
                            pn,
                            rn,
                            ln,
                            w,
                            em,
                            params,
                            indent + 2,
                        );
                    }
                }
                cpp.push_str(&format!("{pad}}}\n"));
            }
            Stmt::For(f) => {
                if let ForRange::Range(ref lo_expr, ref hi_expr) = f.range {
                    let lo = self.pipeline_sim_expr(
                        lo_expr, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                    );
                    let hi = self.pipeline_sim_expr(
                        hi_expr, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                    );
                    cpp.push_str(&format!(
                        "{pad}for (int {v} = {lo}; {v} <= {hi}; {v}++) {{\n",
                        v = f.var.name
                    ));
                    for s in &f.body {
                        self.emit_pipeline_sim_comb_stmt(
                            cpp,
                            s,
                            prefix,
                            si,
                            sn,
                            sp,
                            srn,
                            pn,
                            rn,
                            ln,
                            w,
                            em,
                            params,
                            indent + 2,
                        );
                    }
                    cpp.push_str(&format!("{pad}}}\n"));
                }
            }
            Stmt::Match(m) => {
                self.emit_pipeline_sim_match(
                    cpp, m, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params, indent, true,
                );
            }
            _ => {}
        }
    }

    /// Emit a `match` statement in a pipeline stage `seq`/`comb` block as a C++
    /// `switch`, mirroring the non-pipeline `Stmt::Match` lowering in
    /// `stmt_codegen.rs`. The scrutinee and literal patterns lower through
    /// `pipeline_sim_expr` (stage prefixing / width-aware); enum-variant
    /// patterns resolve to their integer value via the enum map `em`; bare
    /// `Pattern::Ident` falls back to `default` exactly as the main emitter
    /// does (the pipeline sim carries no let-value map, so a let-folded
    /// constant ident can't be distinguished here — same inherited
    /// "multiple default labels" edge as `stmt_codegen.rs`, see #1082). Arm
    /// bodies recurse through the seq or comb pipeline emitter per `comb`.
    ///
    /// Before #1112 both pipeline sim emitters dropped `Stmt::Match` via a
    /// catch-all `_ => {}`, so a stage register driven only inside a `match`
    /// stayed stuck at its reset value while SV emitted a real `case` — a
    /// sim≠SV miscompile. The two emitters are near-duplicates; #1125 tracks
    /// consolidating them.
    #[allow(clippy::too_many_arguments)]
    fn emit_pipeline_sim_match(
        &self,
        cpp: &mut String,
        m: &MatchStmt,
        prefix: &str,
        si: usize,
        sn: &[String],
        sp: &[String],
        srn: &[HashSet<String>],
        pn: &HashSet<String>,
        rn: &HashSet<String>,
        ln: &HashSet<String>,
        w: &HashMap<String, u32>,
        em: &HashMap<String, Vec<(String, u64)>>,
        params: &[ParamDecl],
        indent: usize,
        comb: bool,
    ) {
        let pad = " ".repeat(indent);
        let scrut = self.pipeline_sim_expr(
            &m.scrutinee,
            prefix,
            si,
            sn,
            sp,
            srn,
            pn,
            rn,
            ln,
            w,
            em,
            params,
        );
        cpp.push_str(&format!("{pad}switch ({scrut}) {{\n"));
        for arm in &m.arms {
            let case_str = match &arm.pattern {
                Pattern::Wildcard => "default".to_string(),
                // No let-value map in pipeline sim; mirror stmt_codegen.rs's
                // fallback for a non-constant-folded ident (#1082).
                Pattern::Ident(_) => "default".to_string(),
                Pattern::Literal(e) => format!(
                    "case {}",
                    self.pipeline_sim_expr(e, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params)
                ),
                Pattern::EnumVariant(en, vr) => {
                    let idx = em
                        .get(&en.name)
                        .and_then(|variants| {
                            variants
                                .iter()
                                .find(|(n, _)| *n == vr.name)
                                .map(|(_, v)| *v)
                        })
                        .unwrap_or(0);
                    format!("case {idx}")
                }
            };
            cpp.push_str(&format!("{}{case_str}: {{\n", " ".repeat(indent + 2)));
            for s in &arm.body {
                if comb {
                    self.emit_pipeline_sim_comb_stmt(
                        cpp,
                        s,
                        prefix,
                        si,
                        sn,
                        sp,
                        srn,
                        pn,
                        rn,
                        ln,
                        w,
                        em,
                        params,
                        indent + 4,
                    );
                } else {
                    self.emit_pipeline_sim_stmt(
                        cpp,
                        s,
                        prefix,
                        si,
                        sn,
                        sp,
                        srn,
                        pn,
                        rn,
                        ln,
                        w,
                        em,
                        params,
                        indent + 4,
                    );
                }
            }
            cpp.push_str(&format!("{}  break;\n", " ".repeat(indent + 2)));
            cpp.push_str(&format!("{}}}\n", " ".repeat(indent + 2)));
        }
        cpp.push_str(&format!("{pad}}}\n"));
    }

    /// True when `stmt` carries a `log(...)` anywhere in its subtree.
    fn pipeline_stmt_contains_log(stmt: &Stmt) -> bool {
        match stmt {
            Stmt::Log(_) => true,
            Stmt::IfElse(ie) => {
                ie.then_stmts.iter().any(Self::pipeline_stmt_contains_log)
                    || ie.else_stmts.iter().any(Self::pipeline_stmt_contains_log)
            }
            Stmt::For(f) => f.body.iter().any(Self::pipeline_stmt_contains_log),
            Stmt::Match(m) => m
                .arms
                .iter()
                .any(|a| a.body.iter().any(Self::pipeline_stmt_contains_log)),
            _ => false,
        }
    }

    /// Emit ONLY the `log(...)` statements from a pipeline stage `seq` block,
    /// preserving the surrounding `if`/`for`/`match` control structure while
    /// dropping every data assignment — the native-sim twin of the SV control
    /// process, which carries the logs (`include_logs = true`) while the data
    /// process drops them (`src/codegen/pipeline.rs`). The caller emits this
    /// pass gated by `!rst` and *before* the stage's data assignments, so a log
    /// reading a stage register observes its pre-edge value — matching SV's NBA
    /// read in the control `always_ff`, where the data register's `<=` update
    /// has not yet committed. The printf shape mirrors the module-scope sim
    /// `emit_log_stmt` in `stmt_codegen.rs` (verbosity gate, `(long long)` arg
    /// casts, `sv_fmt_to_printf`), differing only in rendering args through
    /// `pipeline_sim_expr` for stage prefixing.
    ///
    /// Subtrees with no log emit nothing, so a log-free stage is byte-identical
    /// to before this pass existed. Scope: `seq`-block logs in simple (non-wait)
    /// stages. Logs in a stage `comb` block, and in a wait-stage FSM, are still
    /// dropped by the native sim — the narrower remaining halves of #1131,
    /// which depend on the comb/wait emitters (#1125 tracks their dedup).
    #[allow(clippy::too_many_arguments)]
    fn emit_pipeline_sim_stage_log(
        &self,
        cpp: &mut String,
        stmt: &Stmt,
        prefix: &str,
        si: usize,
        sn: &[String],
        sp: &[String],
        srn: &[HashSet<String>],
        pn: &HashSet<String>,
        rn: &HashSet<String>,
        ln: &HashSet<String>,
        w: &HashMap<String, u32>,
        em: &HashMap<String, Vec<(String, u64)>>,
        params: &[ParamDecl],
        indent: usize,
    ) {
        if !Self::pipeline_stmt_contains_log(stmt) {
            return;
        }
        let pad = " ".repeat(indent);
        match stmt {
            Stmt::Log(l) => {
                let args_str: String = l
                    .args
                    .iter()
                    .map(|a| {
                        format!(
                            ", (long long)({})",
                            self.pipeline_sim_expr(
                                a, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                            )
                        )
                    })
                    .collect();
                let fmt = sv_fmt_to_printf(&l.fmt);
                let print_line = if let Some(ref path) = l.file {
                    let fd = log_fd_name(path);
                    format!(
                        "{pad}if ({fd}) fprintf({fd}, \"[{}][{}] {}\\n\"{});",
                        l.level.name(),
                        l.tag,
                        fmt,
                        args_str
                    )
                } else {
                    format!(
                        "{pad}printf(\"[{}][{}] {}\\n\"{});",
                        l.level.name(),
                        l.tag,
                        fmt,
                        args_str
                    )
                };
                if l.level == LogLevel::Always {
                    cpp.push_str(&print_line);
                    cpp.push('\n');
                } else {
                    cpp.push_str(&format!(
                        "{pad}if (Verilated::verbosity() >= {}) {{ {} }}\n",
                        l.level.value(),
                        print_line
                    ));
                }
            }
            Stmt::IfElse(ie) => {
                let cond = self.pipeline_sim_expr(
                    &ie.cond, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                );
                cpp.push_str(&format!("{pad}if ({cond}) {{\n"));
                for s in &ie.then_stmts {
                    self.emit_pipeline_sim_stage_log(
                        cpp,
                        s,
                        prefix,
                        si,
                        sn,
                        sp,
                        srn,
                        pn,
                        rn,
                        ln,
                        w,
                        em,
                        params,
                        indent + 2,
                    );
                }
                if ie.else_stmts.iter().any(Self::pipeline_stmt_contains_log) {
                    cpp.push_str(&format!("{pad}}} else {{\n"));
                    for s in &ie.else_stmts {
                        self.emit_pipeline_sim_stage_log(
                            cpp,
                            s,
                            prefix,
                            si,
                            sn,
                            sp,
                            srn,
                            pn,
                            rn,
                            ln,
                            w,
                            em,
                            params,
                            indent + 2,
                        );
                    }
                }
                cpp.push_str(&format!("{pad}}}\n"));
            }
            Stmt::For(f) => {
                if let ForRange::Range(ref lo_expr, ref hi_expr) = f.range {
                    let lo = self.pipeline_sim_expr(
                        lo_expr, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                    );
                    let hi = self.pipeline_sim_expr(
                        hi_expr, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                    );
                    cpp.push_str(&format!(
                        "{pad}for (int {v} = {lo}; {v} <= {hi}; {v}++) {{\n",
                        v = f.var.name
                    ));
                    for s in &f.body {
                        self.emit_pipeline_sim_stage_log(
                            cpp,
                            s,
                            prefix,
                            si,
                            sn,
                            sp,
                            srn,
                            pn,
                            rn,
                            ln,
                            w,
                            em,
                            params,
                            indent + 2,
                        );
                    }
                    cpp.push_str(&format!("{pad}}}\n"));
                }
            }
            Stmt::Match(m) => {
                let scrut = self.pipeline_sim_expr(
                    &m.scrutinee,
                    prefix,
                    si,
                    sn,
                    sp,
                    srn,
                    pn,
                    rn,
                    ln,
                    w,
                    em,
                    params,
                );
                cpp.push_str(&format!("{pad}switch ({scrut}) {{\n"));
                for arm in &m.arms {
                    if !arm.body.iter().any(Self::pipeline_stmt_contains_log) {
                        continue;
                    }
                    let case_str = match &arm.pattern {
                        Pattern::Wildcard | Pattern::Ident(_) => "default".to_string(),
                        Pattern::Literal(e) => format!(
                            "case {}",
                            self.pipeline_sim_expr(
                                e, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params
                            )
                        ),
                        Pattern::EnumVariant(en, vr) => {
                            let idx = em
                                .get(&en.name)
                                .and_then(|variants| {
                                    variants
                                        .iter()
                                        .find(|(n, _)| *n == vr.name)
                                        .map(|(_, v)| *v)
                                })
                                .unwrap_or(0);
                            format!("case {idx}")
                        }
                    };
                    cpp.push_str(&format!("{}{case_str}: {{\n", " ".repeat(indent + 2)));
                    for s in &arm.body {
                        self.emit_pipeline_sim_stage_log(
                            cpp,
                            s,
                            prefix,
                            si,
                            sn,
                            sp,
                            srn,
                            pn,
                            rn,
                            ln,
                            w,
                            em,
                            params,
                            indent + 4,
                        );
                    }
                    cpp.push_str(&format!("{}  break;\n", " ".repeat(indent + 2)));
                    cpp.push_str(&format!("{}}}\n", " ".repeat(indent + 2)));
                }
                cpp.push_str(&format!("{pad}}}\n"));
            }
            _ => {}
        }
    }

    /// Float format of a pipeline-scope expression (idents, `Stage.reg`
    /// reads, float literals, and float arithmetic/fma over those).
    fn pipeline_expr_float(&self, e: &Expr) -> Option<FpFmt> {
        match &e.kind {
            ExprKind::Ident(n) => self.pipeline_float_names.borrow().get(n.as_str()).copied(),
            ExprKind::FieldAccess(base, f) => {
                if let ExprKind::Ident(b) = &base.kind {
                    self.pipeline_float_names
                        .borrow()
                        .get(&format!("{}.{}", b, f.name))
                        .copied()
                } else {
                    None
                }
            }
            ExprKind::Literal(LitKind::TypedFloat(fmtl, _)) => Some(match fmtl {
                FloatLitFmt::Fp32 => FpFmt::Fp32,
                FloatLitFmt::Bf16 => FpFmt::Bf16,
                FloatLitFmt::E4m3 => FpFmt::E4m3,
                FloatLitFmt::E5m2 => FpFmt::E5m2,
                FloatLitFmt::E2m1 => FpFmt::E2m1,
                FloatLitFmt::E2m3 => FpFmt::E2m3,
                FloatLitFmt::E3m2 => FpFmt::E3m2,
            }),
            ExprKind::Literal(LitKind::Float(_)) => Some(FpFmt::Fp32),
            ExprKind::Binary(op, l, r) => match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul => self
                    .pipeline_expr_float(l)
                    .or_else(|| self.pipeline_expr_float(r)),
                _ => None,
            },
            ExprKind::FunctionCall(name, args) if name == "fma" => {
                args.first().and_then(|a| self.pipeline_expr_float(a))
            }
            _ => None,
        }
    }

    fn pipeline_sim_expr(
        &self,
        expr: &Expr,
        prefix: &str,
        si: usize,
        sn: &[String],
        sp: &[String],
        srn: &[HashSet<String>],
        pn: &HashSet<String>,
        rn: &HashSet<String>,
        ln: &HashSet<String>,
        w: &HashMap<String, u32>,
        em: &HashMap<String, Vec<(String, u64)>>,
        params: &[ParamDecl],
    ) -> String {
        let empty = HashSet::new();
        let empty_rl: HashMap<String, ResetLevel> = HashMap::new();
        let empty_fn: HashMap<String, FpFmt> = HashMap::new();
        // Vec<scalar, N> input ports (arch-com#1194): expose them to the
        // shared `cpp_expr` catch-all so any expression containing `v[i]`
        // (part-selects, call arguments, concat, …) lowers to element access
        // with the always-on runtime bounds check, not a scalar bit-select.
        let vec_port_names: HashSet<String> =
            self.pipeline_vec_ports.borrow().keys().cloned().collect();
        let vec_port_sizes: HashMap<String, u64> = self
            .pipeline_vec_ports
            .borrow()
            .iter()
            .map(|(k, (_, _, c))| (k.clone(), *c))
            .collect();
        // #1191: ports wider than 64 bits are carried as `VlWide<N>`. Mark them
        // so any `cpp_expr` fallthrough bridges a 65..=128-bit port read into
        // the `_arch_u128` carrier via `read_signal` (the top-level `Ident`
        // arm below bridges directly for the same reason). Vec<scalar,N> input
        // ports (#1194) are EXCLUDED: their total width can exceed 64, but each
        // is carried as an element array (`_v[i]`), not a scalar `VlWide`, so
        // the vec element-access lowering below owns them — bridging one as a
        // `VlWide` would emit `_v._data` against a plain array (arch-com#1194
        // interaction with #1191).
        let wide_ports: HashSet<String> = pn
            .iter()
            .filter(|n| {
                w.get(n.as_str()).copied().unwrap_or(0) > 64 && !vec_port_names.contains(n.as_str())
            })
            .cloned()
            .collect();
        let ctx = Ctx {
            reg_names: rn,
            port_names: pn,
            let_names: ln,
            let_values: None,
            inst_names: &empty,
            wide_names: &wide_ports,
            widths: w,
            signed_names: &empty,
            float_names: &empty_fn,
            posedge_lhs: false,
            fsm_mode: false,
            enum_map: em,
            bus_ports: &empty,
            reset_levels: &empty_rl,
            vec_names: Some(&vec_port_names),
            vec_2d_names: None,
            vec_sizes: Some(&vec_port_sizes),
            fsm_vec_port_regs: None,
            ident_subst: None,
            loop_var_subst: None,
            for_iters: Default::default(),
            vec_of_bus_port_count: None,
            vec_of_bus_wire_count: None,
            coverage: None,
            params,
            vinit_regs: None,
            decl_types: None,
            struct_defs: None,
            block_helpers: None,
            function_names: None,
            past_slots: None,
        };
        match &expr.kind {
            ExprKind::FieldAccess(base, field) => {
                if let ExprKind::Ident(bn) = &base.kind {
                    if let Some(idx) = sn.iter().position(|s| s == bn) {
                        let p = &sp[idx];
                        let prefixed = format!("{}_{}", p, field.name);
                        if rn.contains(&prefixed) {
                            return format!("_{}", prefixed);
                        }
                        if ln.contains(&prefixed) {
                            return prefixed;
                        }
                        if field.name == "fsm_busy" && rn.contains(&format!("{p}_fsm_state")) {
                            return format!("(_{p}_fsm_state != 0)");
                        }
                        if field.name == "valid_r" {
                            return format!("_{}_valid_r", p);
                        }
                        return format!("_{}", prefixed);
                    }
                }
                cpp_expr(expr, &ctx)
            }
            ExprKind::Ident(name) => {
                if pn.contains(name) {
                    // #1191: a 65..=128-bit input port is carried as
                    // `VlWide<N>`; bridge it into the `_arch_u128` carrier band
                    // on read, mirroring the module emitter's `read_signal`.
                    // >128-bit ports keep the `VlWide` carrier (internal type
                    // matches); <=64-bit ports read as the bare member. A
                    // Vec<scalar,N> input port (#1194) is excluded: it is an
                    // element array, not a scalar `VlWide`, even when its total
                    // width exceeds 64 — bridging it would emit `._data` on a
                    // plain array.
                    let bits = w.get(name.as_str()).copied().unwrap_or(0);
                    if (65..=128).contains(&bits) && !vec_port_names.contains(name) {
                        let words = wide_words(bits);
                        return format!("_arch_vl_to_u128({name}._data, {words})");
                    }
                    return name.clone();
                }
                if name == "valid_r" && !prefix.is_empty() {
                    return format!("_{}_valid_r", prefix);
                }
                if si < srn.len() && srn[si].contains(name) {
                    let prefixed = format!("{}_{}", prefix, name);
                    if rn.contains(&prefixed) {
                        return format!("_{}", prefixed);
                    }
                    if ln.contains(&prefixed) {
                        return prefixed;
                    }
                }
                if name == "fsm_busy" && rn.contains(&format!("{prefix}_fsm_state")) {
                    return format!("(_{prefix}_fsm_state != 0)");
                }
                cpp_expr(expr, &ctx)
            }
            ExprKind::Concat(parts) => {
                let part_widths: Vec<u32> = parts
                    .iter()
                    .map(|p2| self.pipeline_sim_expr_width(p2, prefix, si, srn, w, pn, params))
                    .collect();
                let total_bits: u32 = part_widths.iter().sum();
                // A 65..=128-bit concat result must be assembled in the
                // `_arch_u128` carrier: casting each part to `uint64_t` (and
                // shifting in `uint64_t`) drops every bit at or above 64 and
                // is UB for a shift amount >= 64 (#1187). The <=64 result keeps
                // the legacy `uint64_t` lowering byte-for-byte; a >128 result
                // (VlWide) is a separate open gap (#1188) and is unchanged.
                let wide = (65..=128).contains(&total_bits);
                let mut result = String::from("(");
                let mut bit_pos: u32 = total_bits;
                for (i, part) in parts.iter().enumerate() {
                    bit_pos -= part_widths[i];
                    let val = self.pipeline_sim_expr(
                        part, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                    );
                    if i > 0 {
                        result.push_str(" | ");
                    }
                    if wide {
                        // Mask each part to its own width in the carrier, then
                        // widen to `_arch_u128` before the shift so no bit is
                        // lost and the shift amount may exceed 63.
                        let masked = cast_to_unsigned_carrier(&val, part_widths[i]);
                        if bit_pos > 0 {
                            result.push_str(&format!("((_arch_u128)({masked}) << {bit_pos})"));
                        } else {
                            result.push_str(&format!("(_arch_u128)({masked})"));
                        }
                    } else if bit_pos > 0 {
                        result.push_str(&format!("((uint64_t)({val}) << {bit_pos})"));
                    } else {
                        result.push_str(&format!("(uint64_t)({val})"));
                    }
                }
                result.push(')');
                result
            }
            ExprKind::Binary(op, lhs, rhs) => {
                let l =
                    self.pipeline_sim_expr(lhs, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params);
                let r =
                    self.pipeline_sim_expr(rhs, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params);
                if matches!(*op, BinOp::Implies | BinOp::ImpliesNext) {
                    return format!("(!{l} || {r})");
                }
                // Float operands dispatch to the _arch_fp helpers (mirrors
                // the module-path binary dispatch in mod.rs).
                if let Some(fmt) = self
                    .pipeline_expr_float(lhs)
                    .or_else(|| self.pipeline_expr_float(rhs))
                {
                    let fop = match op {
                        BinOp::Add => Some("add"),
                        BinOp::Sub => Some("sub"),
                        BinOp::Mul => Some("mul"),
                        BinOp::Eq => Some("eq"),
                        BinOp::Neq => Some("ne"),
                        BinOp::Lt => Some("lt"),
                        BinOp::Gt => Some("gt"),
                        BinOp::Lte => Some("le"),
                        BinOp::Gte => Some("ge"),
                        _ => None,
                    };
                    if let Some(fop) = fop {
                        return format!("_arch_{}_{fop}({l}, {r})", fmt.helper_tag());
                    }
                }
                let os = match op {
                    BinOp::Add | BinOp::AddWrap => "+",
                    BinOp::Sub | BinOp::SubWrap => "-",
                    BinOp::Mul | BinOp::MulWrap => "*",
                    BinOp::Div => "/",
                    BinOp::Mod => "%",
                    BinOp::Eq => "==",
                    BinOp::Neq => "!=",
                    BinOp::Lt => "<",
                    BinOp::Gt => ">",
                    BinOp::Lte => "<=",
                    BinOp::Gte => ">=",
                    BinOp::And => "&&",
                    BinOp::Or => "||",
                    BinOp::BitAnd => "&",
                    BinOp::BitOr => "|",
                    BinOp::BitXor => "^",
                    BinOp::Shl => "<<",
                    BinOp::Shr => ">>",
                    BinOp::Implies | BinOp::ImpliesNext => unreachable!(),
                };
                // Width-band carrier correctness (#1187): a 65..=128-bit
                // result must be computed and masked in the `_arch_u128`
                // carrier, otherwise the `uint64_t` lowering drops the high
                // bits. The <=64 band keeps the legacy lowering byte-for-byte;
                // a >128 (VlWide) result is a separate open gap (#1188).
                //
                // Only the *width-truncating* ops whose masked result is
                // independent of operand signedness are handled here:
                //   - `<<`      : result keeps W(lhs) bits.
                //   - `+%`/`-%`/`*%`: result keeps max(W) bits — the low
                //     `max(W)` bits of the two's-complement result are the same
                //     whether the operands are signed or unsigned.
                // The *widening* arithmetic ops (`+`/`-`/`*`, result wider than
                // the operands) are deliberately NOT promoted: their extra high
                // bit(s) are sign-dependent, and `pipeline_sim_expr` carries no
                // signedness, so masking in an unsigned carrier would miscompile
                // a signed widening op (a #952-class gap). They keep the legacy
                // lowering (unchanged pre/post this fix). Same for a narrower
                // signed operand mixed into a wider op — sign-extension of that
                // operand needs signedness we don't track here.
                let is_const_shift = *op == BinOp::Shl
                    && crate::width::is_const_int_expr(expr, &|n| {
                        params.iter().any(|p| p.name.name == n)
                    });
                match op {
                    // Non-widening shift: the result keeps W(lhs) bits
                    // (arch#937). A constant shift stays integer arithmetic.
                    BinOp::Shl if !is_const_shift => {
                        let bits =
                            self.pipeline_sim_expr_width(lhs, prefix, si, srn, w, pn, params);
                        if bits <= 64 {
                            cast_to_bits(&format!("({l} {os} {r})"), bits)
                        } else if bits <= 128 {
                            cast_to_unsigned_carrier(&format!("((_arch_u128)({l}) {os} {r})"), bits)
                        } else {
                            format!("({l} {os} {r})")
                        }
                    }
                    BinOp::MulWrap => {
                        let lw = self.pipeline_sim_expr_width(lhs, prefix, si, srn, w, pn, params);
                        let rw = self.pipeline_sim_expr_width(rhs, prefix, si, srn, w, pn, params);
                        let bits = lw.max(rw);
                        if (65..=128).contains(&bits) {
                            // Low `bits` of the product are signedness-agnostic.
                            let product = format!("((_arch_u128)({l}) * (_arch_u128)({r}))");
                            cast_to_unsigned_carrier(&product, bits)
                        } else {
                            format!("({l} {os} {r})")
                        }
                    }
                    BinOp::AddWrap | BinOp::SubWrap => {
                        let lw = self.pipeline_sim_expr_width(lhs, prefix, si, srn, w, pn, params);
                        let rw = self.pipeline_sim_expr_width(rhs, prefix, si, srn, w, pn, params);
                        let bits = lw.max(rw);
                        if (65..=128).contains(&bits) {
                            // Promote each operand to the carrier *before* the
                            // op so a carry/borrow into bits 64..max-1 is kept,
                            // then mask the result to the ARCH width. The masked
                            // result is signedness-agnostic (result width ==
                            // operand width, no sign-dependent extra bit).
                            let lw2 = cast_to_unsigned_carrier(&l, bits);
                            let rw2 = cast_to_unsigned_carrier(&r, bits);
                            cast_to_unsigned_carrier(&format!("({lw2} {os} {rw2})"), bits)
                        } else {
                            format!("({l} {os} {r})")
                        }
                    }
                    _ => format!("({l} {os} {r})"),
                }
            }
            ExprKind::Unary(op, inner) => {
                let v = self
                    .pipeline_sim_expr(inner, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params);
                let bits = self.pipeline_sim_expr_width(inner, prefix, si, srn, w, pn, params);
                let wide = (65..=128).contains(&bits);
                match op {
                    UnaryOp::Not => format!("(!{v})"),
                    // Bitwise-not / negate over the 65..=128-bit carrier set
                    // bits 64..127 of the `_arch_u128`; mask back to the ARCH
                    // width so the stored value matches SV (#1187). <=64 keeps
                    // the legacy lowering byte-for-byte.
                    UnaryOp::BitNot if wide => cast_to_unsigned_carrier(&format!("(~{v})"), bits),
                    UnaryOp::BitNot => format!("(~{v})"),
                    UnaryOp::Neg if wide => {
                        cast_to_unsigned_carrier(&format!("(-(_arch_u128)({v}))"), bits)
                    }
                    UnaryOp::Neg => format!("(-{v})"),
                    UnaryOp::RedAnd | UnaryOp::RedOr | UnaryOp::RedXor => format!("({v})"),
                }
            }
            ExprKind::MethodCall(base, method, args) => {
                let b = self
                    .pipeline_sim_expr(base, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params);
                match method.name.as_str() {
                    "trunc" => {
                        if let Some(wa) = args.first() {
                            let bits = eval_const_expr_with_params(wa, params) as u32;
                            if bits < 64 {
                                format!("({b} & 0x{:X}ULL)", (1u64 << bits) - 1)
                            } else if (65..=127).contains(&bits) {
                                // Mask a 65..=127-bit truncation in the carrier;
                                // the bare `uint64_t` fallthrough left bits
                                // 64..W-1 of the source live (#1187).
                                cast_to_unsigned_carrier(&b, bits)
                            } else {
                                b
                            }
                        } else {
                            b
                        }
                    }
                    "zext" => {
                        // Zero-extend preserves the value; only the carrier
                        // width grows. A `uint64_t` cast truncates a source
                        // already wider than 64 bits, so widen to the
                        // `_arch_u128` carrier for a 65..=128-bit target (#1187).
                        // <=64 keeps the legacy `uint64_t`; >128 (VlWide) is the
                        // separate open gap (#1188) and is left unchanged.
                        let dst = args
                            .first()
                            .map(|a| eval_const_expr_with_params(a, params) as u32)
                            .unwrap_or(0);
                        if (65..=128).contains(&dst) {
                            format!("(_arch_u128)({b})")
                        } else {
                            format!("(uint64_t)({b})")
                        }
                    }
                    "sext" => {
                        if let Some(width) = args.first() {
                            let dst_bits = eval_const_expr_with_params(width, params) as u32;
                            let src_bits =
                                self.pipeline_sim_expr_width(base, prefix, si, srn, w, pn, params);
                            if (65..=128).contains(&dst_bits) {
                                // Sign-extend in the `_arch_u128` carrier.
                                // `cpp_uint` caps at uint64_t, so the legacy
                                // `(uint64_t)(~0 << src)` mask never reached
                                // bits 64..dst-1 — a 65..=128-bit `.sext<N>()`
                                // of a negative value left its high bits clear
                                // (#1187 sibling). The result is masked to the
                                // ARCH width (bits dst..127 cleared), matching
                                // what the fixed-width consumers expect.
                                if src_bits == 0 || src_bits >= dst_bits {
                                    cast_to_unsigned_carrier(&b, dst_bits)
                                } else {
                                    cast_to_unsigned_carrier(
                                        &cast_to_signed_carrier(&b, src_bits),
                                        dst_bits,
                                    )
                                }
                            } else {
                                let value = if src_bits >= dst_bits || src_bits == 0 {
                                    format!("({})({b})", cpp_uint(dst_bits))
                                } else {
                                    let dst_ty = cpp_uint(dst_bits);
                                    format!(
                                        "((({b} >> {}) & 1) ? ({dst_ty})({b}) | ({dst_ty})(~(({dst_ty})0) << {src_bits}) : ({dst_ty})({b}))",
                                        src_bits - 1,
                                    )
                                };
                                // arch#1010: `.sext<N>()` is `SInt<N>`; reinterpret
                                // the sign-extended bit pattern as signed so a
                                // downstream compare / arithmetic `>>` in the same
                                // stage evaluates signed. Scalar widths only.
                                if dst_bits > 0 && dst_bits <= 64 {
                                    cast_to_signed_bits(&value, dst_bits)
                                } else {
                                    value
                                }
                            }
                        } else {
                            b
                        }
                    }
                    _ => b,
                }
            }
            ExprKind::BitSlice(base, hi, lo) => {
                let b = self
                    .pipeline_sim_expr(base, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params);
                let hv = eval_const_expr_with_params(hi, params);
                let lv = eval_const_expr_with_params(lo, params);
                let width = hv - lv + 1;
                if width < 64 {
                    format!("(({b} >> {lv}) & 0x{:X}ULL)", (1u64 << width) - 1)
                } else {
                    format!("({b} >> {lv})")
                }
            }
            ExprKind::Index(base, idx) => {
                // Vec input-port element access `v[i]` → `_v[i]` (the internal
                // backing array), with the always-on runtime bounds check for
                // a non-constant index. The index is lowered by
                // `pipeline_sim_expr` (not `cpp_expr`) so a stage reg/let index
                // keeps its `_<stage>_` prefix (arch-com#1194). `ctx.vec_names`
                // still handles a `v[i]` nested inside a catch-all expression
                // (part-select, concat) with a constant or port index.
                if let ExprKind::Ident(bn) = &base.kind {
                    let count = self.pipeline_vec_ports.borrow().get(bn).map(|(_, _, c)| *c);
                    if let Some(count) = count {
                        let i = self.pipeline_sim_expr(
                            idx, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params,
                        );
                        let idx_is_const = matches!(&idx.kind, ExprKind::Literal(_));
                        if idx_is_const {
                            return format!("_{bn}[{i}]");
                        } else {
                            return format!("(_ARCH_BCHK(({i}), {count}, \"{bn}\"), _{bn}[{i}])");
                        }
                    }
                }
                let b = self
                    .pipeline_sim_expr(base, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params);
                let i =
                    self.pipeline_sim_expr(idx, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params);
                format!("(({b} >> {i}) & 1)")
            }
            ExprKind::Literal(lit) => match lit {
                LitKind::Dec(v) => format!("{v}"),
                LitKind::Hex(v) | LitKind::Bin(v) => format!("0x{v:X}"),
                LitKind::Sized(_, v) | LitKind::ParamSized(_, v) => format!("{v}"),
                LitKind::Float(bits) => {
                    format!("0x{:X}u", (f64::from_bits(*bits) as f32).to_bits())
                }
                LitKind::TypedFloat(_, bits) => format!("0x{bits:X}u"),
            },
            ExprKind::Bool(b) => {
                if *b {
                    "1".to_string()
                } else {
                    "0".to_string()
                }
            }
            ExprKind::Ternary(c, t, e) => {
                let cv =
                    self.pipeline_sim_expr(c, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params);
                let tv =
                    self.pipeline_sim_expr(t, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params);
                let ev =
                    self.pipeline_sim_expr(e, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params);
                format!("(({cv}) ? ({tv}) : ({ev}))")
            }
            ExprKind::Signed(inner) | ExprKind::Unsigned(inner) | ExprKind::Cast(inner, _) => {
                self.pipeline_sim_expr(inner, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params)
            }
            ExprKind::Clog2(arg) => {
                let a =
                    self.pipeline_sim_expr(arg, prefix, si, sn, sp, srn, pn, rn, ln, w, em, params);
                format!("_arch_clog2({a})")
            }
            _ => cpp_expr(expr, &ctx),
        }
    }

    fn pipeline_sim_expr_width(
        &self,
        expr: &Expr,
        prefix: &str,
        si: usize,
        srn: &[HashSet<String>],
        w: &HashMap<String, u32>,
        pn: &HashSet<String>,
        params: &[ParamDecl],
    ) -> u32 {
        match &expr.kind {
            ExprKind::Ident(name) => {
                if pn.contains(name) {
                    return *w.get(name).unwrap_or(&8);
                }
                if si < srn.len() && srn[si].contains(name) {
                    return *w.get(&format!("{}_{}", prefix, name)).unwrap_or(&8);
                }
                *w.get(name).unwrap_or(&8)
            }
            ExprKind::SynthIdent(_, ty) => pipeline_scalar_bits(ty, params),
            ExprKind::FieldAccess(base, field) => {
                if let ExprKind::Ident(bn) = &base.kind {
                    *w.get(&format!("{}_{}", bn.to_lowercase(), field.name))
                        .or_else(|| w.get(&format!("{bn}.{}", field.name)))
                        .unwrap_or(&8)
                } else {
                    8
                }
            }
            ExprKind::MethodCall(base, method, args) => match method.name.as_str() {
                "trunc" | "zext" | "sext" | "resize" => args
                    .first()
                    .map(|a| eval_const_expr_with_params(a, params) as u32)
                    .unwrap_or(8),
                "reverse" => self.pipeline_sim_expr_width(base, prefix, si, srn, w, pn, params),
                _ => 8,
            },
            ExprKind::BitSlice(_, hi, lo) => {
                let h = eval_const_expr_with_params(hi, params);
                let l = eval_const_expr_with_params(lo, params);
                (h - l + 1) as u32
            }
            ExprKind::PartSelect(_, _, width, _) => {
                eval_const_expr_with_params(width, params) as u32
            }
            ExprKind::Cast(_, ty) => pipeline_scalar_bits(ty, params),
            ExprKind::Literal(LitKind::Sized(ww, _)) => *ww,
            ExprKind::Literal(LitKind::ParamSized(name, _)) => params
                .iter()
                .find(|param| param.name.name == *name)
                .and_then(|param| param.default.as_ref())
                .map(|default| eval_const_expr_with_params(default, params) as u32)
                .unwrap_or(8),
            ExprKind::Literal(LitKind::TypedFloat(format, _)) => format.width(),
            ExprKind::Literal(LitKind::Float(_)) => 32,
            ExprKind::Literal(LitKind::Dec(value) | LitKind::Hex(value) | LitKind::Bin(value)) => {
                if *value == 0 {
                    1
                } else {
                    64 - value.leading_zeros()
                }
            }
            ExprKind::Bool(_) => 1,
            ExprKind::Index(base, _) => {
                // Vec input-port element access yields the element width;
                // a scalar bit-select yields 1 (arch-com#1194).
                if let ExprKind::Ident(bn) = &base.kind {
                    if let Some(bits) = self.pipeline_vec_ports.borrow().get(bn).map(|(_, b, _)| *b)
                    {
                        return bits;
                    }
                }
                1
            }
            ExprKind::Concat(parts) => parts
                .iter()
                .map(|part| self.pipeline_sim_expr_width(part, prefix, si, srn, w, pn, params))
                .sum(),
            ExprKind::Repeat(count, value) => {
                let count = eval_const_expr_with_params(count, params) as u32;
                count * self.pipeline_sim_expr_width(value, prefix, si, srn, w, pn, params)
            }
            ExprKind::Binary(op, lhs, rhs) => {
                let lhs_width = self.pipeline_sim_expr_width(lhs, prefix, si, srn, w, pn, params);
                let rhs_width = self.pipeline_sim_expr_width(rhs, prefix, si, srn, w, pn, params);
                match op {
                    BinOp::Eq
                    | BinOp::Neq
                    | BinOp::Lt
                    | BinOp::Gt
                    | BinOp::Lte
                    | BinOp::Gte
                    | BinOp::And
                    | BinOp::Or
                    | BinOp::Implies
                    | BinOp::ImpliesNext => 1,
                    BinOp::Shl | BinOp::Shr => lhs_width,
                    BinOp::Add | BinOp::Sub => lhs_width.max(rhs_width).saturating_add(1),
                    BinOp::Mul => lhs_width.saturating_add(rhs_width),
                    BinOp::AddWrap
                    | BinOp::SubWrap
                    | BinOp::MulWrap
                    | BinOp::BitAnd
                    | BinOp::BitOr
                    | BinOp::BitXor => lhs_width.max(rhs_width),
                    BinOp::Div | BinOp::Mod => lhs_width,
                }
            }
            ExprKind::Unary(
                UnaryOp::Not | UnaryOp::RedAnd | UnaryOp::RedOr | UnaryOp::RedXor,
                _,
            ) => 1,
            ExprKind::Unary(_, inner)
            | ExprKind::Signed(inner)
            | ExprKind::Unsigned(inner)
            | ExprKind::LatencyAt(inner, _)
            | ExprKind::SvaNext(_, inner) => {
                self.pipeline_sim_expr_width(inner, prefix, si, srn, w, pn, params)
            }
            ExprKind::Ternary(_, then_expr, else_expr) => {
                let then_width =
                    self.pipeline_sim_expr_width(then_expr, prefix, si, srn, w, pn, params);
                let else_width =
                    self.pipeline_sim_expr_width(else_expr, prefix, si, srn, w, pn, params);
                then_width.max(else_width)
            }
            _ => 8,
        }
    }

    fn pipeline_value_expr(
        expr: &Expr,
        params: &[ParamDecl],
        enum_map: &HashMap<String, Vec<(String, u64)>>,
    ) -> String {
        let names = HashSet::new();
        let widths = HashMap::new();
        let ctx = Ctx::new(
            &names, &names, &names, &names, &names, &widths, enum_map, &names,
        )
        .with_params(params);
        cpp_expr(expr, &ctx)
    }

    fn pipeline_reset_value(
        reset: &RegReset,
        params: &[ParamDecl],
        enum_map: &HashMap<String, Vec<(String, u64)>>,
    ) -> Option<String> {
        match reset {
            RegReset::Explicit(_, _, _, val) | RegReset::Inherit(_, val) => {
                Some(Self::pipeline_value_expr(val, params, enum_map))
            }
            RegReset::None => None,
        }
    }
}
