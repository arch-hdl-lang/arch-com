use crate::ast::*;
use crate::diagnostics::CompileError;
use crate::lexer::{Span, Token, TokenKind};

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    /// Original source text, used for newline detection in one-line syntax disambiguation
    source: String,
    /// When true, `>` and `>=` are not treated as binary operators (inside type angle brackets)
    no_angle: bool,
    /// When true, `<=` is not treated as the less-than-or-equal binary operator.
    /// Set while parsing the *target* of a seq-block assignment so that `<=` remains
    /// available as the non-blocking assignment token at the statement level.
    no_lteq: bool,
    /// Default init/reset applied to reg declarations that omit those clauses.
    /// Set by `reg default: init <expr> reset <...>;` within a module/pipeline body.
    reg_defaults: Option<(Option<Expr>, RegReset)>,
    /// True while parsing a `ghost` block of a `bus`, whose code names no
    /// clock and no reset: each module with a port of the bus supplies them.
    bus_ghost: bool,
    /// Default clock/edge for seq blocks. Set by `default seq on <clk> rising|falling;`.
    seq_default: Option<(Ident, ClockEdge)>,
    /// Spans where the user wrote the deprecated `implies` keyword instead
    /// of `|->`. Surfaced by callers (e.g. `run_check_multi_opts`) as
    /// stderr deprecation warnings — does not block compilation.
    pub deprecated_implies_spans: Vec<Span>,
}

impl Parser {
    pub fn new(tokens: Vec<Token>, source: &str) -> Self {
        Self {
            tokens,
            pos: 0,
            source: source.to_string(),
            no_angle: false,
            no_lteq: false,
            reg_defaults: None,
            bus_ghost: false,
            seq_default: None,
            deprecated_implies_spans: Vec::new(),
        }
    }

    /// Check if there's a newline in the source between two byte offsets.
    fn has_newline_between(&self, from: usize, to: usize) -> bool {
        self.source[from..to].contains('\n')
    }

    /// Peek the text of the current token from source (for contextual
    /// keyword matching like `shared` in `shared function`). Skips
    /// `DocOuter`/`DocInner` tokens (matching `peek_kind`'s behavior),
    /// so a doc-comment immediately preceding a `shared function`
    /// declaration doesn't shadow the contextual-keyword check.
    fn peek_str(&self) -> &str {
        let mut i = self.pos;
        while let Some(t) = self.tokens.get(i) {
            if matches!(&t.kind, TokenKind::DocOuter(_) | TokenKind::DocInner(_)) {
                i += 1;
            } else {
                let s = t.span;
                return &self.source[s.start..s.end];
            }
        }
        ""
    }

    pub fn parse_source_file(&mut self) -> Result<SourceFile, CompileError> {
        // File-level inner doc: any contiguous `//!` block at the top of
        // the file. The frontmatter (delimited by `//! ---`) is extracted
        // out of this block but also kept in `inner_doc` for fidelity.
        let inner_doc_lines = self.consume_inner_doc_lines();
        let inner_doc = if inner_doc_lines.is_empty() {
            None
        } else {
            Some(inner_doc_lines.join("\n"))
        };
        let frontmatter = extract_frontmatter(&inner_doc_lines);

        let mut items = Vec::new();
        while !self.at_end() {
            items.push(self.parse_item()?);
        }
        // Each port of a bus that declares rules gets its own copy of them.
        crate::ghost::expand_bus_rules(&mut items)?;
        Ok(SourceFile {
            items,
            inner_doc,
            frontmatter,
        })
    }

    /// Consume all consecutive `DocOuter` tokens at the current position
    /// and return their concatenated body (one line per token, joined by
    /// `\n`). Returns `None` when no `DocOuter` token is at `self.pos`.
    fn consume_outer_doc(&mut self) -> Option<String> {
        let lines = self.consume_outer_doc_lines();
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    }

    fn consume_outer_doc_lines(&mut self) -> Vec<String> {
        // Direct token access — bypasses the doc-skip semantics of
        // `peek_kind` / `advance` so we actually see the doc tokens here.
        let mut lines = Vec::new();
        while let Some(t) = self.tokens.get(self.pos) {
            if let TokenKind::DocOuter(s) = &t.kind {
                lines.push(s.clone());
                self.pos += 1;
            } else {
                break;
            }
        }
        lines
    }

    /// Same as `consume_outer_doc` but for `DocInner` tokens.
    fn consume_inner_doc(&mut self) -> Option<String> {
        let lines = self.consume_inner_doc_lines();
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    }

    fn consume_inner_doc_lines(&mut self) -> Vec<String> {
        // Direct token access — see `consume_outer_doc_lines`.
        let mut lines = Vec::new();
        while let Some(t) = self.tokens.get(self.pos) {
            if let TokenKind::DocInner(s) = &t.kind {
                lines.push(s.clone());
                self.pos += 1;
            } else {
                break;
            }
        }
        lines
    }

    fn parse_item(&mut self) -> Result<Item, CompileError> {
        // Outer doc — `///` lines preceding the next construct keyword.
        // Attached to the parsed item via `attach_outer_doc` below for
        // construct kinds that carry a `doc` field. For kinds that don't
        // yet expose one (Domain/Struct/Enum/Function/Package/Use/Bus/
        // Template), the doc is silently dropped — those will be wired
        // up in PR-doc-1.5 once each non-ConstructCommon decl gains the
        // field.
        let outer_doc = self.consume_outer_doc();
        let mut item = self.parse_item_inner()?;
        attach_outer_doc(&mut item, outer_doc);
        Ok(item)
    }

    fn parse_item_inner(&mut self) -> Result<Item, CompileError> {
        match self.peek_kind() {
            Some(TokenKind::Domain) => Ok(Item::Domain(self.parse_domain()?)),
            Some(TokenKind::Struct) => Ok(Item::Struct(self.parse_struct()?)),
            Some(TokenKind::Enum) => Ok(Item::Enum(self.parse_enum()?)),
            Some(TokenKind::Module) => Ok(Item::Module(self.parse_module()?)),
            Some(TokenKind::Fsm) => Ok(Item::Fsm(self.parse_fsm()?)),
            Some(TokenKind::Fifo) => Ok(Item::Fifo(self.parse_fifo()?)),
            Some(TokenKind::Ram) => Ok(Item::Ram(self.parse_ram()?)),
            Some(TokenKind::Cam) => Ok(Item::Cam(self.parse_cam()?)),
            Some(TokenKind::Counter) => Ok(Item::Counter(self.parse_counter()?)),
            Some(TokenKind::Arbiter) => Ok(Item::Arbiter(self.parse_arbiter()?)),
            Some(TokenKind::Regfile) => Ok(Item::Regfile(self.parse_regfile()?)),
            Some(TokenKind::Pipeline) => Ok(Item::Pipeline(self.parse_pipeline()?)),
            Some(TokenKind::Function) => Ok(Item::Function(self.parse_function()?)),
            // `shared` is a contextual keyword — only special when
            // immediately followed by `function`. Outside that, it's
            // a regular identifier (used by some existing names like
            // `shared_signal_*`).
            Some(TokenKind::Ident(_)) if self.at_shared_function_start()
                => Ok(Item::Function(self.parse_function()?)),
            Some(TokenKind::Linklist) => Ok(Item::Linklist(self.parse_linklist()?)),
            Some(TokenKind::Template) => Ok(Item::Template(self.parse_template()?)),
            Some(TokenKind::Synchronizer) => Ok(Item::Synchronizer(self.parse_synchronizer()?)),
            Some(TokenKind::Clkgate) => Ok(Item::Clkgate(self.parse_clkgate()?)),
            Some(TokenKind::Bus) => Ok(Item::Bus(self.parse_bus()?)),
            Some(TokenKind::Extern) => {
                self.advance(); // consume `extern`
                if self.check(TokenKind::Package) {
                    Ok(Item::ExternPackage(self.parse_extern_package()?))
                } else {
                    Err(CompileError::unexpected_token(
                        "package (after extern)",
                        &self.peek_kind().map(|k| k.to_string()).unwrap_or("EOF".into()),
                        self.peek_span(),
                    ))
                }
            }
            Some(TokenKind::Package) => Ok(Item::Package(self.parse_package()?)),
            Some(TokenKind::Use) => Ok(Item::Use(self.parse_use()?)),
            Some(other) => Err(CompileError::unexpected_token(
                "domain, struct, enum, module, fsm, fifo, ram, counter, arbiter, regfile, pipeline, function, linklist, template, synchronizer, clkgate, bus, package, or use",
                &other.to_string(),
                self.peek_span(),
            )),
            None => Err(CompileError::UnexpectedEof),
        }
    }

    // --- Domain ---
    fn parse_domain(&mut self) -> Result<DomainDecl, CompileError> {
        let start = self.expect(TokenKind::Domain)?.span;
        let name = self.expect_ident()?;
        let inner_doc = self.consume_inner_doc();
        let mut fields = Vec::new();
        while !self.check_end_keyword() {
            let field_name = self.expect_ident()?;
            self.expect(TokenKind::Colon)?;
            let value = self.parse_expr()?;
            fields.push(DomainField {
                name: field_name,
                value,
            });
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Domain)?;
        let closing_name = self.expect_ident()?;
        if closing_name.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing_name.name,
                closing_name.span,
            ));
        }
        Ok(DomainDecl {
            span: start.merge(closing_name.span),
            name,
            fields,
            doc: None,
            inner_doc,
        })
    }

    // --- Struct ---
    fn parse_struct(&mut self) -> Result<StructDecl, CompileError> {
        let start = self.expect(TokenKind::Struct)?.span;
        let name = self.expect_ident()?;
        let inner_doc = self.consume_inner_doc();
        let mut fields = Vec::new();
        while !self.check_end_keyword() {
            let field_name = self.expect_ident()?;
            self.expect(TokenKind::Colon)?;
            let ty = self.parse_type_expr()?;
            self.expect(TokenKind::Semi)?;
            fields.push(StructField {
                name: field_name,
                ty,
            });
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Struct)?;
        let closing_name = self.expect_ident()?;
        if closing_name.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing_name.name,
                closing_name.span,
            ));
        }
        Ok(StructDecl {
            span: start.merge(closing_name.span),
            name,
            fields,
            doc: None,
            inner_doc,
        })
    }

    // --- Bus ---
    fn parse_bus(&mut self) -> Result<BusDecl, CompileError> {
        let start = self.expect(TokenKind::Bus)?.span;
        let name = self.expect_ident()?;
        let inner_doc = self.consume_inner_doc();
        let mut params = Vec::new();
        let mut signals = Vec::new();
        let mut generates = Vec::new();
        let mut handshakes = Vec::new();
        let mut credit_channels = Vec::new();
        let mut tlm_methods = Vec::new();
        let mut ghost_items = Vec::new();
        let mut rules = Vec::new();
        // A `reg default` of an earlier module does not reach into a bus.
        self.reg_defaults = None;
        let mut rules_source = Vec::new();
        while !self.check_end_keyword() {
            let from = self.peek_span().start;
            if matches!(self.peek_kind(), Some(TokenKind::Ident(ref s)) if s == "ghost")
                && matches!(self.peek_kind_at(self.pos + 1), Some(TokenKind::Ident(_)))
            {
                // Ghost code in a bus names no clock and no reset.
                let outer = self.seq_default.replace((
                    Ident::new(crate::ghost::BUS_CLOCK.to_string(), self.peek_span()),
                    ClockEdge::Rising,
                ));
                self.bus_ghost = true;
                let parsed = self.parse_ghost_block(&mut ghost_items);
                self.bus_ghost = false;
                self.seq_default = outer;
                parsed?;
                rules_source
                    .push(self.source[from..self.tokens[self.pos - 1].span.end].to_string());
            } else if matches!(
                self.peek_kind(),
                Some(TokenKind::Assert | TokenKind::Assume | TokenKind::Cover)
            ) {
                let rule = self.parse_assert_decl()?;
                if rule.name.is_none() {
                    return Err(CompileError::general(
                        "a rule in a bus needs a name: each port labels its copy `<port>_<name>`",
                        rule.span,
                    ));
                }
                rules.push(rule);
                rules_source
                    .push(self.source[from..self.tokens[self.pos - 1].span.end].to_string());
            } else if self.check_param() {
                params.push(self.parse_param_decl()?);
            } else if self.check(TokenKind::GenerateIf) {
                generates.push(self.parse_bus_generate_if(start)?);
            } else if self.check(TokenKind::Handshake) || self.check(TokenKind::HandshakeChannel) {
                let (ports, gen_ifs, meta) = self.parse_handshake_block(start)?;
                signals.extend(ports);
                generates.extend(gen_ifs);
                handshakes.push(meta);
            } else if self.check(TokenKind::CreditChannel) {
                credit_channels.push(self.parse_credit_channel_block(start)?);
            } else if self.check(TokenKind::TlmMethod) {
                tlm_methods.push(self.parse_tlm_method_decl()?);
            } else {
                signals.push(self.parse_bus_signal(start)?);
            }
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Bus)?;
        let closing_name = self.expect_ident()?;
        if closing_name.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing_name.name,
                closing_name.span,
            ));
        }
        Ok(BusDecl {
            span: start.merge(closing_name.span),
            name,
            params,
            signals,
            generates,
            handshakes,
            credit_channels,
            tlm_methods,
            ghost_items,
            rules,
            rules_source,
            doc: None,
            inner_doc,
            // Default false; set post-parse for items loaded from `.archi`
            // by main.rs's tagger, same as every other construct.
            is_interface: false,
        })
    }

    /// Parse a `tlm_method` declaration inside a bus body. Captures name,
    /// args, ret type, and concurrency mode for later bus flattening and
    /// thread lowering. See doc/archive/plan_tlm_method.md.
    ///
    /// Grammar:
    ///   'tlm_method' Ident '(' (Ident ':' TypeExpr (',' Ident ':' TypeExpr)*)? ')'
    ///     ('->' TypeExpr)? ':' Mode ';'
    ///   Mode := 'blocking'
    ///         | 'out_of_order' 'tags' Expr
    fn parse_tlm_method_decl(&mut self) -> Result<TlmMethodMeta, CompileError> {
        let start = self.expect(TokenKind::TlmMethod)?.span;
        let name = self.expect_ident()?;
        self.expect(TokenKind::LParen)?;
        let mut args: Vec<(Ident, TypeExpr)> = Vec::new();
        if !self.check(TokenKind::RParen) {
            loop {
                let an = self.expect_ident()?;
                self.expect(TokenKind::Colon)?;
                let at = self.parse_type_expr()?;
                args.push((an, at));
                if self.check(TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
        }
        self.expect(TokenKind::RParen)?;
        let ret = if self.check(TokenKind::RArrow) {
            self.advance();
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        self.expect(TokenKind::Colon)?;
        let mode = self.expect_ident()?;
        let out_of_order_tags = if mode.name == "out_of_order" {
            self.expect_contextual("tags")?;
            Some(self.parse_expr()?)
        } else {
            None
        };
        let end_span = self.expect(TokenKind::Semi)?.span;
        // Keep the old mode surface closed except for the tagged
        // out-of-order slice.
        if mode.name != "blocking" && mode.name != "out_of_order" {
            return Err(CompileError::general(
                &format!(
                    "tlm_method concurrency mode `{}` is not implemented — use `blocking` or `out_of_order tags N`.",
                    mode.name
                ),
                mode.span,
            ));
        }
        if mode.name == "blocking" && out_of_order_tags.is_some() {
            return Err(CompileError::general(
                "`tags` is only valid on `out_of_order` TLM methods",
                mode.span,
            ));
        }
        Ok(TlmMethodMeta {
            name,
            args,
            ret,
            mode,
            out_of_order_tags,
            span: start.merge(end_span),
        })
    }

    /// Parse a `credit_channel` block inside a bus body. PR #3 scaffolding:
    /// captures the channel name, role, and params (`T`, `DEPTH`). No
    /// PortDecls are materialized — the wire protocol + per-port-site counter
    /// + fifo synthesis land in a follow-up PR. See doc/archive/plan_credit_channel.md.
    ///
    /// Grammar:
    ///   'credit_channel' Ident ':' ('send'|'receive') NEWLINE
    ///     ParamDecl*
    ///   'end' 'credit_channel' Ident
    fn parse_credit_channel_block(
        &mut self,
        _parent_span: Span,
    ) -> Result<CreditChannelMeta, CompileError> {
        let start = self.expect(TokenKind::CreditChannel)?.span;
        let ch_name = self.expect_ident()?;
        self.expect(TokenKind::Colon)?;
        let role_dir = if self.eat_contextual("send") {
            Direction::Out
        } else if self.eat_contextual("receive") {
            Direction::In
        } else {
            return Err(CompileError::unexpected_token(
                "send or receive",
                &self
                    .peek_kind()
                    .map(|k| k.to_string())
                    .unwrap_or("EOF".into()),
                self.peek_span(),
            ));
        };
        let mut params = Vec::new();
        while self.check_param() {
            params.push(self.parse_param_decl()?);
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::CreditChannel)?;
        let closing_name = self.expect_ident()?;
        if closing_name.name != ch_name.name {
            return Err(CompileError::mismatched_closing(
                &ch_name.name,
                &closing_name.name,
                closing_name.span,
            ));
        }
        Ok(CreditChannelMeta {
            name: ch_name,
            role_dir,
            params,
            span: start.merge(closing_name.span),
        })
    }

    fn parse_bus_signal(&mut self, parent_span: Span) -> Result<PortDecl, CompileError> {
        let sig_name = self.expect_ident()?;
        self.expect(TokenKind::Colon)?;
        let direction = if self.eat_contextual("in") {
            Direction::In
        } else if self.eat_contextual("out") {
            Direction::Out
        } else {
            return Err(CompileError::unexpected_token(
                "in or out",
                &self
                    .peek_kind()
                    .map(|k| k.to_string())
                    .unwrap_or("EOF".into()),
                self.peek_span(),
            ));
        };
        let ty = self.parse_type_expr()?;
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(parent_span);
        Ok(PortDecl {
            name: sig_name,
            direction,
            ty,
            default: None,
            reg_info: None,
            bus_info: None,
            shared: None,
            unpacked: false,
            unpacked_ascending: false,
            split: false,
            comb_deps: None,
            span: parent_span.merge(end_span),
        })
    }

    fn parse_bus_generate_if(&mut self, parent_span: Span) -> Result<BusGenerateIf, CompileError> {
        let start = self.expect(TokenKind::GenerateIf)?.span;
        let cond = self.parse_expr()?;
        let mut then_signals = Vec::new();
        let mut then_tlm_methods = Vec::new();
        // Parse then-branch signals until end generate_if or generate_else
        while !self.check_bus_gen_end() {
            if self.check(TokenKind::Handshake) || self.check(TokenKind::HandshakeChannel) {
                let (ports, gen_ifs, _meta) = self.parse_handshake_block(parent_span)?;
                if !gen_ifs.is_empty() {
                    return Err(CompileError::general(
                        "`generate_if` inside a handshake payload is not supported when the handshake itself is nested inside a bus-level `generate_if`",
                        parent_span,
                    ));
                }
                then_signals.extend(ports);
            } else if self.check(TokenKind::TlmMethod) {
                then_tlm_methods.push(self.parse_tlm_method_decl()?);
            } else {
                then_signals.push(self.parse_bus_signal(parent_span)?);
            }
        }
        // Optional generate_else
        let (else_signals, else_tlm_methods) = if self.check(TokenKind::GenerateElse) {
            self.advance();
            let mut sigs = Vec::new();
            let mut methods = Vec::new();
            while !(self.pos + 1 < self.tokens.len()
                && self.tokens[self.pos].kind == TokenKind::End
                && self.tokens[self.pos + 1].kind == TokenKind::GenerateIf)
            {
                if self.check(TokenKind::Handshake) || self.check(TokenKind::HandshakeChannel) {
                    let (ports, gen_ifs, _meta) = self.parse_handshake_block(parent_span)?;
                    if !gen_ifs.is_empty() {
                        return Err(CompileError::general(
                            "`generate_if` inside a handshake payload is not supported when the handshake itself is nested inside a bus-level `generate_if`",
                            parent_span,
                        ));
                    }
                    sigs.extend(ports);
                } else if self.check(TokenKind::TlmMethod) {
                    methods.push(self.parse_tlm_method_decl()?);
                } else {
                    sigs.push(self.parse_bus_signal(parent_span)?);
                }
            }
            (sigs, methods)
        } else {
            (Vec::new(), Vec::new())
        };
        self.expect(TokenKind::End)?;
        let end_span = self.expect(TokenKind::GenerateIf)?.span;
        Ok(BusGenerateIf {
            cond,
            then_signals,
            else_signals,
            then_tlm_methods,
            else_tlm_methods,
            span: start.merge(end_span),
        })
    }

    fn check_bus_gen_end(&self) -> bool {
        // Stop at `end generate_if` or `generate_else`
        if self.check(TokenKind::GenerateElse) {
            return true;
        }
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::GenerateIf
    }

    /// Parse a `handshake` block inside a bus body and return the fully
    /// expanded list of `PortDecl`s (control signals + payload signals).
    ///
    /// Grammar:
    ///   'handshake' Ident ':' ('send'|'receive') 'kind' ':' VariantName
    ///     (Ident ':' TypeExpr ';')*
    ///   'end' 'handshake' Ident
    ///
    /// Variants: valid_ready, valid_only, ready_only, valid_stall,
    /// req_ack_4phase, req_ack_2phase. See doc/archive/plan_handshake_construct.md.
    ///
    /// `send`/`receive` name the payload-flow role (NOT wire direction):
    /// `send` = this side produces the payload (drives valid/req/payload,
    /// receives ready/ack); `receive` = consumer side.
    fn parse_handshake_block(
        &mut self,
        parent_span: Span,
    ) -> Result<(Vec<PortDecl>, Vec<BusGenerateIf>, HandshakeMeta), CompileError> {
        // Accept both `handshake` (legacy) and `handshake_channel` (new).
        // See doc/archive/plan_bus_unification.md for the rename rationale.
        let is_legacy = self.check(TokenKind::Handshake);
        let opening_tok = if is_legacy {
            TokenKind::Handshake
        } else {
            TokenKind::HandshakeChannel
        };
        let start = self.expect(opening_tok)?.span;
        let ch_name = self.expect_ident()?;
        self.expect(TokenKind::Colon)?;
        let dir = if self.eat_contextual("send") {
            Direction::Out
        } else if self.eat_contextual("receive") {
            Direction::In
        } else {
            return Err(CompileError::unexpected_token(
                "send or receive",
                &self
                    .peek_kind()
                    .map(|k| k.to_string())
                    .unwrap_or("EOF".into()),
                self.peek_span(),
            ));
        };
        self.expect(TokenKind::Kind)?;
        self.expect(TokenKind::Colon)?;
        let variant_ident = self.expect_ident()?;
        let variant = variant_ident.name.as_str();
        let known = matches!(
            variant,
            "valid_ready"
                | "valid_only"
                | "ready_only"
                | "valid_stall"
                | "req_ack_4phase"
                | "req_ack_2phase"
        );
        if !known {
            return Err(CompileError::unexpected_token(
                "one of valid_ready, valid_only, ready_only, valid_stall, req_ack_4phase, req_ack_2phase",
                &variant_ident.name,
                variant_ident.span,
            ));
        }

        // Parse payload fields until `end handshake`. Each field is either
        // an unconditional `name: type;` line or a `generate_if COND ...
        // end generate_if` block whose body is a list of unconditional
        // fields (nested generate_if inside a handshake payload is not
        // supported in v1).
        let mut payload: Vec<(Ident, TypeExpr, Span)> = Vec::new();
        let mut payload_names: Vec<Ident> = Vec::new();
        let mut conditional_branches: Vec<(Expr, Vec<(Ident, TypeExpr, Span)>, Span)> = Vec::new();
        loop {
            if self.check(TokenKind::End) {
                break;
            }
            if self.check(TokenKind::GenerateIf) {
                let gi_start = self.expect(TokenKind::GenerateIf)?.span;
                let cond = self.parse_expr()?;
                let mut branch_fields: Vec<(Ident, TypeExpr, Span)> = Vec::new();
                loop {
                    // End-of-branch: `end generate_if`
                    if self.pos + 1 < self.tokens.len()
                        && self.tokens[self.pos].kind == TokenKind::End
                        && self.tokens[self.pos + 1].kind == TokenKind::GenerateIf
                    {
                        break;
                    }
                    if self.check(TokenKind::GenerateIf) {
                        return Err(CompileError::general(
                            "nested `generate_if` inside a handshake payload is not supported in v1",
                            self.peek_span(),
                        ));
                    }
                    let f_name = self.expect_ident()?;
                    self.expect(TokenKind::Colon)?;
                    let ty = self.parse_type_expr()?;
                    self.expect(TokenKind::Semi)?;
                    let f_span_end = self
                        .tokens
                        .get(self.pos.saturating_sub(1))
                        .map(|t| t.span)
                        .unwrap_or(parent_span);
                    let f_span = f_name.span.merge(f_span_end);
                    payload_names.push(f_name.clone());
                    branch_fields.push((f_name, ty, f_span));
                }
                self.expect(TokenKind::End)?;
                let gi_end = self.expect(TokenKind::GenerateIf)?.span;
                conditional_branches.push((cond, branch_fields, gi_start.merge(gi_end)));
                continue;
            }
            let f_name = self.expect_ident()?;
            self.expect(TokenKind::Colon)?;
            let ty = self.parse_type_expr()?;
            self.expect(TokenKind::Semi)?;
            let f_span_end = self
                .tokens
                .get(self.pos.saturating_sub(1))
                .map(|t| t.span)
                .unwrap_or(parent_span);
            let f_span = f_name.span.merge(f_span_end);
            payload_names.push(f_name.clone());
            payload.push((f_name, ty, f_span));
        }
        self.expect(TokenKind::End)?;
        // Closing keyword must match the opening one (`handshake` or
        // `handshake_channel`). Mismatch is a parse error with a clear
        // message pointing the user at the fix.
        if is_legacy {
            self.expect(TokenKind::Handshake)?;
        } else {
            self.expect(TokenKind::HandshakeChannel)?;
        }
        let closing = self.expect_ident()?;
        if closing.name != ch_name.name {
            return Err(CompileError::mismatched_closing(
                &ch_name.name,
                &closing.name,
                closing.span,
            ));
        }
        let block_span = start.merge(closing.span);

        // Synthesize flat PortDecls based on the variant. Directions are
        // relative to the channel's declared direction: `out` = producer
        // (this side drives valid/req and payload, receives ready/ack).
        let opposite = match dir {
            Direction::In => Direction::Out,
            Direction::Out => Direction::In,
        };
        let mut out: Vec<PortDecl> = Vec::new();
        let mk_port = |n: String, d: Direction, ty: TypeExpr, sp: Span| PortDecl {
            name: Ident { name: n, span: sp },
            direction: d,
            ty,
            default: None,
            reg_info: None,
            bus_info: None,
            shared: None,
            unpacked: false,
            unpacked_ascending: false,
            split: false,
            comb_deps: None,
            span: sp,
        };
        // Control signals (payload-direction = `dir`, back-signal = `opposite`).
        match variant {
            "valid_ready" => {
                out.push(mk_port(
                    format!("{}_valid", ch_name.name),
                    dir,
                    TypeExpr::Bool,
                    block_span,
                ));
                out.push(mk_port(
                    format!("{}_ready", ch_name.name),
                    opposite,
                    TypeExpr::Bool,
                    block_span,
                ));
            }
            "valid_only" => {
                out.push(mk_port(
                    format!("{}_valid", ch_name.name),
                    dir,
                    TypeExpr::Bool,
                    block_span,
                ));
            }
            "ready_only" => {
                out.push(mk_port(
                    format!("{}_ready", ch_name.name),
                    opposite,
                    TypeExpr::Bool,
                    block_span,
                ));
            }
            "valid_stall" => {
                out.push(mk_port(
                    format!("{}_valid", ch_name.name),
                    dir,
                    TypeExpr::Bool,
                    block_span,
                ));
                out.push(mk_port(
                    format!("{}_stall", ch_name.name),
                    opposite,
                    TypeExpr::Bool,
                    block_span,
                ));
            }
            "req_ack_4phase" | "req_ack_2phase" => {
                out.push(mk_port(
                    format!("{}_req", ch_name.name),
                    dir,
                    TypeExpr::Bool,
                    block_span,
                ));
                out.push(mk_port(
                    format!("{}_ack", ch_name.name),
                    opposite,
                    TypeExpr::Bool,
                    block_span,
                ));
            }
            _ => unreachable!(),
        }
        // Unconditional payload signals flow in the channel's declared
        // direction.
        for (f_name, ty, f_span) in payload {
            let port_name = format!("{}_{}", ch_name.name, f_name.name);
            out.push(mk_port(port_name, dir, ty, f_span));
        }
        // Conditional payload branches: each becomes a BusGenerateIf at the
        // bus level. The existing codegen + elaboration machinery for
        // bus-level generate_if (eval_bus_cond + effective_signals) handles
        // the per-port-site param substitution uniformly.
        let mut generates: Vec<BusGenerateIf> = Vec::new();
        for (cond, branch_fields, gi_span) in conditional_branches {
            let mut branch_signals: Vec<PortDecl> = Vec::new();
            for (f_name, ty, f_span) in branch_fields {
                let port_name = format!("{}_{}", ch_name.name, f_name.name);
                branch_signals.push(mk_port(port_name, dir, ty, f_span));
            }
            generates.push(BusGenerateIf {
                cond,
                then_signals: branch_signals,
                else_signals: Vec::new(),
                then_tlm_methods: Vec::new(),
                else_tlm_methods: Vec::new(),
                span: gi_span,
            });
        }
        let meta = HandshakeMeta {
            name: ch_name,
            variant: variant_ident,
            role_dir: dir,
            payload_names,
            array_count: None,
            span: block_span,
            legacy_handshake_kw: is_legacy,
        };
        Ok((out, generates, meta))
    }

    /// Parse a `handshake_channel` block appearing in a *construct* port
    /// list (currently: `arbiter`). Differs from the bus-body form only in
    /// that the channel name may be followed by an optional `[N]` array
    /// shape, matching the `ports[N] name ... end ports name` group syntax
    /// that arbiters use today:
    ///
    /// ```text
    ///   handshake_channel <name>[N]: <direction> kind: <variant>
    ///     <field>: <Type>;
    ///     ...
    ///   end handshake_channel <name>
    /// ```
    ///
    /// Returns `(flat_ports, optional_port_array)`. When `[N]` is present,
    /// the desugared signals are bundled into a `PortArrayDecl` so the
    /// arbiter codegen path (which expects `ports[N]` array signals to
    /// flow through `port_arrays`) emits the same SV as today's hand-rolled
    /// `ports[NUM_REQ] request { valid: in Bool; ready: out Bool; }` form.
    /// When `[N]` is absent, the desugared signals are returned as flat
    /// `PortDecl`s.
    ///
    /// Variants and direction rules match the bus-body path exactly. The
    /// `generate_if` payload form is not currently accepted in this
    /// position (a future extension could lift it once arbiter generate-if
    /// machinery exists; today arbiter ports have no such concept).
    ///
    /// See doc/archive/plan_handshake_construct.md for the variant catalog.
    fn parse_handshake_channel_construct_port(
        &mut self,
    ) -> Result<(Vec<PortDecl>, Option<PortArrayDecl>, HandshakeMeta), CompileError> {
        let is_legacy = self.check(TokenKind::Handshake);
        let opening_tok = if is_legacy {
            TokenKind::Handshake
        } else {
            TokenKind::HandshakeChannel
        };
        let start = self.expect(opening_tok)?.span;
        let ch_name = self.expect_ident()?;
        // Optional `[N]` array-count.
        let array_count: Option<Expr> = if self.check(TokenKind::LBracket) {
            self.advance();
            let e = self.parse_expr()?;
            self.expect(TokenKind::RBracket)?;
            Some(e)
        } else {
            None
        };
        self.expect(TokenKind::Colon)?;
        let dir = if self.eat_contextual("send") {
            Direction::Out
        } else if self.eat_contextual("receive") {
            Direction::In
        } else {
            return Err(CompileError::unexpected_token(
                "send or receive",
                &self
                    .peek_kind()
                    .map(|k| k.to_string())
                    .unwrap_or("EOF".into()),
                self.peek_span(),
            ));
        };
        self.expect(TokenKind::Kind)?;
        self.expect(TokenKind::Colon)?;
        let variant_ident = self.expect_ident()?;
        let variant = variant_ident.name.as_str();
        let known = matches!(
            variant,
            "valid_ready"
                | "valid_only"
                | "ready_only"
                | "valid_stall"
                | "req_ack_4phase"
                | "req_ack_2phase"
        );
        if !known {
            return Err(CompileError::unexpected_token(
                "one of valid_ready, valid_only, ready_only, valid_stall, req_ack_4phase, req_ack_2phase",
                &variant_ident.name,
                variant_ident.span,
            ));
        }
        // Parse payload fields until `end handshake[_channel]`. Unlike the
        // bus form, we do NOT accept `generate_if` here — arbiter ports
        // have no per-instance conditional shape today.
        let mut payload: Vec<(Ident, TypeExpr, Span)> = Vec::new();
        loop {
            if self.check(TokenKind::End) {
                break;
            }
            if self.check(TokenKind::GenerateIf) {
                return Err(CompileError::general(
                    "`generate_if` is not supported inside a handshake_channel in an arbiter port list",
                    self.peek_span(),
                ));
            }
            let f_name = self.expect_ident()?;
            self.expect(TokenKind::Colon)?;
            let ty = self.parse_type_expr()?;
            self.expect(TokenKind::Semi)?;
            let f_span_end = self
                .tokens
                .get(self.pos.saturating_sub(1))
                .map(|t| t.span)
                .unwrap_or(start);
            let f_span = f_name.span.merge(f_span_end);
            payload.push((f_name, ty, f_span));
        }
        self.expect(TokenKind::End)?;
        if is_legacy {
            self.expect(TokenKind::Handshake)?;
        } else {
            self.expect(TokenKind::HandshakeChannel)?;
        }
        let closing = self.expect_ident()?;
        if closing.name != ch_name.name {
            return Err(CompileError::mismatched_closing(
                &ch_name.name,
                &closing.name,
                closing.span,
            ));
        }
        let block_span = start.merge(closing.span);

        let opposite = match dir {
            Direction::In => Direction::Out,
            Direction::Out => Direction::In,
        };
        // When inside a port array `request[N]`, the signals carry the
        // *relative* short names (`valid`, `ready`, `<payload>`) — the
        // surrounding array prepends `request_` at SV emission, matching
        // the hand-rolled `ports[N] request { valid: in Bool; ... }`
        // shape. Outside an array, signals carry the full `<ch>_<sig>`
        // name so they land as top-level ports identical to today's
        // hand-rolled `port grant_valid: out Bool;` form.
        let in_array = array_count.is_some();
        let prefix = if in_array {
            String::new()
        } else {
            format!("{}_", ch_name.name)
        };

        let mk_port = |n: String, d: Direction, ty: TypeExpr, sp: Span| PortDecl {
            name: Ident { name: n, span: sp },
            direction: d,
            ty,
            default: None,
            reg_info: None,
            bus_info: None,
            shared: None,
            unpacked: false,
            unpacked_ascending: false,
            split: false,
            comb_deps: None,
            span: sp,
        };

        // Control signals (payload-direction = `dir`, back-signal = `opposite`).
        let mut signals: Vec<PortDecl> = Vec::new();
        match variant {
            "valid_ready" => {
                signals.push(mk_port(
                    format!("{prefix}valid"),
                    dir,
                    TypeExpr::Bool,
                    block_span,
                ));
                signals.push(mk_port(
                    format!("{prefix}ready"),
                    opposite,
                    TypeExpr::Bool,
                    block_span,
                ));
            }
            "valid_only" => {
                signals.push(mk_port(
                    format!("{prefix}valid"),
                    dir,
                    TypeExpr::Bool,
                    block_span,
                ));
            }
            "ready_only" => {
                signals.push(mk_port(
                    format!("{prefix}ready"),
                    opposite,
                    TypeExpr::Bool,
                    block_span,
                ));
            }
            "valid_stall" => {
                signals.push(mk_port(
                    format!("{prefix}valid"),
                    dir,
                    TypeExpr::Bool,
                    block_span,
                ));
                signals.push(mk_port(
                    format!("{prefix}stall"),
                    opposite,
                    TypeExpr::Bool,
                    block_span,
                ));
            }
            "req_ack_4phase" | "req_ack_2phase" => {
                signals.push(mk_port(
                    format!("{prefix}req"),
                    dir,
                    TypeExpr::Bool,
                    block_span,
                ));
                signals.push(mk_port(
                    format!("{prefix}ack"),
                    opposite,
                    TypeExpr::Bool,
                    block_span,
                ));
            }
            _ => unreachable!(),
        }
        for (f_name, ty, f_span) in payload {
            let port_name = format!("{}{}", prefix, f_name.name);
            signals.push(mk_port(port_name, dir, ty, f_span));
        }

        // Build the HandshakeMeta so callers (arbiter today) can drive
        // Tier-2 protocol-SVA emission. Mirrors the bus-body path's
        // HandshakeMeta exactly, with `array_count` set for the `[N]`
        // shape so codegen can wrap the assertion in `generate for`.
        let payload_names: Vec<Ident> = signals
            .iter()
            // Skip the control signals (valid/ready/stall/req/ack) — those
            // are unconditionally added by the variant arms above. Anything
            // beyond that is a user-declared payload field.
            .filter(|p| {
                let bare = if prefix.is_empty() {
                    p.name.name.as_str()
                } else {
                    p.name
                        .name
                        .strip_prefix(&prefix)
                        .unwrap_or(p.name.name.as_str())
                };
                !matches!(bare, "valid" | "ready" | "stall" | "req" | "ack")
            })
            .map(|p| {
                let bare = if prefix.is_empty() {
                    p.name.name.clone()
                } else {
                    p.name
                        .name
                        .strip_prefix(&prefix)
                        .unwrap_or(&p.name.name)
                        .to_string()
                };
                Ident {
                    name: bare,
                    span: p.span,
                }
            })
            .collect();
        let meta = HandshakeMeta {
            name: ch_name.clone(),
            variant: variant_ident,
            role_dir: dir,
            payload_names,
            array_count: array_count.clone(),
            span: block_span,
            legacy_handshake_kw: is_legacy,
        };

        if let Some(count_expr) = array_count {
            let arr = PortArrayDecl {
                count_expr,
                name: ch_name,
                signals,
                span: block_span,
            };
            Ok((Vec::new(), Some(arr), meta))
        } else {
            Ok((signals, None, meta))
        }
    }

    // --- Enum ---
    fn parse_enum(&mut self) -> Result<EnumDecl, CompileError> {
        let start = self.expect(TokenKind::Enum)?.span;
        let name = self.expect_ident()?;
        let inner_doc = self.consume_inner_doc();
        let mut variants = Vec::new();
        let mut values = Vec::new();
        while !self.check_end_keyword() {
            let variant = self.expect_ident()?;
            // Optional explicit value: Variant = expr
            let value = if self.eat(TokenKind::Eq) {
                Some(self.parse_expr()?)
            } else {
                None
            };
            // Comma is optional before `end`
            if !self.check_end_keyword() {
                self.expect(TokenKind::Comma)?;
            }
            variants.push(variant);
            values.push(value);
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Enum)?;
        let closing_name = self.expect_ident()?;
        if closing_name.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing_name.name,
                closing_name.span,
            ));
        }
        Ok(EnumDecl {
            span: start.merge(closing_name.span),
            name,
            variants,
            values,
            doc: None,
            inner_doc,
        })
    }

    // --- Module ---
    fn parse_module(&mut self) -> Result<ModuleDecl, CompileError> {
        let start = self.expect(TokenKind::Module)?.span;
        let name = self.expect_ident()?;
        self.reg_defaults = None; // reset per-module
        self.seq_default = None;

        // Inner doc: any `//!` lines immediately after `module Name` and
        // before any other body item. Per the spec, inner doc may not
        // appear elsewhere inside a body — we consume only at this point.
        let inner_doc = self.consume_inner_doc();

        // Optional: `implements TemplateName`
        let implements = if self.check(TokenKind::Implements) {
            self.advance();
            Some(self.expect_ident()?)
        } else {
            None
        };

        let mut params = Vec::new();
        let mut ports = Vec::new();
        let mut body = Vec::new();
        let mut hooks: Vec<crate::ast::ModuleHookDecl> = Vec::new();
        let mut cdc_safe = false;
        let mut rdc_safe = false;
        let mut comb_loops_allowed = false;
        let mut allow_dead_skid_feedback = false;

        while !self.check_end_keyword() {
            match self.peek_kind() {
                // `pragma cdc_safe;` — suppress CDC checks for this module.
                // `pragma rdc_safe;` — suppress all RDC checks (phases 1
                //   + 2a–2d) for this module.
                Some(TokenKind::Ident(ref s)) if s == "pragma" => {
                    self.advance();
                    let pragma_name = self.expect_ident()?;
                    match pragma_name.name.as_str() {
                        "cdc_safe" => cdc_safe = true,
                        "rdc_safe" => rdc_safe = true,
                        "comb_loops_allowed" => comb_loops_allowed = true,
                        "allow_dead_skid_feedback" => allow_dead_skid_feedback = true,
                        _ => {
                            return Err(CompileError::general(
                                &format!("unknown pragma `{}`", pragma_name.name),
                                pragma_name.span,
                            ));
                        }
                    }
                    self.expect(TokenKind::Semi)?;
                    continue;
                }
                _ if self.check_param() => params.push(self.parse_param_decl()?),
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Reg) => {
                    if self.peek_default_at(1) {
                        self.parse_reg_default_decl()?;
                    } else {
                        body.push(ModuleBodyItem::RegDecl(self.parse_reg_decl()?));
                    }
                }
                Some(TokenKind::Seq) => {
                    body.push(ModuleBodyItem::RegBlock(self.parse_always_block()?));
                }
                Some(TokenKind::Latch) => {
                    body.push(ModuleBodyItem::LatchBlock(self.parse_latch_block()?));
                }
                Some(TokenKind::Comb) => {
                    body.push(ModuleBodyItem::CombBlock(self.parse_comb_block()?));
                }
                Some(TokenKind::Let) => {
                    body.push(ModuleBodyItem::LetBinding(self.parse_let_binding()?));
                }
                Some(TokenKind::Wire) => {
                    body.push(ModuleBodyItem::WireDecl(self.parse_wire_decl()?));
                }
                Some(TokenKind::Type) => {
                    body.push(ModuleBodyItem::TypeAlias(self.parse_type_alias_decl()?));
                }
                Some(TokenKind::Inst) => {
                    body.push(ModuleBodyItem::Inst(self.parse_inst()?));
                }
                Some(TokenKind::Ident(ref s)) if s == "connect" => {
                    body.push(ModuleBodyItem::TlmConnect(self.parse_tlm_connect()?));
                }
                Some(TokenKind::PipeReg) => {
                    body.push(ModuleBodyItem::PipeRegDecl(self.parse_pipe_reg_decl()?));
                }
                Some(TokenKind::GenerateFor) => {
                    body.push(ModuleBodyItem::Generate(self.parse_generate_for()?));
                }
                Some(TokenKind::GenerateIf) => {
                    body.push(ModuleBodyItem::Generate(self.parse_generate_if()?));
                }
                Some(TokenKind::Hook) => {
                    hooks.push(self.parse_module_hook_decl()?);
                }
                Some(TokenKind::Thread) => {
                    body.push(ModuleBodyItem::Thread(self.parse_thread_block()?));
                }
                Some(TokenKind::Ident(ref s))
                    if s == "ghost"
                        && matches!(self.peek_kind_at(self.pos + 1), Some(TokenKind::Ident(_))) =>
                {
                    self.parse_ghost_block(&mut body)?;
                }
                Some(TokenKind::Ident(ref s)) if s == "resource" => {
                    body.push(ModuleBodyItem::Resource(self.parse_resource_decl()?));
                }
                Some(TokenKind::Default) => {
                    // `default seq on <clk> rising|falling;`
                    self.parse_seq_default_decl()?;
                }
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    body.push(ModuleBodyItem::Assert(self.parse_assert_decl()?));
                }
                Some(TokenKind::Function) => {
                    body.push(ModuleBodyItem::Function(self.parse_function()?));
                }
                Some(TokenKind::Ident(_)) if self.at_shared_function_start() => {
                    body.push(ModuleBodyItem::Function(self.parse_function()?));
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "param, port, reg, seq, comb, let, inst, connect, pipe_reg, generate_for, generate_if, thread, default, assert, cover, function, type, or hook",
                        &other.to_string(),
                        self.peek_span(),
                    ));
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        let closing_start = self.expect(TokenKind::End)?.span;
        let closing_keyword = self.expect(TokenKind::Module)?.span;
        let closing_name = self.expect_ident().map_err(|_| {
            CompileError::general(
                &format!(
                    "missing closing module name; expected `end module {}`. Syntax: module <name> ... end module <name>",
                    name.name
                ),
                closing_start.merge(closing_keyword),
            )
        })?;
        if closing_name.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing_name.name,
                closing_name.span,
            ));
        }

        Ok(ModuleDecl {
            span: start.merge(closing_name.span),
            name,
            params,
            ports,
            body,
            implements,
            hooks,
            cdc_safe,
            rdc_safe,
            comb_loops_allowed,
            allow_dead_skid_feedback,
            // `doc` is populated by `attach_outer_doc` from `parse_item`;
            // `inner_doc` was harvested above right after the name.
            doc: None,
            inner_doc,
            // Default false; set post-parse for items loaded from `.archi`.
            is_interface: false,
        })
    }

    fn parse_param_decl(&mut self) -> Result<ParamDecl, CompileError> {
        // Check for `local param` prefix (local is a contextual keyword)
        let is_local = self.check_contextual("local");
        if is_local {
            self.advance();
        }
        let start = self.expect(TokenKind::Param)?.span;
        let name = self.expect_ident()?;
        // Optional width qualifier: param NAME[hi:lo]: const
        let width_range = if self.eat(TokenKind::LBracket) {
            let hi = self.parse_expr()?;
            self.expect(TokenKind::Colon)?;
            let lo = self.parse_expr()?;
            self.expect(TokenKind::RBracket)?;
            Some((hi, lo))
        } else {
            None
        };
        self.expect(TokenKind::Colon)?;
        let kind = if self.eat(TokenKind::Const) {
            if let Some((hi, lo)) = width_range {
                ParamKind::WidthConst(hi, lo)
            } else {
                ParamKind::Const
            }
        } else if self.check(TokenKind::Type) {
            self.advance();
            self.expect(TokenKind::Eq)?;
            let ty = self.parse_type_expr()?;
            ParamKind::Type(ty)
        } else if matches!(self.peek_kind(), Some(TokenKind::KwVec)) {
            // Vec-of-const: param NAME: Vec<T, N> = {...};
            let ty = self.parse_type_expr()?;
            ParamKind::ConstVec(ty)
        } else if matches!(
            self.peek_kind(),
            Some(
                TokenKind::UInt
                    | TokenKind::SInt
                    | TokenKind::Bool
                    | TokenKind::FP32
                    | TokenKind::BF16
                    | TokenKind::FP8E4M3
                    | TokenKind::FP8E5M2
                    | TokenKind::FP4E2M1
                    | TokenKind::FP6E2M3
                    | TokenKind::FP6E3M2
                    | TokenKind::E8M0
                    | TokenKind::UE4M3
            )
        ) {
            // Logic-typed value const: `param NAME: UInt<W> = <default>;`
            // (or SInt / Bool). Same SV shape as `WidthConst` but
            // type-first to match how ARCH writes packed types
            // everywhere else.
            let ty = self.parse_type_expr()?;
            ParamKind::Logic(ty)
        } else if matches!(self.peek_kind(), Some(TokenKind::Ident(_))) {
            // Enum-typed const: `param MODE: EnumName = EnumName::Variant;`
            // OR cross-package qualified form for SV-side enums:
            // `param MODE: pkg::EnumName = pkg::Variant;` (e.g.
            // `ibex_pkg::rv32m_e`). The qualified path is held as a single
            // string since arch-com treats cross-package SV enums opaquely
            // (no value resolution; codegen emits the pkg-prefixed name
            // verbatim into SV).
            let first = self.expect_ident()?;
            let enum_name = if self.eat(TokenKind::ColonColon) {
                let second = self.expect_ident()?;
                format!("{}::{}", first.name, second.name)
            } else {
                first.name
            };
            ParamKind::EnumConst(enum_name)
        } else {
            ParamKind::Const
        };
        // Optional post-kind unpacked-array dim: `param NAME: T [N] = ...`.
        // Mirrors SV `parameter T NAME [N] = <default>`. Used to forward
        // upstream-SV unpacked-array params (e.g. `pmp_cfg_t [16]`,
        // `logic [W:0] [16]`). Distinguished from the pre-colon
        // `param NAME[hi:lo]: const` width-qualifier by the position
        // (post-kind, before `=`).
        let unpacked_size = if self.eat(TokenKind::LBracket) {
            let size = self.parse_expr()?;
            self.expect(TokenKind::RBracket)?;
            Some(size)
        } else {
            None
        };
        let default = if self.eat(TokenKind::Eq) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        // Optional `where ConstExpr` compile-time constraint. Only legal on
        // `const`-kind params (plain or width-const); type/logic/enum/vec
        // params reject it with a clear parse-time error.
        let constraint = if self.eat_contextual("where") {
            let where_span = self
                .tokens
                .get(self.pos.saturating_sub(1))
                .map(|t| t.span)
                .unwrap_or(start);
            if !matches!(kind, ParamKind::Const | ParamKind::WidthConst(_, _)) {
                return Err(CompileError::general(
                    "`where` constraint clauses are only allowed on `const` params, not type/logic/enum/vec params",
                    where_span,
                ));
            }
            Some(self.parse_expr()?)
        } else {
            None
        };
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(ParamDecl {
            name,
            kind,
            default: default.clone(),
            declared_default: default,
            constraint,
            is_local,
            span: start.merge(end_span),
            unpacked_size,
        })
    }

    fn parse_port_decl(&mut self) -> Result<PortDecl, CompileError> {
        let start = self.expect(TokenKind::Port)?.span;
        let is_reg = self.eat(TokenKind::Reg);
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon)?;
        // Check for bus port: `port name: initiator/target BusName<...>;`
        let bus_perspective = if self.eat_contextual("initiator") {
            Some(BusPerspective::Initiator)
        } else if self.eat_contextual("target") {
            Some(BusPerspective::Target)
        } else {
            None
        };
        if let Some(perspective) = bus_perspective {
            // Three surface forms:
            //   port chans: initiator Vec<BusName, N>;                  — array, default params
            //   port chans: initiator Vec<BusName<PARAM=val>, N>;       — array, params inside Vec
            //   port chan:  initiator BusName<PARAM=val>;               — scalar (existing)
            let (bus_name, count, inner_params) = if self.check(TokenKind::KwVec) {
                let vec_span = self.peek_span();
                self.advance(); // consume Vec
                self.expect(TokenKind::Lt)?;
                let old_no_angle = self.no_angle;
                self.no_angle = true;
                let bus_ident = self.expect_ident()?;
                // Optional bus-param assignments INSIDE the Vec, e.g.
                // `Vec<BusAxi4<ADDR_W=32>, N>`. Same shape as the scalar
                // `BusAxi4<...>` form just after the bus name.
                let inner_params = if self.check(TokenKind::Lt) {
                    self.advance();
                    let mut assigns = Vec::new();
                    loop {
                        let pname = self.expect_ident()?;
                        self.expect(TokenKind::Eq)?;
                        let pval = self.parse_expr()?;
                        assigns.push(ParamAssign {
                            name: pname,
                            value: pval,
                            ty: None,
                        });
                        if !self.eat(TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(TokenKind::Gt)?;
                    assigns
                } else {
                    Vec::new()
                };
                self.expect(TokenKind::Comma)?;
                let count_expr = self.parse_expr()?;
                self.no_angle = old_no_angle;
                self.expect(TokenKind::Gt)?;
                // Literal-zero is rejected at parse; param-driven or non-literal N
                // is folded against the enclosing module's params at typecheck
                // and codegen time (same machinery as `Vec<T, N>` scalar ports).
                if let ExprKind::Literal(LitKind::Dec(0))
                | ExprKind::Literal(LitKind::Hex(0))
                | ExprKind::Literal(LitKind::Bin(0))
                | ExprKind::Literal(LitKind::Sized(_, 0)) = &count_expr.kind
                {
                    return Err(CompileError::general(
                        "Vec<BusName, N> port: N must be >= 1",
                        vec_span,
                    ));
                }
                (bus_ident, Some(count_expr), inner_params)
            } else {
                (self.expect_ident()?, None, Vec::new())
            };
            // Optional param assignments OUTSIDE the form: `<PARAM=val, ...>`
            // for the scalar `port: initiator BusName<...>` shape, OR the
            // legacy post-Vec form `Vec<B, N><...>`. Inner-Vec params take
            // precedence over outer when both are written (same key wins
            // last by the assignment ordering below).
            let mut params = if self.check(TokenKind::Lt) {
                self.advance();
                let old_no_angle = self.no_angle;
                self.no_angle = true;
                let mut assigns = Vec::new();
                loop {
                    let pname = self.expect_ident()?;
                    self.expect(TokenKind::Eq)?;
                    let pval = self.parse_expr()?;
                    assigns.push(ParamAssign {
                        name: pname,
                        value: pval,
                        ty: None,
                    });
                    if !self.eat(TokenKind::Comma) {
                        break;
                    }
                }
                self.no_angle = old_no_angle;
                self.expect(TokenKind::Gt)?;
                assigns
            } else {
                Vec::new()
            };
            params.extend(inner_params);
            self.expect(TokenKind::Semi)?;
            let end_span = self
                .tokens
                .get(self.pos.saturating_sub(1))
                .map(|t| t.span)
                .unwrap_or(start);
            return Ok(PortDecl {
                name,
                direction: Direction::Out, // placeholder; actual directions from bus decl
                ty: TypeExpr::Named(bus_name.clone()),
                default: None,
                reg_info: None,
                bus_info: Some(BusPortInfo {
                    bus_name,
                    perspective,
                    params,
                    count,
                }),
                shared: None,
                unpacked: false,
                unpacked_ascending: false,
                split: false,
                comb_deps: None,
                span: start.merge(end_span),
            });
        }

        let direction = if self.eat_contextual("in") {
            Direction::In
        } else if self.eat_contextual("out") {
            Direction::Out
        } else {
            return Err(CompileError::unexpected_token(
                "in, out, initiator, or target",
                &self
                    .peek_kind()
                    .map(|k| k.to_string())
                    .unwrap_or("EOF".into()),
                self.peek_span(),
            ));
        };
        if is_reg && direction == Direction::In {
            return Err(CompileError::general(
                "port reg must be an output port",
                start.merge(self.peek_span()),
            ));
        }

        // Optional `unpacked` modifier: `port name: in unpacked Vec<T,N>;`
        // Flips SV port emission to unpacked-array shape. Only legal on Vec<T,N>
        // and incompatible with `port reg` / `pipe_reg<T,N>`. Validated below.
        let unpacked = self.eat_contextual("unpacked");
        // Optional `ascending` modifier: `port ... in unpacked ascending Vec<T,N>;`
        // Only meaningful (and only legal) with `unpacked`. Flips the SV
        // unpacked dim to `[0:N-1]` for interop with upstream SV declared as
        // `logic [W-1:0] x [N]`. See arch-com#307.
        let unpacked_ascending = if unpacked {
            self.eat_contextual("ascending")
        } else {
            false
        };
        if unpacked && is_reg {
            return Err(CompileError::general(
                "`unpacked` is not allowed on `port reg` / pipe_reg<T,N> ports",
                self.peek_span(),
            ));
        }
        // Optional `split` modifier: `port b: in split ScaledVec<E,N,S>;`
        // Emits two SV ports (`b_scale` / `b_elems`) instead of one packed
        // word. Contextual like `unpacked`, so `split` stays usable as an
        // ordinary identifier. Only legal on ScaledVec — validated below,
        // after the type is parsed.
        let split = self.eat_contextual("split");

        // `port X: out pipe_reg<T, N> [modifiers];` — same semantics as
        // `port reg X: out T ...` for N=1, N-stage output pipe for N>=2.
        // The pipe_reg type is detected *before* normal type parsing.
        let (ty, pipe_reg_latency) = if self.check(TokenKind::PipeReg) {
            if direction == Direction::In {
                return Err(CompileError::general(
                    "pipe_reg<T, N> port must be an output",
                    self.peek_span(),
                ));
            }
            self.advance();
            self.expect(TokenKind::Lt)?;
            let old_no_angle = self.no_angle;
            self.no_angle = true;
            let inner_ty = self.parse_type_expr()?;
            self.expect(TokenKind::Comma)?;
            let depth_expr = self.parse_expr()?;
            self.no_angle = old_no_angle;
            self.expect(TokenKind::Gt)?;
            // Evaluate depth. Only constant literal is supported in v1.
            let depth = match &depth_expr.kind {
                ExprKind::Literal(LitKind::Dec(n))
                | ExprKind::Literal(LitKind::Hex(n))
                | ExprKind::Literal(LitKind::Bin(n))
                | ExprKind::Literal(LitKind::Sized(_, n)) => *n as u32,
                _ => {
                    return Err(CompileError::general(
                        "pipe_reg<T, N> depth must be a compile-time integer literal",
                        depth_expr.span,
                    ));
                }
            };
            if depth == 0 {
                return Err(CompileError::general(
                    "pipe_reg depth must be >= 1; use plain `out T` for a combinational port",
                    depth_expr.span,
                ));
            }
            (inner_ty, Some(depth))
        } else {
            (self.parse_type_expr()?, None)
        };
        // A pipe_reg port is semantically identical to a legacy `port reg`
        // with the given latency, so drive the existing reg_info parsing path.
        let is_reg = is_reg || pipe_reg_latency.is_some();

        // For `port reg`, parse optional guard/init/reset (same syntax as `reg` decl).
        let reg_info = if is_reg {
            // `guard <sig>` — valid-signal guard (structural qualifier, comes first).
            let guard = if self.check(TokenKind::Guard) {
                self.advance();
                Some(self.expect_ident()?)
            } else {
                None
            };
            let init = if self.check(TokenKind::Init) {
                self.advance();
                Some(self.parse_expr()?)
            } else if let Some((default_init, _)) = &self.reg_defaults {
                default_init.clone()
            } else {
                None
            };
            let reset = if self.check_ident("reset") {
                self.advance();
                self.parse_reset_clause()?
            } else if let Some((_, default_reset)) = &self.reg_defaults {
                default_reset.clone()
            } else {
                RegReset::None
            };
            Some(PortRegInfo {
                init,
                reset,
                guard,
                latency: pipe_reg_latency.unwrap_or(1),
                // Only the legacy `port reg` keyword sets is_reg without
                // going through the pipe_reg<T,N> branch.
                legacy_port_reg: pipe_reg_latency.is_none(),
            })
        } else {
            None
        };

        let default = if self.eat(TokenKind::Default) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        // Parse optional `shared(or|and)` annotation
        let shared = if self.check_ident("shared") {
            self.advance();
            self.expect(TokenKind::LParen)?;
            let reduction = if self.check(TokenKind::Or) {
                self.advance();
                SharedReduction::Or
            } else if self.check(TokenKind::And) {
                self.advance();
                SharedReduction::And
            } else {
                return Err(CompileError::unexpected_token(
                    "or or and",
                    &self
                        .peek_kind()
                        .map(|k| k.to_string())
                        .unwrap_or("EOF".into()),
                    self.peek_span(),
                ));
            };
            self.expect(TokenKind::RParen)?;
            Some(reduction)
        } else {
            None
        };
        // Optional `comb_dep_on(in_a, in_b, ...)` per-output combinational
        // dependency annotation. Carries through .archi files to give
        // downstream consumers (whole-design comb-loop analyzer) precise
        // input → output edges instead of the opaque every-in-feeds-
        // every-out over-approximation. Issue #246 Phase 2.
        //
        // Constraints:
        //   - Only legal on `out` ports.
        //   - Not legal on registered outputs (`port reg ...` or
        //     `port X: out pipe_reg<T,N> ...`) — those don't have a
        //     combinational dep relationship; their outputs are flopped.
        //   - Body is a comma-separated list of bare identifiers naming
        //     this module's own input ports. Empty list (`comb_dep_on()`)
        //     means PURE — comb-driven but reads no inputs.
        let comb_deps = if self.check_ident("comb_dep_on") {
            let kw_span = self.peek_span();
            self.advance();
            if direction != Direction::Out {
                return Err(CompileError::general(
                    "`comb_dep_on(...)` is only valid on output ports",
                    kw_span,
                ));
            }
            if is_reg {
                return Err(CompileError::general(
                    "`comb_dep_on(...)` is not valid on registered outputs (`port reg ...` / `port X: out pipe_reg<T,N> ...`); registered outputs are not combinationally driven",
                    kw_span,
                ));
            }
            self.expect(TokenKind::LParen)?;
            let mut deps: Vec<Ident> = Vec::new();
            if !self.check(TokenKind::RParen) {
                loop {
                    let dep_id = self.expect_ident()?;
                    deps.push(dep_id);
                    if !self.eat(TokenKind::Comma) {
                        break;
                    }
                }
            }
            self.expect(TokenKind::RParen)?;
            Some(deps)
        } else {
            None
        };
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        if unpacked && !matches!(ty, TypeExpr::Vec(..)) {
            return Err(CompileError::general(
                "`unpacked` is only valid on `Vec<T,N>` ports",
                start.merge(end_span),
            ));
        }
        // NOTE: `split`'s "only on ScaledVec" rule is NOT checked here. Type
        // aliases resolve after parsing, so `port s: in split MXFP4;` still
        // looks like `TypeExpr::Named` at this point. The check lives in
        // typecheck, where the alias has been substituted.
        Ok(PortDecl {
            name,
            direction,
            ty,
            default,
            reg_info,
            bus_info: None,
            shared,
            unpacked,
            unpacked_ascending,
            split,
            comb_deps,
            span: start.merge(end_span),
        })
    }

    fn parse_tlm_connect_endpoint(&mut self) -> Result<(Ident, Ident), CompileError> {
        let inst = self.expect_ident()?;
        self.expect(TokenKind::Dot)?;
        let port = self.expect_ident()?;
        Ok((inst, port))
    }

    fn parse_tlm_connect_target(&mut self, start: Span) -> Result<TlmConnectTarget, CompileError> {
        let (to_inst, to_port) = self.parse_tlm_connect_endpoint()?;
        let end = self.expect(TokenKind::Semi)?.span;
        Ok(TlmConnectTarget {
            to_inst,
            to_port,
            decode: None,
            span: start.merge(end),
        })
    }

    fn parse_tlm_connect(&mut self) -> Result<TlmConnectDecl, CompileError> {
        let start = self.expect_contextual("connect")?.span;
        let (from_inst, from_port) = self.parse_tlm_connect_endpoint()?;
        self.expect(TokenKind::RArrow)?;
        let target = self.parse_tlm_connect_target(start)?;
        let span = start.merge(target.span);
        Ok(TlmConnectDecl {
            from_inst,
            from_port,
            targets: vec![target],
            decode_field: None,
            span,
        })
    }

    /// Return true if the token `offset` positions ahead is `TokenKind::Default`.
    fn peek_default_at(&self, offset: usize) -> bool {
        self.tokens
            .get(self.pos + offset)
            .map(|t| matches!(t.kind, TokenKind::Default))
            .unwrap_or(false)
    }

    /// Parse the reset clause shared by default and normal reg declarations.
    /// Caller has already consumed the `reset` pseudo-keyword.
    fn parse_reset_clause(&mut self) -> Result<RegReset, CompileError> {
        if self.eat(TokenKind::None) {
            return Ok(RegReset::None);
        }
        let rst_signal = if self.bus_ghost {
            if !self.check(TokenKind::FatArrow) {
                return Err(CompileError::general(
                    "ghost code in a bus names no reset: write `reset => VALUE`, and each module with a port of this bus supplies its reset",
                    self.peek_span(),
                ));
            }
            Ident::new(crate::ghost::BUS_RESET.to_string(), self.peek_span())
        } else {
            self.expect_ident()?
        };

        // Parse `=> VALUE` — required reset value
        self.expect(TokenKind::FatArrow)?;
        // Catch `Vec::splat(...)` — SV broadcasts scalars to arrays
        // natively, so a plain scalar value is all that's needed.
        if self.check(TokenKind::KwVec) {
            return Err(CompileError::general(
                "SV broadcasts scalars to all array elements natively — use a plain scalar value (e.g. `0`) instead",
                self.peek_span(),
            ));
        }
        let reset_value = self.parse_expr()?;

        // Accept token (Sync/Async) or lowercase ident (sync/async).
        let is_sync = self.check(TokenKind::Sync) || self.check_ident("sync");
        let is_async = self.check(TokenKind::Async) || self.check_ident("async");
        if is_sync || is_async {
            let kind = if is_sync {
                self.advance();
                ResetKind::Sync
            } else {
                self.advance();
                ResetKind::Async
            };
            // Accept token (high/low) or PascalCase ident (High/Low), matching
            // the type-expression convention Reset<Sync, High> / Reset<Async, Low>.
            let level = match self.peek_kind() {
                Some(TokenKind::High) => {
                    self.advance();
                    ResetLevel::High
                }
                Some(TokenKind::Low) => {
                    self.advance();
                    ResetLevel::Low
                }
                Some(TokenKind::Ident(ref s)) if s == "High" => {
                    self.advance();
                    ResetLevel::High
                }
                Some(TokenKind::Ident(ref s)) if s == "Low" => {
                    self.advance();
                    ResetLevel::Low
                }
                _ => {
                    return Err(CompileError::unexpected_token(
                        "high, low, High, or Low",
                        &self
                            .peek_kind()
                            .map(|k| k.to_string())
                            .unwrap_or("EOF".into()),
                        self.peek_span(),
                    ));
                }
            };
            Ok(RegReset::Explicit(rst_signal, kind, level, reset_value))
        } else {
            Ok(RegReset::Inherit(rst_signal, reset_value))
        }
    }

    /// Parse `reg default: [init <expr>] [reset <signal>=<value>] ;`
    fn parse_reg_default_decl(&mut self) -> Result<(), CompileError> {
        self.expect(TokenKind::Reg)?;
        self.expect(TokenKind::Default)?;
        self.expect(TokenKind::Colon)?;
        let init = if self.check(TokenKind::Init) {
            self.advance();
            Some(self.parse_expr()?)
        } else {
            None
        };
        let reset = if self.check_ident("reset") {
            self.advance();
            self.parse_reset_clause()?
        } else {
            RegReset::None
        };
        self.expect(TokenKind::Semi)?;
        self.reg_defaults = Some((init, reset));
        Ok(())
    }

    /// `ghost Name ... end ghost Name` — verification-only modeling code.
    /// `ghost` is contextual (an identifier everywhere else). The block's
    /// items are flattened into the module body, each tagged with the block
    /// name, so every pass sees ordinary regs/wires/lets/comb/seq.
    fn parse_ghost_block(&mut self, body: &mut Vec<ModuleBodyItem>) -> Result<(), CompileError> {
        self.advance(); // `ghost`
        let name = self.expect_ident()?;
        loop {
            let tag = Some(name.clone());
            match self.peek_kind() {
                Some(TokenKind::End) => break,
                Some(TokenKind::Reg) if !self.peek_default_at(1) => {
                    let mut r = self.parse_reg_decl()?;
                    r.ghost = tag;
                    body.push(ModuleBodyItem::RegDecl(r));
                }
                Some(TokenKind::Seq) => {
                    let mut b = self.parse_always_block()?;
                    b.ghost = tag;
                    body.push(ModuleBodyItem::RegBlock(b));
                }
                Some(TokenKind::Comb) => {
                    let mut b = self.parse_comb_block()?;
                    b.ghost = tag;
                    body.push(ModuleBodyItem::CombBlock(b));
                }
                Some(TokenKind::Let) => {
                    let mut l = self.parse_let_binding()?;
                    l.ghost = tag;
                    body.push(ModuleBodyItem::LetBinding(l));
                }
                Some(TokenKind::Wire) => {
                    let mut w = self.parse_wire_decl()?;
                    w.ghost = tag;
                    body.push(ModuleBodyItem::WireDecl(w));
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "reg, wire, let, comb, seq, or end ghost (a ghost block holds only modeling code)",
                        &other.to_string(),
                        self.peek_span(),
                    ));
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }
        let closing_start = self.expect(TokenKind::End)?.span;
        let keyword = self.expect_ident()?;
        if keyword.name != "ghost" {
            return Err(CompileError::general(
                &format!("expected `end ghost {}`", name.name),
                closing_start.merge(keyword.span),
            ));
        }
        let closing_name = self.expect_ident()?;
        if closing_name.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing_name.name,
                closing_name.span,
            ));
        }
        Ok(())
    }

    fn parse_wire_decl(&mut self) -> Result<WireDecl, CompileError> {
        let start = self.expect(TokenKind::Wire)?.span;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon)?;
        // Optional `unpacked` modifier: `wire name: unpacked Vec<T,N>;`
        // Mirrors the port modifier (§3.7); only legal on Vec<T,N>.
        let unpacked = self.eat_contextual("unpacked");
        // Optional `ascending` follows `unpacked` (mirror of port modifier).
        // See arch-com#307.
        let unpacked_ascending = if unpacked {
            self.eat_contextual("ascending")
        } else {
            false
        };
        // Special case for bus-typed wires (scalar or Vec): consume any
        // inline `<PARAM=val, ...>` param overrides. The bus param list
        // is stashed in `WireDecl.bus_params` so codegen can apply it to
        // each flattened signal width — without this, declarations like
        // `wire w: Vec<BusAxi4<ID_W=4>, 2>;` would carry the bus's
        // default param values into the flat signal emission and
        // mismatch any port that overrode the same params.
        let (ty, bus_params) = self.parse_wire_type_with_bus_params()?;
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        if unpacked && !matches!(ty, TypeExpr::Vec(..)) {
            return Err(CompileError::general(
                "`unpacked` is only valid on `Vec<T,N>` wires",
                start.merge(end_span),
            ));
        }
        Ok(WireDecl {
            ghost: None,
            name,
            ty,
            unpacked,
            unpacked_ascending,
            bus_params,
            span: start.merge(end_span),
        })
    }

    /// Parse a wire type. Accepts the standard forms plus two bus-typed
    /// shapes that carry inline param overrides:
    ///
    ///   wire w: BusName<PARAM=val, ...>;
    ///   wire w: Vec<BusName<PARAM=val, ...>, N>;
    ///
    /// Returns the standard TypeExpr (params stripped) plus the parsed
    /// param assignments. Empty Vec when none are present or when the
    /// type is non-bus.
    fn parse_wire_type_with_bus_params(
        &mut self,
    ) -> Result<(TypeExpr, Vec<ParamAssign>), CompileError> {
        // Vec<BusName<...>, N> path: detect Vec keyword and parse manually.
        if self.check(TokenKind::KwVec) {
            self.advance();
            self.expect(TokenKind::Lt)?;
            let old_no_angle = self.no_angle;
            self.no_angle = true;
            // Element type: try Named-with-params first (bus form), fall
            // back to a general type expr otherwise.
            let (elem_ty, bus_params) = if let Some(TokenKind::Ident(_)) = self.peek_kind() {
                let bus_ident = self.expect_ident()?;
                let params = if self.check(TokenKind::Lt) {
                    self.advance();
                    let mut assigns = Vec::new();
                    loop {
                        let pname = self.expect_ident()?;
                        self.expect(TokenKind::Eq)?;
                        let pval = self.parse_expr()?;
                        assigns.push(ParamAssign {
                            name: pname,
                            value: pval,
                            ty: None,
                        });
                        if !self.eat(TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(TokenKind::Gt)?;
                    assigns
                } else {
                    Vec::new()
                };
                (TypeExpr::Named(bus_ident), params)
            } else {
                // Not a Named element — re-enter the standard parser. No
                // bus params possible.
                (self.parse_type_expr()?, Vec::new())
            };
            self.expect(TokenKind::Comma)?;
            let count = self.parse_expr()?;
            self.no_angle = old_no_angle;
            self.expect(TokenKind::Gt)?;
            return Ok((
                TypeExpr::Vec(Box::new(elem_ty), Box::new(count)),
                bus_params,
            ));
        }
        // Scalar bus wire: `wire w: BusName<...>;`. Parse a bare ident
        // then check for inline params; if not present, fall through to
        // the regular type parser (covers Bool, UInt<N>, etc.).
        if let Some(TokenKind::Ident(_)) = self.peek_kind() {
            // Peek a second token to distinguish `BusName<...>` from
            // `BusName;` (a bare named type) from the type-keyword forms
            // (UInt, SInt, etc. start with the keyword kind, not Ident).
            let saved = self.pos;
            let bus_ident = self.expect_ident()?;
            if self.check(TokenKind::Lt) {
                self.advance();
                // `no_angle` so `>` isn't consumed as a comparison op inside
                // the param value expression (e.g. `ADDR_W=16>` would
                // otherwise parse `16 > ...`).
                let old_no_angle = self.no_angle;
                self.no_angle = true;
                let mut assigns = Vec::new();
                loop {
                    let pname = self.expect_ident()?;
                    self.expect(TokenKind::Eq)?;
                    let pval = self.parse_expr()?;
                    assigns.push(ParamAssign {
                        name: pname,
                        value: pval,
                        ty: None,
                    });
                    if !self.eat(TokenKind::Comma) {
                        break;
                    }
                }
                self.no_angle = old_no_angle;
                self.expect(TokenKind::Gt)?;
                return Ok((TypeExpr::Named(bus_ident), assigns));
            }
            // Not followed by `<` — could be a plain Named type; reuse
            // the existing path so its full grammar (e.g. struct types)
            // applies uniformly.
            self.pos = saved;
        }
        Ok((self.parse_type_expr()?, Vec::new()))
    }

    /// Parse a module-scope type alias:
    ///
    /// ```text
    /// type Name = <TypeExpr>;
    /// type Edge = BusAxi4<ADDR_W=32, ID_W=4>;
    /// type Pair = Vec<UInt<8>, 2>;
    /// ```
    ///
    /// The RHS reuses `parse_wire_type_with_bus_params` so the alias can
    /// carry bus param overrides identical to a wire / port at the use
    /// site. Aliases are pure substitutions — no parameterization on the
    /// LHS in MVP.
    fn parse_type_alias_decl(&mut self) -> Result<TypeAliasDecl, CompileError> {
        let start = self.expect(TokenKind::Type)?.span;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Eq)?;
        let (ty, bus_params) = self.parse_wire_type_with_bus_params()?;
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(TypeAliasDecl {
            name,
            ty,
            bus_params,
            span: start.merge(end_span),
            doc: None,
        })
    }

    fn parse_reg_decl(&mut self) -> Result<RegDecl, CompileError> {
        let start = self.expect(TokenKind::Reg)?.span;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon)?;
        let ty = self.parse_type_expr()?;

        // Optional `guard <sig>` — valid-signal guard annotation. Comes right after
        // TYPE, before init/reset, because it's a structural qualifier about the reg.
        let guard = if self.check(TokenKind::Guard) {
            self.advance();
            Some(self.expect_ident()?)
        } else {
            None
        };

        // Optional `multicycle <N>` — timing annotation declaring the reg has a
        // multi-cycle setup budget. Stays a single flop; codegen emits an SDC
        // `set_multicycle_path` constraint alongside the SV output. Position:
        // between the type/guard and the init/reset clauses (timing is a
        // structural qualifier about the reg, like `guard`).
        let multicycle = if self.check(TokenKind::Multicycle) {
            let mc_span = self.advance().span;
            let lit_tok = self.tokens.get(self.pos).cloned().ok_or_else(|| {
                CompileError::general("expected positive integer after `multicycle`", mc_span)
            })?;
            let n_parsed: Option<u128> = match &lit_tok.kind {
                TokenKind::DecLiteral(s) => s.replace('_', "").parse().ok(),
                _ => None,
            };
            let n = match n_parsed {
                Some(n) => {
                    self.advance();
                    n
                }
                None => {
                    return Err(CompileError::unexpected_token(
                        "positive integer literal after `multicycle`",
                        &lit_tok.kind.to_string(),
                        lit_tok.span,
                    ));
                }
            };
            if n < 1 {
                return Err(CompileError::general(
                    "`multicycle <N>` requires N >= 1 (got 0); the annotation is meaningless for N=0",
                    mc_span.merge(lit_tok.span),
                ));
            }
            if n > u32::MAX as u128 {
                return Err(CompileError::general(
                    "`multicycle <N>` value too large (must fit in u32)",
                    mc_span.merge(lit_tok.span),
                ));
            }
            Some(n as u32)
        } else {
            None
        };

        // `init` clause is optional — provides SV declaration initializer only.
        let init = if self.check(TokenKind::Init) {
            self.advance();
            Some(self.parse_expr()?)
        } else if let Some((default_init, _)) = &self.reg_defaults {
            default_init.clone()
        } else {
            None
        };

        // `reset` clause is optional when reg_defaults provides one.
        // New syntax: `reset rst=VALUE` where =VALUE is required.
        let reset = if self.check_ident("reset") {
            self.advance();
            self.parse_reset_clause()?
        } else if let Some((_, default_reset)) = &self.reg_defaults {
            default_reset.clone()
        } else {
            RegReset::None
        };

        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(RegDecl {
            ghost: None,
            name,
            ty,
            init,
            reset,
            guard,
            multicycle,
            span: start.merge(end_span),
        })
    }

    /// Parse `default seq on <clk> rising|falling;`
    fn parse_seq_default_decl(&mut self) -> Result<(), CompileError> {
        self.expect(TokenKind::Default)?;
        self.expect(TokenKind::Seq)?;
        self.expect(TokenKind::On)?;
        let clock = self.expect_ident()?;
        let clock_edge = if self.eat(TokenKind::Rising) {
            ClockEdge::Rising
        } else if self.eat(TokenKind::Falling) {
            ClockEdge::Falling
        } else {
            return Err(CompileError::unexpected_token(
                "rising or falling",
                &self
                    .peek_kind()
                    .map(|k| k.to_string())
                    .unwrap_or("EOF".into()),
                self.peek_span(),
            ));
        };
        self.expect(TokenKind::Semi)?;
        self.seq_default = Some((clock, clock_edge));
        Ok(())
    }

    fn parse_always_block(&mut self) -> Result<RegBlock, CompileError> {
        let start = self.expect(TokenKind::Seq)?.span;

        if self.bus_ghost && self.check(TokenKind::On) {
            return Err(CompileError::general(
                "ghost code in a bus names no clock: write `seq ... end seq`, and each module with a port of this bus supplies its clock",
                self.peek_span(),
            ));
        }
        // Explicit clock: `seq on clk rising/falling ...`
        if self.check(TokenKind::On) {
            self.advance(); // consume `on`
            let clock = self.expect_ident()?;
            let clock_edge = if self.eat(TokenKind::Rising) {
                ClockEdge::Rising
            } else if self.eat(TokenKind::Falling) {
                ClockEdge::Falling
            } else {
                return Err(CompileError::unexpected_token(
                    "rising or falling",
                    &self
                        .peek_kind()
                        .map(|k| k.to_string())
                        .unwrap_or("EOF".into()),
                    self.peek_span(),
                ));
            };

            let mut stmts = Vec::new();
            while !self.check_end_always() {
                stmts.push(self.parse_reg_stmt()?);
            }
            self.expect(TokenKind::End)?;
            self.expect(TokenKind::Seq)?;
            let end_span = self
                .tokens
                .get(self.pos.saturating_sub(1))
                .map(|t| t.span)
                .unwrap_or(start);
            return Ok(RegBlock {
                ghost: None,
                compiler_generated: false,
                clock,
                clock_edge,
                stmts,
                span: start.merge(end_span),
            });
        }

        // No `on` — use default clock.
        let (clock, clock_edge) = self.seq_default.clone().ok_or_else(|| {
            CompileError::general(
                "`seq` without `on <clk>` requires `default seq on <clk> rising|falling;`",
                start,
            )
        })?;

        let mut stmts = Vec::new();
        while !self.check_end_always() {
            stmts.push(self.parse_reg_stmt()?);
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Seq)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(RegBlock {
            ghost: None,
            compiler_generated: false,
            clock,
            clock_edge,
            stmts,
            span: start.merge(end_span),
        })
    }

    fn check_end_always(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Seq
    }

    // --- Thread ---

    /// Parse `thread [once] [Name] on CLK rising|falling, RST high|low ... end thread [Name]`
    fn parse_thread_block(&mut self) -> Result<ThreadBlock, CompileError> {
        let start = self.expect(TokenKind::Thread)?.span;

        // Optional `once`
        let once = self.check_ident("once");
        if once {
            self.advance();
        }

        // Optional name — peek: if we see Ident followed by `on`, it's a name.
        // If we see `on` directly, no name. If we see `Ident . Ident (`, this
        // is a TLM target binding: `thread port.method(args) on clk ...`.
        let (name, tlm_target) = if self.check(TokenKind::On) {
            (None, None)
        } else {
            let first = self.expect_ident()?;
            if self.check(TokenKind::Dot) {
                self.advance(); // consume `.`
                let method = self.expect_ident()?;
                let tag_lane = if self.eat(TokenKind::LBracket) {
                    let lane = self.parse_expr()?;
                    self.expect(TokenKind::RBracket)?;
                    Some(lane)
                } else {
                    None
                };
                self.expect(TokenKind::LParen)?;
                let mut args = Vec::new();
                if !self.check(TokenKind::RParen) {
                    loop {
                        args.push(self.expect_ident()?);
                        if self.check(TokenKind::Comma) {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                }
                self.expect(TokenKind::RParen)?;
                // The thread's display name for `end thread X.Y` matching
                // stays as the `port` ident; closing match accepts either
                // form (`end thread port` or `end thread port.method`).
                (
                    Some(first.clone()),
                    Some(TlmTargetBinding {
                        port: first,
                        method,
                        tag_lane,
                        args,
                    }),
                )
            } else {
                (Some(first), None)
            }
        };

        // Optional `implement [target] <port>.<method>(args...)` clause —
        // glues the thread to the current TLM lowering. Must come BEFORE the `on`
        // clock clause. Initiator form has empty parens (method calls
        // inside the body supply args at each site); target form binds
        // the declared args as thread-local names.
        let implement = if self.check_ident("implement") {
            self.advance();
            let kind = if self.check_ident("target") {
                self.advance();
                TlmImplementKind::Target
            } else {
                TlmImplementKind::Initiator
            };
            let port_i = self.expect_ident()?;
            self.expect(TokenKind::Dot)?;
            let method_i = self.expect_ident()?;
            self.expect(TokenKind::LParen)?;
            let mut args = Vec::new();
            if !self.check(TokenKind::RParen) {
                loop {
                    args.push(self.expect_ident()?);
                    if self.check(TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
            }
            self.expect(TokenKind::RParen)?;
            if kind == TlmImplementKind::Initiator && !args.is_empty() {
                return Err(CompileError::general(
                    "initiator-side `implement <port>.<method>()` must have empty parens — method args are supplied at each call site inside the thread body",
                    port_i.span,
                ));
            }
            Some(TlmImplementBinding {
                kind,
                port: port_i,
                method: method_i,
                args,
            })
        } else {
            None
        };

        // Clock clause: `on CLK rising|falling`
        self.expect(TokenKind::On)?;
        let clock = self.expect_ident()?;
        let clock_edge = if self.eat(TokenKind::Rising) {
            ClockEdge::Rising
        } else if self.eat(TokenKind::Falling) {
            ClockEdge::Falling
        } else {
            return Err(CompileError::unexpected_token(
                "rising or falling",
                &self
                    .peek_kind()
                    .map(|k| k.to_string())
                    .unwrap_or("EOF".into()),
                self.peek_span(),
            ));
        };

        // Reset clause: `, RST high|low`
        self.expect(TokenKind::Comma)?;
        let reset = self.expect_ident()?;
        let reset_level = if self.eat(TokenKind::High) {
            ResetLevel::High
        } else if self.eat(TokenKind::Low) {
            ResetLevel::Low
        } else {
            return Err(CompileError::unexpected_token(
                "high or low",
                &self
                    .peek_kind()
                    .map(|k| k.to_string())
                    .unwrap_or("EOF".into()),
                self.peek_span(),
            ));
        };

        // Optional leading default clauses. `default when` is the thread's
        // soft-reset escape; `default comb` is an unconditional comb prelude
        // applied in every lowered state before state-specific comb assigns.
        let mut default_when = None;
        let mut default_comb = Vec::new();
        while self.check(TokenKind::Default) {
            let default_span = self.advance().span;
            if self.check(TokenKind::When) {
                if default_when.is_some() {
                    return Err(CompileError::general(
                        "thread may contain at most one `default when` clause",
                        default_span,
                    ));
                }
                self.advance(); // consume `when`
                let cond = self.parse_expr()?;
                let mut dw_stmts = Vec::new();
                while !(self.pos + 1 < self.tokens.len()
                    && self.tokens[self.pos].kind == TokenKind::End
                    && self.tokens[self.pos + 1].kind == TokenKind::Default)
                {
                    dw_stmts.push(self.parse_thread_stmt()?);
                }
                self.expect(TokenKind::End)?;
                self.expect(TokenKind::Default)?;
                default_when = Some((cond, dw_stmts));
            } else if self.check(TokenKind::Comb) {
                if !default_comb.is_empty() {
                    return Err(CompileError::general(
                        "thread may contain at most one `default comb` clause",
                        default_span,
                    ));
                }
                self.advance(); // consume `comb`
                while !(self.pos + 1 < self.tokens.len()
                    && self.tokens[self.pos].kind == TokenKind::End
                    && self.tokens[self.pos + 1].kind == TokenKind::Default)
                {
                    default_comb.push(self.parse_comb_stmt()?);
                }
                self.expect(TokenKind::End)?;
                self.expect(TokenKind::Default)?;
            } else {
                return Err(CompileError::unexpected_token(
                    "`when` or `comb` after thread `default`",
                    &self
                        .peek_kind()
                        .map(|k| k.to_string())
                        .unwrap_or("EOF".into()),
                    self.peek_span(),
                ));
            }
        }

        // Body
        let mut body = Vec::new();
        while !self.check_end_thread() {
            body.push(self.parse_thread_stmt()?);
        }

        // `end thread [Name]`
        self.expect(TokenKind::End)?;
        let end_kw_span = self.expect(TokenKind::Thread)?.span;

        // If named, consume and verify closing name; if `once`, also consume closing `once`
        let end_span;
        if let Some(ref n) = name {
            let closing_name = self.expect_ident()?;
            if closing_name.name != n.name {
                return Err(CompileError::mismatched_closing(
                    &n.name,
                    &closing_name.name,
                    closing_name.span,
                ));
            }
            // TLM target: `end thread port.method` is allowed (and
            // recommended for readability) but `end thread port` is
            // also accepted.
            if tlm_target.is_some() && self.check(TokenKind::Dot) {
                self.advance();
                let method_close = self.expect_ident()?;
                let declared = tlm_target.as_ref().unwrap().method.name.clone();
                if method_close.name != declared {
                    return Err(CompileError::mismatched_closing(
                        &declared,
                        &method_close.name,
                        method_close.span,
                    ));
                }
            }
            end_span = closing_name.span;
        } else if once {
            // `end thread once`
            self.expect_contextual("once")?;
            end_span = self
                .tokens
                .get(self.pos.saturating_sub(1))
                .map(|t| t.span)
                .unwrap_or(end_kw_span);
        } else {
            end_span = end_kw_span;
        }

        Ok(ThreadBlock {
            name,
            clock,
            clock_edge,
            reset,
            reset_level,
            once,
            default_when,
            default_comb,
            tlm_target,
            implement,
            body,
            span: start.merge(end_span),
        })
    }

    fn check_end_thread(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Thread
    }

    /// Parse a single statement inside a thread block.
    fn parse_thread_stmt(&mut self) -> Result<ThreadStmt, CompileError> {
        // `if` → thread if/else
        if self.check(TokenKind::If) {
            return self.parse_thread_if();
        }

        // `fork ... and ... join`
        if self.check_ident("fork") {
            return self.parse_thread_fork_join();
        }

        // `join all;` — barrier for `target <= fork port.method(args);`.
        if self.check_ident("join") {
            let start = self.advance().span;
            self.expect_contextual("all")?;
            let semi_span = self.expect(TokenKind::Semi)?.span;
            return Ok(ThreadStmt::JoinAll(start.merge(semi_span)));
        }

        // `for var in start..end ... end for`
        if self.check(TokenKind::For) {
            return self.parse_thread_for();
        }

        // `lock resource_name ... end lock resource_name`
        if self.check_ident("lock") {
            return self.parse_thread_lock();
        }

        // `do ... until cond;` — hold comb outputs while waiting
        if self.check_ident("do") {
            return self.parse_thread_do_until();
        }

        // `log(...)` — debug output statement
        if self.check(TokenKind::Log) {
            return Ok(ThreadStmt::Log(self.parse_log_stmt()?));
        }

        // `return expr;` — valid only inside TLM method target threads.
        // Parser is scope-blind so we accept it here; lower_threads
        // produces a targeted error if used in a non-TLM-target thread.
        if self.check(TokenKind::Return) {
            let start = self.advance().span;
            let value = self.parse_expr()?;
            let semi_span = self.expect(TokenKind::Semi)?.span;
            return Ok(ThreadStmt::Return(value, start.merge(semi_span)));
        }

        // `wait` (contextual keyword)
        if self.check_ident("wait") {
            let wait_start = self.advance().span;
            // `wait until expr;` — Moore-style (≥1 cycle).
            if self.check_ident("until") {
                self.advance();
                let cond = self.parse_expr()?;
                let semi_span = self.expect(TokenKind::Semi)?.span;
                return Ok(ThreadStmt::WaitUntil(cond, wait_start.merge(semi_span)));
            }
            // Retired syntax: `wait 0+ cycle until expr;`.
            //
            // `0+` used to request Mealy-style wait fusion. The canonical
            // spelling is now:
            //
            //   if not <expr>
            //     wait until <expr>;
            //   end if
            //
            // Keep a targeted parse error for the old adjacent-token spelling
            // so users get a migration hint instead of a confusing `wait N
            // cycle` parse failure.
            let saved_pos = self.pos;
            if matches!(self.peek_kind(), Some(TokenKind::DecLiteral(s)) if s == "0") {
                let zero_end = self.tokens[self.pos].span.end;
                self.advance(); // consume 0
                let plus_adjacent =
                    self.check(TokenKind::Plus) && self.tokens[self.pos].span.start == zero_end;
                if plus_adjacent {
                    let plus_span = self.advance().span; // consume +
                    return Err(CompileError::general(
                        "`wait 0+ cycle until <cond>;` has been retired; use `if not <cond> ... wait until <cond>; ... end if` for zero-or-more-cycle fast-path waiting",
                        wait_start.merge(plus_span),
                    ));
                }
                // Not the Mealy form — backtrack so the numeric `wait N cycle`
                // path below handles the `0` we already consumed.
                self.pos = saved_pos;
            }
            // `wait N cycle;`
            let count = self.parse_expr()?;
            self.expect_contextual("cycle")?;
            let semi_span = self.expect(TokenKind::Semi)?.span;
            return Ok(ThreadStmt::WaitCycles(count, wait_start.merge(semi_span)));
        }

        // Assignment: `target = expr;` (comb) or `target <= expr;` (seq)
        // While parsing the target, disable `<=` as an infix op so it stays
        // available as the statement-level non-blocking-assignment token.
        let old_no_lteq = self.no_lteq;
        self.no_lteq = true;
        let target = self.parse_expr()?;
        self.no_lteq = old_no_lteq;
        if self.eat(TokenKind::Eq) {
            let value = self.parse_expr()?;
            let semi_span = self.expect(TokenKind::Semi)?.span;
            let span = target.span.merge(semi_span);
            Ok(ThreadStmt::CombAssign(CombAssign {
                target,
                value,
                span,
            }))
        } else if self.eat(TokenKind::LtEq) {
            let fork_start = if self.check_ident("fork") {
                Some(self.advance().span)
            } else {
                None
            };
            let value = self.parse_expr()?;
            let semi_span = self.expect(TokenKind::Semi)?.span;
            let span = target.span.merge(semi_span);
            let assign = RegAssign {
                target,
                value,
                span,
            };
            if let Some(fork_start) = fork_start {
                Ok(ThreadStmt::ForkTlmAssign(RegAssign {
                    span: fork_start.merge(semi_span),
                    ..assign
                }))
            } else {
                Ok(ThreadStmt::SeqAssign(assign))
            }
        } else {
            Err(CompileError::unexpected_token(
                "= or <=",
                &self
                    .peek_kind()
                    .map(|k| k.to_string())
                    .unwrap_or("EOF".into()),
                self.peek_span(),
            ))
        }
    }

    /// Diagnose a foreign-language `then` delimiter without reserving the name.
    /// A real assignment to a signal named `then` remains valid.
    fn reject_then_delimiter(&self) -> Result<(), CompileError> {
        if self.peek_str() != "then" {
            return Ok(());
        }
        if matches!(
            self.peek_real_kind_at(1),
            Some(
                TokenKind::Eq
                    | TokenKind::LtEq
                    | TokenKind::Dot
                    | TokenKind::LBracket
                    | TokenKind::At
                    | TokenKind::LParen
            )
        ) {
            return Ok(());
        }
        let token = self.tokens[self.pos..]
            .iter()
            .find(|t| !matches!(t.kind, TokenKind::DocOuter(_) | TokenKind::DocInner(_)))
            .expect("peek_str found then");
        Err(CompileError::general(
            "unexpected `then` after condition; syntax: if <condition> <statements> { elsif <condition> <statements> } [ else <statements> ] end if",
            token.span,
        ))
    }

    /// Parse `if ... elsif ... else ... end if` inside a thread block.
    fn parse_thread_if(&mut self) -> Result<ThreadStmt, CompileError> {
        let start = self.expect(TokenKind::If)?.span;
        let cond = self.parse_expr()?;
        self.reject_then_delimiter()?;

        let mut then_stmts = Vec::new();
        while !self.check_end_if() && !self.check(TokenKind::Else) && !self.check(TokenKind::ElsIf)
        {
            then_stmts.push(self.parse_thread_stmt()?);
        }

        let mut else_stmts = Vec::new();
        if self.check(TokenKind::ElsIf) {
            self.tokens[self.pos].kind = TokenKind::If;
            let nested = self.parse_thread_if()?;
            else_stmts.push(nested);
        } else if self.check(TokenKind::Else) {
            self.advance();
            while !self.check_end_if() {
                else_stmts.push(self.parse_thread_stmt()?);
            }
            self.expect(TokenKind::End)?;
            self.expect(TokenKind::If)?;
        } else {
            self.expect(TokenKind::End)?;
            self.expect(TokenKind::If)?;
        }

        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(ThreadStmt::IfElse(ThreadIfElse {
            cond,
            then_stmts,
            else_stmts,
            unique: false,
            span: start.merge(end_span),
        }))
    }

    /// Parse `fork ... and ... join` inside a thread block.
    fn parse_thread_fork_join(&mut self) -> Result<ThreadStmt, CompileError> {
        let start = self.expect_contextual("fork")?.span;
        let mut branches: Vec<Vec<ThreadStmt>> = Vec::new();

        // Parse first branch
        let mut branch = Vec::new();
        loop {
            // Check for `and` (branch separator) or `join` (end)
            if self.check(TokenKind::And) {
                self.advance();
                branches.push(std::mem::take(&mut branch));
                continue;
            }
            if self.check_ident("join") {
                let end_span = self.advance().span;
                branches.push(std::mem::take(&mut branch));
                return Ok(ThreadStmt::ForkJoin(branches, start.merge(end_span)));
            }
            branch.push(self.parse_thread_stmt()?);
        }
    }

    /// Parse `for var in start..end ... end for` inside a thread block.
    fn parse_thread_for(&mut self) -> Result<ThreadStmt, CompileError> {
        let start = self.expect(TokenKind::For)?.span;
        let var = self.expect_ident()?;
        self.expect_contextual("in")?;
        let range_start = self.parse_expr()?;
        self.expect(TokenKind::DotDot)?;
        let range_end = self.parse_expr()?;

        let mut body = Vec::new();
        while !self.check_end_for() {
            body.push(self.parse_thread_stmt()?);
        }
        self.expect(TokenKind::End)?;
        let end_span = self.expect(TokenKind::For)?.span;

        Ok(ThreadStmt::For {
            var,
            start: range_start,
            end: range_end,
            body,
            span: start.merge(end_span),
        })
    }

    fn check_end_for(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::For
    }

    /// Check for `end lock` (contextual — `lock` is an Ident)
    fn check_end_lock(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && matches!(&self.tokens[self.pos + 1].kind, TokenKind::Ident(s) if s == "lock")
    }

    /// Parse `lock resource_name ... end lock resource_name`
    fn parse_thread_lock(&mut self) -> Result<ThreadStmt, CompileError> {
        let start = self.expect_contextual("lock")?.span;
        let resource = self.expect_ident()?;

        let mut body = Vec::new();
        while !self.check_end_lock() {
            body.push(self.parse_thread_stmt()?);
        }
        self.expect(TokenKind::End)?;
        self.expect_contextual("lock")?;
        let closing = self.expect_ident()?;
        if closing.name != resource.name {
            return Err(CompileError::mismatched_closing(
                &resource.name,
                &closing.name,
                closing.span,
            ));
        }

        Ok(ThreadStmt::Lock {
            resource,
            body,
            span: start.merge(closing.span),
        })
    }

    /// Parse `do ... until cond;` inside a thread block.
    /// Body contains comb/seq assigns held while waiting for the condition.
    fn parse_thread_do_until(&mut self) -> Result<ThreadStmt, CompileError> {
        let start = self.expect_contextual("do")?.span;

        let mut body = Vec::new();
        while !self.check_ident("until") {
            body.push(self.parse_thread_stmt()?);
        }
        self.expect_contextual("until")?;
        let cond = self.parse_expr()?;
        let semi_span = self.expect(TokenKind::Semi)?.span;

        Ok(ThreadStmt::DoUntil {
            body,
            cond,
            span: start.merge(semi_span),
        })
    }

    /// Parse `resource name : mutex<policy>;` / `resource name : semaphore<N, policy>;`
    /// (one-liner) or the block form with a trailing `hook ... end resource name`.
    ///
    /// `policy` is one of: `round_robin`, `priority`, `lru`, `weighted<W>`,
    /// or any other identifier — treated as `Custom(<ident>)`. A `Custom`
    /// policy may add a `hook grant_select(...) = FnName(...);` clause; the
    /// hook closes with `end resource <name>`.
    ///
    /// `semaphore<N, policy>` additionally parses a leading const expr `N`
    /// (module param references allowed, e.g. `semaphore<WORKERS, priority>`)
    /// followed by a comma before the policy.
    fn parse_resource_decl(&mut self) -> Result<ResourceDecl, CompileError> {
        let start = self.expect_contextual("resource")?.span;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon)?;

        // Parse `mutex<policy>` or `semaphore<N, policy>` — the policy
        // grammar is identical to `arbiter`'s in both cases.
        let is_semaphore = self.check_ident("semaphore");
        if is_semaphore {
            self.expect_contextual("semaphore")?;
        } else {
            self.expect_contextual("mutex")?;
        }
        self.expect(TokenKind::Lt)?;
        let n_expr = if is_semaphore {
            let n = self.parse_type_arg_expr()?;
            self.expect(TokenKind::Comma)?;
            Some(n)
        } else {
            None
        };
        let policy_ident = self.expect_ident()?;
        let policy = match policy_ident.name.as_str() {
            "round_robin" => ArbiterPolicy::RoundRobin,
            "priority" => ArbiterPolicy::Priority,
            "lru" => ArbiterPolicy::Lru,
            "weighted" => {
                // `mutex<weighted<W>>` / `semaphore<N, weighted<W>>` — inner `<W>` (param expr).
                self.expect(TokenKind::Lt)?;
                let w = self.parse_type_arg_expr()?;
                self.expect(TokenKind::Gt)?;
                ArbiterPolicy::Weighted(w)
            }
            // Any other identifier is treated as a custom-policy function name.
            _ => ArbiterPolicy::Custom(policy_ident),
        };
        self.expect(TokenKind::Gt)?;

        // Either one-liner `;` or block form with optional `hook` + `end resource <name>`.
        let mut hook: Option<crate::ast::ArbiterHookDecl> = None;
        let end_span = if self.check(TokenKind::Semi) {
            self.expect(TokenKind::Semi)?.span
        } else {
            // Block form: optional hook clause, then `end resource <name>`.
            if self.check(TokenKind::Hook) {
                hook = Some(self.parse_arbiter_hook()?);
            }
            self.expect(TokenKind::End)?;
            self.expect_contextual("resource")?;
            let closing = self.expect_ident()?;
            if closing.name != name.name {
                return Err(CompileError::mismatched_closing(
                    &name.name,
                    &closing.name,
                    closing.span,
                ));
            }
            closing.span
        };

        let kind = match n_expr {
            Some(n) => crate::ast::ResourceKind::Semaphore(n),
            None => crate::ast::ResourceKind::Mutex,
        };

        Ok(ResourceDecl {
            name,
            kind,
            policy,
            hook,
            span: start.merge(end_span),
        })
    }

    fn parse_latch_block(&mut self) -> Result<LatchBlock, CompileError> {
        let start = self.expect(TokenKind::Latch)?.span;
        self.expect(TokenKind::On)?;
        let enable = self.expect_ident()?;

        let mut stmts = Vec::new();
        while !self.check_end_latch() {
            stmts.push(self.parse_reg_stmt()?);
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Latch)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(LatchBlock {
            enable,
            stmts,
            span: start.merge(end_span),
        })
    }

    fn check_end_latch(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Latch
    }

    /// Parse `log(Level, "TAG", "fmt", arg, ...) ;`
    /// or    `log file("path") (Level, "TAG", "fmt", arg, ...) ;`
    fn parse_log_stmt(&mut self) -> Result<LogStmt, CompileError> {
        let start = self.expect(TokenKind::Log)?.span;

        // Optional: file("path")
        let file = if matches!(self.peek_kind(), Some(TokenKind::Ident(ref s)) if s == "file") {
            self.advance();
            self.expect(TokenKind::LParen)?;
            let path = match self.peek_kind() {
                Some(TokenKind::StringLit(s)) => {
                    let p = s.clone();
                    self.advance();
                    p
                }
                _ => {
                    return Err(CompileError::unexpected_token(
                        "file path string literal",
                        &self
                            .peek_kind()
                            .map(|k| k.to_string())
                            .unwrap_or("EOF".into()),
                        self.peek_span(),
                    ))
                }
            };
            self.expect(TokenKind::RParen)?;
            Some(path)
        } else {
            None
        };

        self.expect(TokenKind::LParen)?;

        // Verbosity level: PascalCase ident
        let level = match self.peek_kind() {
            Some(TokenKind::Ident(name)) => {
                let level = match name.as_str() {
                    "Always" => LogLevel::Always,
                    "Low"    => LogLevel::Low,
                    "Medium" => LogLevel::Medium,
                    "High"   => LogLevel::High,
                    "Full"   => LogLevel::Full,
                    "Debug"  => LogLevel::Debug,
                    other => return Err(CompileError::general(
                        &format!("unknown log level `{other}`; expected Always, Low, Medium, High, Full, or Debug"),
                        self.peek_span(),
                    )),
                };
                self.advance();
                level
            }
            _ => {
                return Err(CompileError::unexpected_token(
                    "log level (Always/Low/Medium/High/Full/Debug)",
                    &self
                        .peek_kind()
                        .map(|k| k.to_string())
                        .unwrap_or("EOF".into()),
                    self.peek_span(),
                ))
            }
        };
        self.expect(TokenKind::Comma)?;

        // Tag string
        let tag = match self.peek_kind() {
            Some(TokenKind::StringLit(s)) => {
                let t = s.clone();
                self.advance();
                t
            }
            _ => {
                return Err(CompileError::unexpected_token(
                    "tag string literal",
                    &self
                        .peek_kind()
                        .map(|k| k.to_string())
                        .unwrap_or("EOF".into()),
                    self.peek_span(),
                ))
            }
        };
        self.expect(TokenKind::Comma)?;

        // Format string
        let fmt = match self.peek_kind() {
            Some(TokenKind::StringLit(s)) => {
                let f = s.clone();
                self.advance();
                f
            }
            _ => {
                return Err(CompileError::unexpected_token(
                    "format string literal",
                    &self
                        .peek_kind()
                        .map(|k| k.to_string())
                        .unwrap_or("EOF".into()),
                    self.peek_span(),
                ))
            }
        };

        // Optional args
        let mut args = Vec::new();
        while self.eat(TokenKind::Comma) {
            args.push(self.parse_expr()?);
        }

        let end = self.expect(TokenKind::RParen)?.span;
        self.expect(TokenKind::Semi)?;
        Ok(LogStmt {
            level,
            tag,
            fmt,
            args,
            file,
            span: start.merge(end),
        })
    }

    fn parse_reg_stmt(&mut self) -> Result<Stmt, CompileError> {
        let unique = self.eat(TokenKind::Unique);
        if self.check(TokenKind::If) {
            return self.parse_reg_if(unique);
        }
        if self.check(TokenKind::Match) {
            return self.parse_reg_match(unique);
        }
        if unique {
            return Err(CompileError::general(
                "'unique' can only precede 'if' or 'match'",
                self.peek_span(),
            ));
        }
        if self.check(TokenKind::Log) {
            return Ok(Stmt::Log(self.parse_log_stmt()?));
        }
        if self.check(TokenKind::For) {
            return self.parse_seq_for_loop();
        }
        if self.check(TokenKind::Init) {
            return self.parse_init_block();
        }
        // `wait until cond;` — pipeline stage multi-cycle boundary
        if self.check_ident("wait") {
            let wait_start = self.advance().span;
            if self.check_ident("until") {
                self.advance();
                let cond = self.parse_expr()?;
                let semi_span = self.expect(TokenKind::Semi)?.span;
                return Ok(Stmt::WaitUntil(cond, wait_start.merge(semi_span)));
            }
            return Err(CompileError::general(
                "expected 'until' after 'wait' in seq block",
                self.peek_span(),
            ));
        }
        // `do ... until cond;` — hold outputs while waiting for condition
        if self.check_ident("do") {
            let do_start = self.advance().span;
            let mut body = Vec::new();
            while !self.check_ident("until") {
                body.push(self.parse_reg_stmt()?);
            }
            self.advance(); // consume 'until'
            let cond = self.parse_expr()?;
            let semi_span = self.expect(TokenKind::Semi)?.span;
            return Ok(Stmt::DoUntil {
                body,
                cond,
                span: do_start.merge(semi_span),
            });
        }
        // Assignment: target <= value;
        // Suppress `<=` as an infix op while parsing the target so it stays
        // available as the non-blocking-assignment token.
        let old_no_lteq = self.no_lteq;
        self.no_lteq = true;
        let target = self.parse_expr()?;
        self.no_lteq = old_no_lteq;
        if self.check(TokenKind::Semi) {
            if let Some(stmt) = desugar_cc_method_call_reg_stmt(&target) {
                self.expect(TokenKind::Semi)?;
                return Ok(stmt);
            }
        }
        self.expect(TokenKind::LtEq)?;
        let value = self.parse_expr()?;
        self.expect(TokenKind::Semi)?;
        let span = target.span.merge(value.span);
        Ok(Stmt::Assign(RegAssign {
            target,
            value,
            span,
        }))
    }

    fn parse_reg_if(&mut self, unique: bool) -> Result<Stmt, CompileError> {
        let start = self.expect(TokenKind::If)?.span;
        let cond = self.parse_expr()?;
        self.reject_then_delimiter()?;
        let mut then_stmts = Vec::new();
        while !self.check_end_if() && !self.check(TokenKind::Else) && !self.check(TokenKind::ElsIf)
        {
            then_stmts.push(self.parse_reg_stmt()?);
        }

        let mut else_stmts = Vec::new();
        if self.check(TokenKind::ElsIf) {
            // `elsif` — desugar to nested IfElse (replaces old `else if` chaining)
            // Rewrite the ElsIf token to If so parse_reg_if can consume it
            self.tokens[self.pos].kind = TokenKind::If;
            let nested = self.parse_reg_if(false)?;
            else_stmts.push(nested);
        } else if self.check(TokenKind::Else) {
            self.advance(); // consume `else`
                            // `else` body — parse until `end if`
            while !self.check_end_if() {
                else_stmts.push(self.parse_reg_stmt()?);
            }
            self.expect(TokenKind::End)?;
            self.expect(TokenKind::If)?;
        } else {
            // No else branch — just `end if`
            self.expect(TokenKind::End)?;
            self.expect(TokenKind::If)?;
        }

        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(Stmt::IfElse(IfElse {
            cond,
            then_stmts,
            else_stmts,
            unique,
            span: start.merge(end_span),
        }))
    }

    fn check_end_if(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::If
    }

    fn parse_reg_match(&mut self, unique: bool) -> Result<Stmt, CompileError> {
        let start = self.expect(TokenKind::Match)?.span;
        let scrutinee = self.parse_expr()?;
        let mut arms = Vec::new();
        while !self.check_end_match() {
            let pattern = self.parse_pattern()?;
            self.expect(TokenKind::FatArrow)?;
            let mut body = Vec::new();
            // Single statement or block until next pattern/end
            body.push(self.parse_reg_stmt()?);
            arms.push(MatchArm { pattern, body });
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Match)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(Stmt::Match(MatchStmt {
            scrutinee,
            arms,
            unique,
            span: start.merge(end_span),
        }))
    }

    fn check_end_match(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Match
    }

    fn parse_pattern(&mut self) -> Result<Pattern, CompileError> {
        if self.eat(TokenKind::Underscore) {
            return Ok(Pattern::Wildcard);
        }
        // Numeric literal patterns: `0 =>`, `42 =>`, `0xFF =>`
        match self.peek_kind() {
            Some(TokenKind::DecLiteral(_))
            | Some(TokenKind::HexLiteral(_))
            | Some(TokenKind::BinLiteral(_))
            | Some(TokenKind::SizedLiteral(_)) => {
                let expr = self.parse_literal()?;
                return Ok(Pattern::Literal(expr));
            }
            _ => {}
        }
        let ident = self.expect_ident()?;
        // `_` as identifier (alternative wildcard)
        if ident.name == "_" {
            return Ok(Pattern::Wildcard);
        }
        if self.eat(TokenKind::ColonColon) {
            let variant = self.expect_ident()?;
            Ok(Pattern::EnumVariant(ident, variant))
        } else {
            Ok(Pattern::Ident(ident))
        }
    }

    fn parse_comb_block(&mut self) -> Result<CombBlock, CompileError> {
        let start = self.expect(TokenKind::Comb)?.span;

        let mut stmts = Vec::new();
        while !self.check_end_comb() {
            stmts.push(self.parse_comb_stmt()?);
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Comb)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(CombBlock {
            ghost: None,
            stmts,
            span: start.merge(end_span),
        })
    }

    fn check_end_comb(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Comb
    }

    /// Parse `for VAR in RANGE ... end for` — the surrounding scaffolding,
    /// generic over the body statement type. Caller passes the body parser
    /// (`parse_reg_stmt` for seq, `parse_comb_stmt` for comb), and wraps the
    /// returned `ForLoop<S>` in the right enum variant.
    fn parse_for_loop_generic<S>(
        &mut self,
        mut parse_body: impl FnMut(&mut Self) -> Result<S, CompileError>,
    ) -> Result<ForLoop<S>, CompileError> {
        let start = self.expect(TokenKind::For)?.span;
        let var = self.expect_ident()?;
        self.expect_contextual("in")?;

        let range = if self.check(TokenKind::LBrace) {
            self.advance();
            let mut values = Vec::new();
            loop {
                values.push(self.parse_expr()?);
                if !self.eat(TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RBrace)?;
            ForRange::ValueList(values)
        } else {
            let range_start = self.parse_expr()?;
            self.expect(TokenKind::DotDot)?;
            let range_end = self.parse_expr()?;
            ForRange::Range(range_start, range_end)
        };

        let mut body = Vec::new();
        while !(self.check(TokenKind::End)
            && self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos + 1].kind == TokenKind::For)
        {
            body.push(parse_body(self)?);
        }
        self.expect(TokenKind::End)?;
        let end_span = self.expect(TokenKind::For)?.span;
        Ok(ForLoop {
            var,
            range,
            body,
            span: start.merge(end_span),
        })
    }

    fn parse_seq_for_loop(&mut self) -> Result<Stmt, CompileError> {
        let fl = self.parse_for_loop_generic(|p| p.parse_reg_stmt())?;
        Ok(Stmt::For(fl))
    }

    fn parse_comb_for_loop(&mut self) -> Result<Stmt, CompileError> {
        let fl = self.parse_for_loop_generic(|p| p.parse_comb_stmt())?;
        Ok(Stmt::For(fl))
    }

    /// Parse `init on RST.asserted \n body \n end init`
    fn parse_init_block(&mut self) -> Result<Stmt, CompileError> {
        let start = self.expect(TokenKind::Init)?.span;
        self.expect(TokenKind::On)?;
        // Expect: IDENT.asserted
        let reset_signal = self.expect_ident()?;
        self.expect(TokenKind::Dot)?;
        let field = self.expect_ident()?;
        if field.name != "asserted" {
            return Err(CompileError::general(
                "expected `.asserted` after reset signal in `init on`",
                field.span,
            ));
        }
        let mut body = Vec::new();
        while !(self.check(TokenKind::End)
            && self.peek_kind_at(self.pos + 1) == Some(TokenKind::Init))
        {
            body.push(self.parse_reg_stmt()?);
        }
        self.expect(TokenKind::End)?;
        let end_span = self.expect(TokenKind::Init)?.span;
        Ok(Stmt::Init(InitBlock {
            reset_signal,
            body,
            span: start.merge(end_span),
        }))
    }

    fn parse_comb_stmt(&mut self) -> Result<Stmt, CompileError> {
        let unique = self.eat(TokenKind::Unique);
        if self.check(TokenKind::If) {
            return self.parse_comb_if(unique);
        }
        if self.check(TokenKind::Match) {
            return self.parse_comb_match(unique);
        }
        if unique {
            return Err(CompileError::general(
                "'unique' can only precede 'if' or 'match'",
                self.peek_span(),
            ));
        }
        if self.check(TokenKind::Log) {
            return Ok(Stmt::Log(self.parse_log_stmt()?));
        }
        if self.check(TokenKind::For) {
            return self.parse_comb_for_loop();
        }
        // target = expr;   OR   bare method-call statement (credit_channel sugar).
        let target = self.parse_expr()?;
        if self.check(TokenKind::Semi) {
            // Candidate for `port.ch.send(x);` or `port.ch.pop();` sugar.
            if let Some(stmt) = desugar_cc_method_call_comb_stmt(&target) {
                self.expect(TokenKind::Semi)?;
                return Ok(stmt);
            }
        }
        self.expect(TokenKind::Eq)?;
        let value = self.parse_expr()?;
        self.expect(TokenKind::Semi)?;
        let span = target.span.merge(value.span);
        Ok(Stmt::Assign(CombAssign {
            target,
            value,
            span,
        }))
    }

    fn parse_comb_if(&mut self, unique: bool) -> Result<Stmt, CompileError> {
        let start = self.expect(TokenKind::If)?.span;
        let cond = self.parse_expr()?;
        self.reject_then_delimiter()?;
        let mut then_stmts = Vec::new();
        while !self.check_end_if() && !self.check(TokenKind::Else) && !self.check(TokenKind::ElsIf)
        {
            then_stmts.push(self.parse_comb_stmt()?);
        }

        let mut else_stmts = Vec::new();
        if self.check(TokenKind::ElsIf) {
            self.tokens[self.pos].kind = TokenKind::If;
            let nested = self.parse_comb_if(false)?;
            else_stmts.push(nested);
        } else if self.check(TokenKind::Else) {
            self.advance();
            while !self.check_end_if() {
                else_stmts.push(self.parse_comb_stmt()?);
            }
            self.expect(TokenKind::End)?;
            self.expect(TokenKind::If)?;
        } else {
            self.expect(TokenKind::End)?;
            self.expect(TokenKind::If)?;
        }

        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(Stmt::IfElse(IfElse {
            cond,
            then_stmts,
            else_stmts,
            unique,
            span: start.merge(end_span),
        }))
    }

    fn parse_comb_match(&mut self, unique: bool) -> Result<Stmt, CompileError> {
        let start = self.expect(TokenKind::Match)?.span;
        let scrutinee = self.parse_expr()?;
        let mut arms = Vec::new();
        while !self.check_end_match() {
            let pattern = self.parse_pattern()?;
            self.expect(TokenKind::FatArrow)?;
            // Comb match-arm body is a single comb statement (kept as
            // Stmt — previously cast to Stmt for `Vec<MatchArm<Stmt>>`,
            // which forced the typecheck to recheck under seq semantics).
            let comb_stmt = self.parse_comb_stmt()?;
            arms.push(MatchArm {
                pattern,
                body: vec![comb_stmt],
            });
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Match)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(Stmt::Match(MatchStmt {
            scrutinee,
            arms,
            unique,
            span: start.merge(end_span),
        }))
    }

    fn parse_let_binding(&mut self) -> Result<LetBinding, CompileError> {
        let start = self.expect(TokenKind::Let)?.span;
        // Struct destructuring: `let {field1, field2, ...} = expr;`
        // Lives alongside the single-ident `let x [: T] = expr;` form.
        // Types are inferred from the RHS's struct definition; no type
        // annotation allowed.
        if self.check(TokenKind::LBrace) {
            self.advance(); // {
            let mut fields: Vec<Ident> = Vec::new();
            if !self.check(TokenKind::RBrace) {
                fields.push(self.expect_ident()?);
                while self.eat(TokenKind::Comma) {
                    if self.check(TokenKind::RBrace) {
                        break;
                    }
                    fields.push(self.expect_ident()?);
                }
            }
            self.expect(TokenKind::RBrace)?;
            self.expect(TokenKind::Eq)?;
            let value = self.parse_expr()?;
            self.expect(TokenKind::Semi)?;
            let end_span = self
                .tokens
                .get(self.pos.saturating_sub(1))
                .map(|t| t.span)
                .unwrap_or(start);
            // Placeholder name — unused in destructuring mode. Carry the
            // span so diagnostics still have a location.
            let placeholder = Ident {
                name: String::from("_destructure"),
                span: start,
            };
            return Ok(LetBinding {
                ghost: None,
                name: placeholder,
                ty: None,
                value,
                span: start.merge(end_span),
                destructure_fields: fields,
            });
        }
        let name = self.expect_ident()?;
        let ty = if self.eat(TokenKind::Colon) {
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        self.expect(TokenKind::Eq)?;
        let value = self.parse_expr()?;
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(LetBinding {
            ghost: None,
            name,
            ty,
            value,
            span: start.merge(end_span),
            destructure_fields: Vec::new(),
        })
    }

    fn parse_pipe_reg_decl(&mut self) -> Result<PipeRegDecl, CompileError> {
        let start = self.expect(TokenKind::PipeReg)?.span;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon)?;
        let source = self.expect_ident()?;
        // Expect the contextual keyword "stages"
        let stages_ident = self.expect_ident()?;
        if stages_ident.name != "stages" {
            return Err(CompileError::unexpected_token(
                "stages",
                &stages_ident.name,
                stages_ident.span,
            ));
        }
        let stages_tok = self.advance();
        let stages = match &stages_tok.kind {
            TokenKind::DecLiteral(s) => s
                .parse::<u32>()
                .map_err(|_| CompileError::general("invalid stage count", stages_tok.span))?,
            _ => {
                return Err(CompileError::unexpected_token(
                    "integer literal",
                    &stages_tok.kind.to_string(),
                    stages_tok.span,
                ))
            }
        };
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(PipeRegDecl {
            name,
            source,
            stages,
            span: start.merge(end_span),
        })
    }

    // ── Assert / Cover ────────────────────────────────────────────────────────

    /// Parse `assert [name:] expr;` or `cover [name:] expr;`
    ///
    /// Name disambiguation: if the next token is an Ident followed by `:` (and
    /// the token after `:` is NOT `:`, ruling out `::` paths), treat it as the
    /// label. Otherwise the expression starts immediately.
    fn parse_assert_decl(&mut self) -> Result<AssertDecl, CompileError> {
        let start = self.peek_span();
        let kind = match self.peek_kind() {
            Some(TokenKind::Assert) => {
                self.advance();
                AssertKind::Assert
            }
            Some(TokenKind::Cover) => {
                self.advance();
                AssertKind::Cover
            }
            Some(TokenKind::Assume) => {
                self.advance();
                AssertKind::Assume
            }
            _ => {
                return Err(CompileError::general(
                    "expected assert, assume, or cover",
                    self.peek_span(),
                ))
            }
        };
        // Optional engine tag: `assert<bound_err> name: expr;`
        let engine = if kind == AssertKind::Assert && self.peek_kind() == Some(TokenKind::Lt) {
            self.advance();
            let tag = self.expect_ident()?;
            if tag.name != "bound_err" {
                return Err(CompileError::general(
                    &format!(
                        "unknown assert engine tag `{}` — the only supported tag is `bound_err`",
                        tag.name
                    ),
                    tag.span,
                ));
            }
            self.expect(TokenKind::Gt)?;
            AssertEngine::BoundErr
        } else {
            AssertEngine::Solver
        };

        // Optional label: `name :` where `:` is not followed by another `:`
        let name = if matches!(self.peek_kind(), Some(TokenKind::Ident(_)))
            && self.peek_kind_at(self.pos + 1) == Some(TokenKind::Colon)
            && self.peek_kind_at(self.pos + 2) != Some(TokenKind::Colon)
        {
            let n = self.expect_ident()?;
            self.expect(TokenKind::Colon)?;
            Some(n)
        } else {
            None
        };

        let expr = self.parse_expr()?;
        let end = self.expect(TokenKind::Semi)?.span;
        Ok(AssertDecl {
            kind,
            engine,
            name,
            expr,
            span: start.merge(end),
        })
    }

    fn parse_inst(&mut self) -> Result<InstDecl, CompileError> {
        let start = self.expect(TokenKind::Inst)?.span;
        let name = self.expect_ident()?;
        self.expect(TokenKind::Colon)?;
        let module_name = self.expect_ident()?;

        let mut param_assigns = Vec::new();
        let mut connections = Vec::new();
        let mut for_loops = Vec::new();
        let mut auto_connect: Option<Span> = None;

        while !self.check_end_inst() {
            if self.check(TokenKind::For) {
                for_loops.push(self.parse_inst_for_loop()?);
                continue;
            }
            // `auto;` — auto-connect directive. Recognised contextually
            // (`auto` is NOT a lexer keyword), so a port genuinely named
            // `auto` still parses as a connection: the disambiguator is the
            // token that follows, `;` for the directive vs `<-`/`->` for a
            // connection.
            if self.check_ident("auto")
                && matches!(self.peek_kind_at(self.pos + 1), Some(TokenKind::Semi))
            {
                let span = self.advance().span; // consume `auto`
                self.advance(); // consume `;`
                if auto_connect.is_some() {
                    return Err(CompileError::general(
                        &format!("duplicate `auto;` in inst `{}`", name.name),
                        span,
                    ));
                }
                auto_connect = Some(span);
                continue;
            }
            if self.check_param() {
                self.advance();
                let pname = self.expect_ident()?;
                self.expect(TokenKind::Eq)?;
                // Type-param override (e.g. `param T = UInt<DATA_WIDTH>;`) —
                // detected by leading type keyword. Otherwise parse as a
                // value expression.
                let (value, ty) = if self.is_type_start() {
                    let te = self.parse_type_expr()?;
                    let span = pname.span;
                    let placeholder = Expr::new(ExprKind::Literal(LitKind::Dec(0)), span);
                    (placeholder, Some(te))
                } else {
                    (self.parse_expr()?, None)
                };
                self.expect(TokenKind::Semi)?;
                param_assigns.push(ParamAssign {
                    name: pname,
                    value,
                    ty,
                });
            } else if matches!(self.peek_kind(), Some(TokenKind::Ident(_))) {
                let cstart = self.peek_span();
                let mut port_name = self.expect_ident()?;
                // Support indexed port group syntax: name[i].member → namei_member
                // AND indexed Vec-of-bus connection: name[i] → name_i (no `.member`).
                if self.eat(TokenKind::LBracket) {
                    let idx_tok = self.advance();
                    let idx = match &idx_tok.kind {
                        TokenKind::DecLiteral(s) => s.parse::<u32>().map_err(|_| {
                            CompileError::general("invalid port index", idx_tok.span)
                        })?,
                        _ => {
                            return Err(CompileError::unexpected_token(
                                "integer index",
                                &idx_tok.kind.to_string(),
                                idx_tok.span,
                            ))
                        }
                    };
                    self.expect(TokenKind::RBracket)?;
                    if self.eat(TokenKind::Dot) {
                        // Indexed port-group member: `request[0].valid` → `request0_valid`
                        // (matches the ports[N] flattening convention).
                        let member = self.expect_ident()?;
                        port_name = Ident::new(
                            format!("{}{idx}_{}", port_name.name, member.name),
                            port_name.span.merge(member.span),
                        );
                    } else {
                        // Indexed Vec-of-bus connection: `chans[0]` → `chans_0`
                        // (matches the SV / sim signature flattening of
                        // `port chans: initiator Vec<BusName, N>;`).
                        let end_span = idx_tok.span;
                        port_name = Ident::new(
                            format!("{}_{}", port_name.name, idx),
                            port_name.span.merge(end_span),
                        );
                    }
                // Support dot notation for port group members: group.member → group_member
                } else if self.eat(TokenKind::Dot) {
                    let member = self.expect_ident()?;
                    port_name = Ident::new(
                        format!("{}_{}", port_name.name, member.name),
                        port_name.span.merge(member.span),
                    );
                }
                let direction = if self.eat(TokenKind::LArrow) {
                    ConnectDir::Input
                } else if self.eat(TokenKind::RArrow) {
                    ConnectDir::Output
                } else {
                    return Err(CompileError::unexpected_token(
                        "<- or ->",
                        &self
                            .peek_kind()
                            .map(|k| k.to_string())
                            .unwrap_or("EOF".into()),
                        self.peek_span(),
                    ));
                };
                let signal = self.parse_expr()?;
                // Optional: `as Reset<Async[, Low]>` — override reset type at instantiation
                let reset_override = if self.check(TokenKind::As) {
                    if matches!(self.peek_kind_at(self.pos + 1), Some(TokenKind::Reset)) {
                        self.advance(); // consume `as`
                        self.advance(); // consume `Reset`
                        self.expect(TokenKind::Lt)?;
                        let kind = if self.eat(TokenKind::Sync) {
                            ResetKind::Sync
                        } else if self.eat(TokenKind::Async) {
                            ResetKind::Async
                        } else {
                            return Err(CompileError::unexpected_token(
                                "Sync or Async",
                                &self
                                    .peek_kind()
                                    .map(|k| k.to_string())
                                    .unwrap_or("EOF".into()),
                                self.peek_span(),
                            ));
                        };
                        let level = if self.eat(TokenKind::Comma) {
                            match self.peek_kind() {
                                Some(TokenKind::Ident(s)) if s == "High" => {
                                    self.advance();
                                    ResetLevel::High
                                }
                                Some(TokenKind::Ident(s)) if s == "Low" => {
                                    self.advance();
                                    ResetLevel::Low
                                }
                                _ => {
                                    return Err(CompileError::unexpected_token(
                                        "High or Low",
                                        &self
                                            .peek_kind()
                                            .map(|k| k.to_string())
                                            .unwrap_or("EOF".into()),
                                        self.peek_span(),
                                    ))
                                }
                            }
                        } else {
                            ResetLevel::High
                        };
                        self.expect(TokenKind::Gt)?;
                        Some((kind, level))
                    } else {
                        None
                    }
                } else {
                    None
                };
                self.expect(TokenKind::Semi)?;
                let end_span = self
                    .tokens
                    .get(self.pos.saturating_sub(1))
                    .map(|t| t.span)
                    .unwrap_or(cstart);
                connections.push(Connection {
                    port_name,
                    direction,
                    signal,
                    reset_override,
                    span: cstart.merge(end_span),
                });
            } else {
                return Err(CompileError::unexpected_token(
                    "param or port connection",
                    &self
                        .peek_kind()
                        .map(|k| k.to_string())
                        .unwrap_or("EOF".into()),
                    self.peek_span(),
                ));
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Inst)?;
        let closing_name = self.expect_ident()?;
        if closing_name.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing_name.name,
                closing_name.span,
            ));
        }

        Ok(InstDecl {
            span: start.merge(closing_name.span),
            name,
            module_name,
            param_assigns,
            connections,
            for_loops,
            auto_connect,
        })
    }

    /// Parse a single connection statement (e.g. `port <- signal;`).
    /// Used inside inst body for-loops.
    fn parse_inst_connection(&mut self) -> Result<Connection, CompileError> {
        let cstart = self.peek_span();
        // `auto;` is an inst-body directive, not a connection — reject it
        // inside a wiring `for` loop with a message that says so, instead of
        // the bare "expected <- or ->" the ident path would produce.
        if self.check_ident("auto")
            && matches!(self.peek_kind_at(self.pos + 1), Some(TokenKind::Semi))
        {
            return Err(CompileError::general(
                "`auto;` is not allowed inside an inst-body `for` loop — put it \
                 directly in the inst body (it applies to the whole inst)",
                cstart,
            ));
        }
        let mut port_name = self.expect_ident()?;
        if self.eat(TokenKind::LBracket) {
            // Inside an inst-body for-loop, the index can be either a literal
            // (e.g. `ins[0]`) or an identifier referring to the loop variable
            // (e.g. `ins[k]`). After elaboration substitution the ident becomes
            // a literal, so we accept either at parse time.
            let idx_tok = self.advance();
            let idx_str = match &idx_tok.kind {
                TokenKind::DecLiteral(s) => s.clone(),
                TokenKind::Ident(s) => s.clone(),
                _ => {
                    return Err(CompileError::unexpected_token(
                        "integer index or loop variable",
                        &idx_tok.kind.to_string(),
                        idx_tok.span,
                    ))
                }
            };
            self.expect(TokenKind::RBracket)?;
            if self.eat(TokenKind::Dot) {
                let member = self.expect_ident()?;
                port_name = Ident::new(
                    format!("{}{idx_str}_{}", port_name.name, member.name),
                    port_name.span.merge(member.span),
                );
            } else {
                let end_span = idx_tok.span;
                port_name = Ident::new(
                    format!("{}_{}", port_name.name, idx_str),
                    port_name.span.merge(end_span),
                );
            }
        } else if self.eat(TokenKind::Dot) {
            let member = self.expect_ident()?;
            port_name = Ident::new(
                format!("{}_{}", port_name.name, member.name),
                port_name.span.merge(member.span),
            );
        }
        let direction = if self.eat(TokenKind::LArrow) {
            ConnectDir::Input
        } else if self.eat(TokenKind::RArrow) {
            ConnectDir::Output
        } else {
            return Err(CompileError::unexpected_token(
                "<- or ->",
                &self
                    .peek_kind()
                    .map(|k| k.to_string())
                    .unwrap_or("EOF".into()),
                self.peek_span(),
            ));
        };
        let signal = self.parse_expr()?;
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(cstart);
        Ok(Connection {
            port_name,
            direction,
            signal,
            reset_override: None,
            span: cstart.merge(end_span),
        })
    }

    /// Parse a `for VAR in START..END  body  end for` block whose body
    /// consists of inst connection statements (possibly with nested
    /// for-loops). Used inside `parse_inst`.
    fn parse_inst_for_loop(&mut self) -> Result<InstForLoop, CompileError> {
        let start_tok = self.expect(TokenKind::For)?.span;
        let var = self.expect_ident()?;
        self.expect_contextual("in")?;
        let range_start = self.parse_expr()?;
        self.expect(TokenKind::DotDot)?;
        let range_end = self.parse_expr()?;

        let mut body = Vec::new();
        while !(self.check(TokenKind::End)
            && self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos + 1].kind == TokenKind::For)
        {
            if self.check(TokenKind::For) {
                body.push(InstBodyItem::For(self.parse_inst_for_loop()?));
            } else if matches!(self.peek_kind(), Some(TokenKind::Ident(_))) {
                body.push(InstBodyItem::Connection(self.parse_inst_connection()?));
            } else {
                return Err(CompileError::unexpected_token(
                    "port connection or nested `for`",
                    &self
                        .peek_kind()
                        .map(|k| k.to_string())
                        .unwrap_or("EOF".into()),
                    self.peek_span(),
                ));
            }
        }
        self.expect(TokenKind::End)?;
        let end_span = self.expect(TokenKind::For)?.span;
        Ok(InstForLoop {
            var,
            start: range_start,
            end: range_end,
            body,
            span: start_tok.merge(end_span),
        })
    }

    fn check_end_inst(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Inst
    }

    // ── Generate ──────────────────────────────────────────────────────────────

    fn check_end_generate_for(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::GenerateFor
    }

    fn check_end_generate_if(&self) -> bool {
        // Stop at `end generate_if`
        if self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::GenerateIf
        {
            return true;
        }
        // Also stop at `generate_else` so the caller can consume it
        if self.check(TokenKind::GenerateElse) {
            return true;
        }
        false
    }

    fn parse_gen_items_for(&mut self) -> Result<Vec<GenItem>, CompileError> {
        let mut items = Vec::new();
        while !self.check_end_generate_for() {
            match self.peek_kind() {
                Some(TokenKind::Inst) => items.push(GenItem::Inst(self.parse_inst()?)),
                Some(TokenKind::Ident(ref s)) if s == "connect" => {
                    items.push(GenItem::TlmConnect(self.parse_tlm_connect()?));
                }
                Some(TokenKind::Thread) => items.push(GenItem::Thread(self.parse_thread_block()?)),
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    items.push(GenItem::Assert(self.parse_assert_decl()?));
                }
                Some(TokenKind::Seq) => {
                    items.push(GenItem::Seq(self.parse_always_block()?));
                }
                Some(TokenKind::Comb) => {
                    items.push(GenItem::Comb(self.parse_comb_block()?));
                }
                // `wire w_i: T;` inside generate_for — the loop var is
                // substituted into the wire name (e.g. `w_i` → `w_0`,
                // `w_1`, …) at elaboration time, producing one wire per
                // iteration. Forces elaboration-time unrolling of the
                // surrounding `generate_for` (same as for inst items),
                // since SV genvars can't introduce new wire identifiers
                // per iteration.
                Some(TokenKind::Wire) => {
                    items.push(GenItem::Wire(self.parse_wire_decl()?));
                }
                // Module-scope declarations (port / reg / let) are not allowed
                // inside generate_for — the body is for per-iteration members
                // (insts, seq / comb, threads, asserts, wires). Declarations
                // go at module scope; use Vec types for per-element access.
                // This keeps the SV boundary from sprouting `_0 / _1 / ... /
                // _N-1` scalar port names for what is naturally a single
                // indexed signal.
                Some(tok @ (TokenKind::Port | TokenKind::Reg | TokenKind::Let)) => {
                    let (kw, hint) = match tok {
                        TokenKind::Port => (
                            "port",
                            "Declare ports at module scope using Vec types for \
                             per-iteration elements, e.g. `port done: out Vec<Bool, N>;` \
                             outside, then `done -> done[i];` inside an inst here.",
                        ),
                        TokenKind::Reg => (
                            "reg",
                            "Declare Vec-typed regs at module scope and index them in a \
                             seq / comb block here, e.g. `reg store: Vec<UInt<8>, N> ...;` \
                             outside, then `store[i] <= ...;` inside generate_for.",
                        ),
                        _ => (
                            "let",
                            "Move the let binding to module scope; reference it freely \
                             from seq / comb inside generate_for.",
                        ),
                    };
                    return Err(CompileError::general(
                        &format!("'{kw}' declarations are not allowed inside generate_for. {hint}"),
                        self.peek_span(),
                    ));
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "inst, connect, thread, seq, comb, wire, assert, or cover",
                        &other.to_string(),
                        self.peek_span(),
                    ));
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }
        Ok(items)
    }

    fn parse_gen_items_if(&mut self) -> Result<Vec<GenItem>, CompileError> {
        let mut items = Vec::new();
        while !self.check_end_generate_if() {
            match self.peek_kind() {
                Some(TokenKind::Port) => items.push(GenItem::Port(self.parse_port_decl()?)),
                Some(TokenKind::Inst) => items.push(GenItem::Inst(self.parse_inst()?)),
                Some(TokenKind::Ident(ref s)) if s == "connect" => {
                    items.push(GenItem::TlmConnect(self.parse_tlm_connect()?));
                }
                Some(TokenKind::Thread) => items.push(GenItem::Thread(self.parse_thread_block()?)),
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    items.push(GenItem::Assert(self.parse_assert_decl()?));
                }
                Some(TokenKind::Wire) => items.push(GenItem::Wire(self.parse_wire_decl()?)),
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "port, inst, connect, thread, wire, assert, or cover",
                        &other.to_string(),
                        self.peek_span(),
                    ));
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }
        Ok(items)
    }

    fn parse_generate_for(&mut self) -> Result<GenerateDecl, CompileError> {
        let start = self.expect(TokenKind::GenerateFor)?.span;
        let var = self.expect_ident()?;
        self.expect_contextual("in")?;
        let range_start = self.parse_expr()?;
        self.expect(TokenKind::DotDot)?;
        let range_end = self.parse_expr()?;
        let items = self.parse_gen_items_for()?;
        // Consume `end generate_for`
        self.expect(TokenKind::End)?;
        let end_span = self.expect(TokenKind::GenerateFor)?.span;
        Ok(GenerateDecl::For(GenerateFor {
            span: start.merge(end_span),
            var,
            start: range_start,
            end: range_end,
            items,
        }))
    }

    fn parse_generate_if(&mut self) -> Result<GenerateDecl, CompileError> {
        let start = self.expect(TokenKind::GenerateIf)?.span;
        let cond = self.parse_expr()?;
        let then_items = self.parse_gen_items_if()?;
        // Optional `generate_else ... end generate_if`
        let else_items = if self.check(TokenKind::GenerateElse) {
            self.advance(); // consume `generate_else`
            self.parse_gen_items_if()?
        } else {
            Vec::new()
        };
        // Consume `end generate_if`
        self.expect(TokenKind::End)?;
        let end_span = self.expect(TokenKind::GenerateIf)?.span;
        Ok(GenerateDecl::If(GenerateIf {
            span: start.merge(end_span),
            cond,
            then_items,
            else_items,
        }))
    }

    /// Parse an expression inside angle brackets (no `>` or `>=` as binop)
    fn parse_type_arg_expr(&mut self) -> Result<Expr, CompileError> {
        let old = self.no_angle;
        self.no_angle = true;
        let result = self.parse_expr();
        self.no_angle = old;
        result
    }

    // --- Type Expressions ---
    pub fn parse_type_expr(&mut self) -> Result<TypeExpr, CompileError> {
        match self.peek_kind() {
            Some(TokenKind::UInt) => {
                self.advance();
                self.expect(TokenKind::Lt)?;
                let width = self.parse_type_arg_expr()?;
                self.expect_angle_close()?;
                Ok(TypeExpr::UInt(Box::new(width)))
            }
            Some(TokenKind::SInt) => {
                self.advance();
                self.expect(TokenKind::Lt)?;
                let width = self.parse_type_arg_expr()?;
                self.expect_angle_close()?;
                Ok(TypeExpr::SInt(Box::new(width)))
            }
            Some(TokenKind::Bool) => {
                self.advance();
                Ok(TypeExpr::Bool)
            }
            Some(TokenKind::FP32) => {
                self.advance();
                Ok(TypeExpr::FP32)
            }
            Some(TokenKind::BF16) => {
                self.advance();
                Ok(TypeExpr::BF16)
            }
            Some(TokenKind::FP8E4M3) => {
                self.advance();
                Ok(TypeExpr::FP8E4M3)
            }
            Some(TokenKind::FP6E2M3) => {
                self.advance();
                Ok(TypeExpr::FP6E2M3)
            }
            Some(TokenKind::E8M0) => {
                self.advance();
                Ok(TypeExpr::E8M0)
            }
            Some(TokenKind::UE4M3) => {
                self.advance();
                Ok(TypeExpr::UE4M3)
            }
            Some(TokenKind::FP6E3M2) => {
                self.advance();
                Ok(TypeExpr::FP6E3M2)
            }
            Some(TokenKind::FP4E2M1) => {
                self.advance();
                Ok(TypeExpr::FP4E2M1)
            }
            Some(TokenKind::FP8E5M2) => {
                self.advance();
                Ok(TypeExpr::FP8E5M2)
            }
            Some(TokenKind::Bit) => {
                self.advance();
                Ok(TypeExpr::Bit)
            }
            Some(TokenKind::Clock) => {
                self.advance();
                self.expect(TokenKind::Lt)?;
                let domain = self.expect_ident()?;
                self.expect_angle_close()?;
                Ok(TypeExpr::Clock(domain))
            }
            Some(TokenKind::Reset) => {
                self.advance();
                self.expect(TokenKind::Lt)?;
                // kind: Sync | Async
                let kind = if self.eat(TokenKind::Sync) {
                    ResetKind::Sync
                } else if self.eat(TokenKind::Async) {
                    ResetKind::Async
                } else {
                    return Err(CompileError::unexpected_token(
                        "Sync or Async",
                        &self
                            .peek_kind()
                            .map(|k| k.to_string())
                            .unwrap_or("EOF".into()),
                        self.peek_span(),
                    ));
                };
                // Optional polarity: Reset<Sync, High> or Reset<Sync> (defaults High)
                let level = if self.eat(TokenKind::Comma) {
                    match self.peek_kind() {
                        Some(TokenKind::Ident(s)) if s == "High" => {
                            self.advance();
                            ResetLevel::High
                        }
                        Some(TokenKind::Ident(s)) if s == "Low" => {
                            self.advance();
                            ResetLevel::Low
                        }
                        _ => {
                            return Err(CompileError::unexpected_token(
                                "High or Low",
                                &self
                                    .peek_kind()
                                    .map(|k| k.to_string())
                                    .unwrap_or("EOF".into()),
                                self.peek_span(),
                            ));
                        }
                    }
                } else {
                    ResetLevel::High // default
                };
                self.expect_angle_close()?;
                Ok(TypeExpr::Reset(kind, level))
            }
            Some(TokenKind::KwVec) => {
                self.advance();
                self.expect(TokenKind::Lt)?;
                let elem = self.parse_type_expr()?;
                self.expect(TokenKind::Comma)?;
                let size = self.parse_type_arg_expr()?;
                self.expect_angle_close()?;
                Ok(TypeExpr::Vec(Box::new(elem), Box::new(size)))
            }
            // `ScaledVec<Elem, N, Scale>` — a block-scaled vector. Three
            // arguments, unlike Vec's two: the scale type is a parameter
            // because MX and NVFP4 differ on it (E8M0 vs UE4M3).
            Some(TokenKind::KwScaledVec) => {
                self.advance();
                self.expect(TokenKind::Lt)?;
                let elem = self.parse_type_expr()?;
                self.expect(TokenKind::Comma)?;
                let size = self.parse_type_arg_expr()?;
                self.expect(TokenKind::Comma)?;
                let scale = self.parse_type_expr()?;
                self.expect_angle_close()?;
                Ok(TypeExpr::ScaledVec(
                    Box::new(elem),
                    Box::new(size),
                    Box::new(scale),
                ))
            }
            Some(TokenKind::Ident(_)) => {
                let ident = self.expect_ident()?;
                Ok(TypeExpr::Named(ident))
            }
            Some(other) => Err(CompileError::unexpected_token(
                "type",
                &other.to_string(),
                self.peek_span(),
            )),
            None => Err(CompileError::UnexpectedEof),
        }
    }

    // --- Expression Parsing (Pratt) ---
    pub fn parse_expr(&mut self) -> Result<Expr, CompileError> {
        self.parse_ternary()
    }

    /// Parse a ternary expression (lower precedence than all binary ops).
    /// Right-associative: a ? b : c ? d : e  →  a ? b : (c ? d : e)
    fn parse_ternary(&mut self) -> Result<Expr, CompileError> {
        let cond = self.parse_expr_bp(0)?;
        if self.check(TokenKind::Question) {
            self.advance(); // consume `?`
            let then_expr = self.parse_ternary()?;
            self.expect(TokenKind::Colon)?;
            let else_expr = self.parse_ternary()?;
            let span = cond.span.merge(else_expr.span);
            Ok(Expr {
                kind: ExprKind::Ternary(Box::new(cond), Box::new(then_expr), Box::new(else_expr)),
                span,
                parenthesized: false,
            })
        } else {
            Ok(cond)
        }
    }

    fn parse_expr_bp(&mut self, min_bp: u8) -> Result<Expr, CompileError> {
        let mut lhs = self.parse_prefix()?;

        loop {
            // Postfix `@N` — latency annotation on pipe_reg references.
            // Valid on LHS (sink side, N = declared depth) and on RHS (source
            // side, only N = 0 in v1 per doc/archive/plan_pipe_reg_at_syntax.md).
            // Parser is permissive here; typecheck enforces the placement
            // and value constraints.
            if self.check(TokenKind::At) {
                self.advance(); // @
                let n_expr = self.parse_prefix()?;
                let n = match &n_expr.kind {
                    ExprKind::Literal(LitKind::Dec(v))
                    | ExprKind::Literal(LitKind::Hex(v))
                    | ExprKind::Literal(LitKind::Bin(v))
                    | ExprKind::Literal(LitKind::Sized(_, v)) => *v as u32,
                    _ => {
                        return Err(CompileError::general(
                            "`@N` latency must be an integer literal",
                            n_expr.span,
                        ))
                    }
                };
                let span = lhs.span.merge(n_expr.span);
                lhs = Expr {
                    kind: ExprKind::LatencyAt(Box::new(lhs), n),
                    span,
                    parenthesized: false,
                };
                continue;
            }
            // Postfix: `.field`, `.method<N>()`, `[i]`, `as T`
            if self.check(TokenKind::Dot) {
                self.advance();
                let field = self.expect_ident()?;
                // Method call with paren args: .reverse(N), plus the
                // Vec reduction/predicate family (any/all/count/contains/
                // reduce_or/reduce_and/reduce_xor).
                // Any `ident . ident (` shape parses as a method call —
                // there is no syntactic ambiguity at this point (function
                // calls in ARCH are `Name(args)`, never `recv.name(args)`).
                // Historically this was an allowlist (`reverse`, `any`,
                // `send`, `pop`, etc.) but that prevented user-defined
                // TLM method names from parsing cleanly.
                let paren_method = self.check(TokenKind::LParen);
                if paren_method {
                    self.advance(); // (
                    let mut args = Vec::new();
                    if !self.check(TokenKind::RParen) {
                        args.push(self.parse_expr()?);
                        while self.check(TokenKind::Comma) {
                            self.advance();
                            args.push(self.parse_expr()?);
                        }
                    }
                    self.expect(TokenKind::RParen)?;
                    let span = lhs.span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                    lhs = Expr {
                        kind: ExprKind::MethodCall(Box::new(lhs), field, args),
                        span,
                        parenthesized: false,
                    };
                } else if self.check(TokenKind::Lt) && is_method_name(&field.name) {
                    self.advance(); // <
                    let old_no_angle = self.no_angle;
                    self.no_angle = true;
                    let mut type_args = vec![self.parse_expr()?];
                    while self.check(TokenKind::Comma) {
                        self.advance();
                        type_args.push(self.parse_expr()?);
                    }
                    self.no_angle = old_no_angle;
                    self.expect(TokenKind::Gt)?;
                    self.expect(TokenKind::LParen)?;
                    self.expect(TokenKind::RParen)?;
                    let span = lhs.span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                    lhs = Expr {
                        kind: ExprKind::MethodCall(Box::new(lhs), field, type_args),
                        span,
                        parenthesized: false,
                    };
                } else {
                    let span = lhs.span.merge(field.span);
                    lhs = Expr {
                        kind: ExprKind::FieldAccess(Box::new(lhs), field),
                        span,
                        parenthesized: false,
                    };
                }
                continue;
            }

            if self.check(TokenKind::LBracket) {
                self.advance();
                let first = self.parse_expr()?;
                // Part-select: expr[start +: width] or expr[start -: width]
                // `+:` / `-:` may arrive as a single PlusColon/MinusColon token (no space)
                // OR as a separate Plus/Minus + Colon token pair (with space); handle both.
                let is_plus_colon = self.check(TokenKind::PlusColon)
                    || (self.check(TokenKind::Plus)
                        && self.peek_kind_at(self.pos + 1) == Some(TokenKind::Colon));
                let is_minus_colon = self.check(TokenKind::MinusColon)
                    || (self.check(TokenKind::Minus)
                        && self.peek_kind_at(self.pos + 1) == Some(TokenKind::Colon));
                if is_plus_colon || is_minus_colon {
                    let up = is_plus_colon;
                    self.advance(); // consume + or - (or +: as one token)
                                    // If spaced form, also consume the separate `:` token
                    if self.check(TokenKind::Colon) {
                        self.advance();
                    }
                    let width = self.parse_expr()?;
                    self.expect(TokenKind::RBracket)?;
                    let span = lhs.span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                    lhs = Expr {
                        kind: ExprKind::PartSelect(
                            Box::new(lhs),
                            Box::new(first),
                            Box::new(width),
                            up,
                        ),
                        span,
                        parenthesized: false,
                    };
                } else if self.check(TokenKind::Colon) {
                    // bit-slice: expr[hi:lo]
                    self.advance();
                    let lo = self.parse_expr()?;
                    self.expect(TokenKind::RBracket)?;
                    let span = lhs.span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                    lhs = Expr {
                        kind: ExprKind::BitSlice(Box::new(lhs), Box::new(first), Box::new(lo)),
                        span,
                        parenthesized: false,
                    };
                } else {
                    // index: expr[i]
                    self.expect(TokenKind::RBracket)?;
                    let span = lhs.span.merge(self.tokens[self.pos.saturating_sub(1)].span);
                    lhs = Expr {
                        kind: ExprKind::Index(Box::new(lhs), Box::new(first)),
                        span,
                        parenthesized: false,
                    };
                }
                continue;
            }

            if self.check(TokenKind::As) {
                self.advance();
                let ty = self.parse_type_expr()?;
                let span = lhs.span; // approximate
                lhs = Expr {
                    kind: ExprKind::Cast(Box::new(lhs), Box::new(ty)),
                    span,
                    parenthesized: false,
                };
                continue;
            }

            // `inside` set membership operator
            if self.check(TokenKind::Inside) {
                // `inside` has the same precedence as the other relational
                // operators.  Respect the Pratt binding-power floor so an
                // operator being parsed at a higher precedence (for example
                // the RHS of `a + b`) remains outside the membership test.
                let (l_bp, _) = inside_binding_power();
                if l_bp < min_bp {
                    break;
                }
                let lhs_span = lhs.span;
                self.advance();
                self.expect(TokenKind::LBrace)?;
                let mut members = Vec::new();
                loop {
                    let e = self.parse_expr()?;
                    if self.eat(TokenKind::DotDot) {
                        let end = self.parse_expr()?;
                        members.push(InsideMember::Range(e, end));
                    } else {
                        members.push(InsideMember::Single(e));
                    }
                    if !self.eat(TokenKind::Comma) {
                        break;
                    }
                }
                let end_span = self.expect(TokenKind::RBrace)?.span;
                lhs = Expr {
                    kind: ExprKind::Inside(Box::new(lhs), members),
                    span: lhs_span.merge(end_span),
                    parenthesized: false,
                };
                continue;
            }

            // Infix
            let Some(op) = self.peek_binop() else { break };
            let (l_bp, r_bp) = infix_binding_power(op);
            if l_bp < min_bp {
                break;
            }
            // Track deprecated `implies` keyword usage for a stderr warning
            // surfaced by the CLI driver. The symbolic `|->` form is the
            // recommended spelling.
            if matches!(self.peek_kind(), Some(TokenKind::Implies)) {
                self.deprecated_implies_spans.push(self.peek_span());
            }
            self.advance(); // consume operator (first token)
                            // Wrapping operators are two tokens (+%, -%, *%); consume the trailing %
            if matches!(op, BinOp::AddWrap | BinOp::SubWrap | BinOp::MulWrap) {
                self.advance(); // consume %
            }
            let rhs = self.parse_expr_bp(r_bp)?;
            let span = lhs.span.merge(rhs.span);
            lhs = Expr {
                kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)),
                span,
                parenthesized: false,
            };
        }

        Ok(lhs)
    }

    fn parse_prefix(&mut self) -> Result<Expr, CompileError> {
        match self.peek_kind() {
            Some(TokenKind::Let) => Err(CompileError::general(
                "unexpected `let` in statement/expression; declare `let <name>: <type> = <expression>;` at module/FSM scope, or assign an existing wire in comb / register in seq",
                self.peek_span(),
            )),
            Some(TokenKind::If) => Err(CompileError::general(
                "unexpected `if` in expression; syntax: <condition> ? <true_expression> : <false_expression>",
                self.peek_span(),
            )),
            Some(TokenKind::HashHash) => {
                // SVA `##N expr` — forward cycle-shift sugar. Only legal
                // inside assert/cover bodies (typecheck enforces).
                let tok = self.advance();
                let n_tok = match self.peek_kind() {
                    Some(_) => self.advance(),
                    None => return Err(CompileError::UnexpectedEof),
                };
                let n_val: u32 = match &n_tok.kind {
                    TokenKind::DecLiteral(s) => s.parse().map_err(|_| {
                        CompileError::general("`##N` cycle count out of range", n_tok.span)
                    })?,
                    _ => {
                        return Err(CompileError::general(
                            "`##N` requires an integer literal cycle count",
                            n_tok.span,
                        ))
                    }
                };
                if n_val == 0 {
                    return Err(CompileError::general(
                        "`##0 expr` is just `expr`; use the bare expression instead",
                        n_tok.span,
                    ));
                }
                let operand = self.parse_expr_bp(prefix_bp())?;
                let span = tok.span.merge(operand.span);
                Ok(Expr {
                    kind: ExprKind::SvaNext(n_val, Box::new(operand)),
                    span,
                    parenthesized: false,
                })
            }
            // `not` keyword and `!` symbol are exact aliases for logical-not
            // (same token semantics, same precedence) — mirrors `&&`==`and` /
            // `||`==`or`. Bitwise complement stays `~` (BitNot). `!=` is a
            // distinct token (BangEq), so `a != b` is unaffected.
            Some(TokenKind::Not) | Some(TokenKind::Bang) => {
                let tok = self.advance();
                let operand = self.parse_expr_bp(prefix_bp())?;
                let span = tok.span.merge(operand.span);
                Ok(Expr {
                    kind: ExprKind::Unary(UnaryOp::Not, Box::new(operand)),
                    span,
                    parenthesized: false,
                })
            }
            Some(TokenKind::Tilde) => {
                let tok = self.advance();
                let operand = self.parse_expr_bp(prefix_bp())?;
                let span = tok.span.merge(operand.span);
                Ok(Expr {
                    kind: ExprKind::Unary(UnaryOp::BitNot, Box::new(operand)),
                    span,
                    parenthesized: false,
                })
            }
            Some(TokenKind::Minus) => {
                let tok = self.advance();
                let operand = self.parse_expr_bp(prefix_bp())?;
                let span = tok.span.merge(operand.span);
                Ok(Expr {
                    kind: ExprKind::Unary(UnaryOp::Neg, Box::new(operand)),
                    span,
                    parenthesized: false,
                })
            }
            Some(TokenKind::Amp) => {
                let tok = self.advance();
                let operand = self.parse_expr_bp(prefix_bp())?;
                let span = tok.span.merge(operand.span);
                Ok(Expr {
                    kind: ExprKind::Unary(UnaryOp::RedAnd, Box::new(operand)),
                    span,
                    parenthesized: false,
                })
            }
            Some(TokenKind::Pipe) => {
                let tok = self.advance();
                let operand = self.parse_expr_bp(prefix_bp())?;
                let span = tok.span.merge(operand.span);
                Ok(Expr {
                    kind: ExprKind::Unary(UnaryOp::RedOr, Box::new(operand)),
                    span,
                    parenthesized: false,
                })
            }
            Some(TokenKind::Caret) => {
                let tok = self.advance();
                let operand = self.parse_expr_bp(prefix_bp())?;
                let span = tok.span.merge(operand.span);
                Ok(Expr {
                    kind: ExprKind::Unary(UnaryOp::RedXor, Box::new(operand)),
                    span,
                    parenthesized: false,
                })
            }
            Some(TokenKind::LParen) => {
                self.advance();
                let mut expr = self.parse_expr()?;
                self.expect(TokenKind::RParen)?;
                expr.parenthesized = true;
                Ok(expr)
            }
            // $clog2(expr)
            Some(TokenKind::Clog2) => {
                let start = self.advance().span;
                self.expect(TokenKind::LParen)?;
                let arg = self.parse_expr()?;
                let end = self.expect(TokenKind::RParen)?;
                Ok(Expr {
                    kind: ExprKind::Clog2(Box::new(arg)),
                    span: start.merge(end.span),
                    parenthesized: false,
                })
            }
            // signed(expr) — same-width reinterpret to SInt
            Some(TokenKind::Signed) => {
                let start = self.advance().span;
                self.expect(TokenKind::LParen)?;
                let arg = self.parse_expr()?;
                let end = self.expect(TokenKind::RParen)?;
                Ok(Expr {
                    kind: ExprKind::Signed(Box::new(arg)),
                    span: start.merge(end.span),
                    parenthesized: false,
                })
            }
            // onehot(index) — one-hot decode: 1 << index
            Some(TokenKind::Onehot) => {
                let start = self.advance().span;
                self.expect(TokenKind::LParen)?;
                let arg = self.parse_expr()?;
                let end = self.expect(TokenKind::RParen)?;
                Ok(Expr {
                    kind: ExprKind::Onehot(Box::new(arg)),
                    span: start.merge(end.span),
                    parenthesized: false,
                })
            }
            // unsigned(expr) — same-width reinterpret to UInt
            Some(TokenKind::KwUnsigned) => {
                let start = self.advance().span;
                self.expect(TokenKind::LParen)?;
                let arg = self.parse_expr()?;
                let end = self.expect(TokenKind::RParen)?;
                Ok(Expr {
                    kind: ExprKind::Unsigned(Box::new(arg)),
                    span: start.merge(end.span),
                    parenthesized: false,
                })
            }
            // Bit concatenation {a, b, c} or bit replication {N{expr}}
            Some(TokenKind::LBrace) => {
                let start = self.advance().span;
                // Check for replication: {N{expr}} — count/ident followed by LBrace
                let is_repeat = if let Some(
                    TokenKind::DecLiteral(_) | TokenKind::HexLiteral(_) | TokenKind::Ident(_),
                ) = self.peek_kind()
                {
                    // Look ahead: if token after the number/ident is '{', it's replication
                    self.pos + 1 < self.tokens.len()
                        && self.tokens[self.pos + 1].kind == TokenKind::LBrace
                } else {
                    false
                };
                if is_repeat {
                    let count = self.parse_expr()?;
                    self.expect(TokenKind::LBrace)?;
                    let value = self.parse_expr()?;
                    self.expect(TokenKind::RBrace)?;
                    let end = self.expect(TokenKind::RBrace)?;
                    Ok(Expr {
                        kind: ExprKind::Repeat(Box::new(count), Box::new(value)),
                        span: start.merge(end.span),
                        parenthesized: false,
                    })
                } else {
                    let mut parts = Vec::new();
                    while !self.check(TokenKind::RBrace) {
                        parts.push(self.parse_expr()?);
                        if !self.eat(TokenKind::Comma) {
                            break;
                        }
                    }
                    let end = self.expect(TokenKind::RBrace)?;
                    Ok(Expr {
                        kind: ExprKind::Concat(parts),
                        span: start.merge(end.span),
                        parenthesized: false,
                    })
                }
            }
            Some(TokenKind::Todo) => {
                let tok = self.advance();
                Ok(Expr {
                    kind: ExprKind::Todo,
                    span: tok.span,
                    parenthesized: false,
                })
            }
            Some(TokenKind::True) => {
                let tok = self.advance();
                Ok(Expr {
                    kind: ExprKind::Bool(true),
                    span: tok.span,
                    parenthesized: false,
                })
            }
            Some(TokenKind::False) => {
                let tok = self.advance();
                Ok(Expr {
                    kind: ExprKind::Bool(false),
                    span: tok.span,
                    parenthesized: false,
                })
            }
            Some(TokenKind::DecLiteral(_))
            | Some(TokenKind::HexLiteral(_))
            | Some(TokenKind::BinLiteral(_))
            | Some(TokenKind::SizedLiteral(_))
            | Some(TokenKind::FloatLiteral(_)) => self.parse_literal(),
            Some(TokenKind::Ident(_)) | Some(TokenKind::Counter) => {
                let ident = self.expect_ident()?;
                // Check for enum variant: Ident::Ident
                if self.check(TokenKind::ColonColon) {
                    self.advance();
                    let variant = self.expect_ident()?;
                    let span = ident.span.merge(variant.span);
                    Ok(Expr {
                        kind: ExprKind::EnumVariant(ident, variant),
                        span,
                        parenthesized: false,
                    })
                }
                // Check for struct literal: Ident { ... }
                else if self.check(TokenKind::LBrace) {
                    self.advance();
                    let mut fields = Vec::new();
                    while !self.check(TokenKind::RBrace) {
                        let fname = self.expect_ident()?;
                        self.expect(TokenKind::Colon)?;
                        let value = self.parse_expr()?;
                        fields.push(FieldInit { name: fname, value });
                        if !self.eat(TokenKind::Comma) {
                            break;
                        }
                    }
                    let end = self.expect(TokenKind::RBrace)?;
                    let span = ident.span.merge(end.span);
                    Ok(Expr {
                        kind: ExprKind::StructLiteral(ident, fields),
                        span,
                        parenthesized: false,
                    })
                } else if self.check(TokenKind::Lt)
                    && matches!(self.peek_real_kind_at(1), Some(TokenKind::Pipelined))
                {
                    // Pipelined-operator call: Name<pipelined, N>(arg, ...)
                    // (doc/proposal_pipelined_operators.md phase 2). Only
                    // triggers on the exact `< pipelined , <int> >` shape —
                    // any other `<` after an identifier falls through to
                    // ordinary comparison-operator / plain-call parsing
                    // below, so `a < b` and `fma(a,b,c)` are unaffected.
                    self.advance(); // consume `<`
                    self.expect(TokenKind::Pipelined)?;
                    self.expect(TokenKind::Comma)?;
                    // v1 restriction: depth must be a literal integer token
                    // written directly in the call, mirroring how
                    // `pipe_reg<T, N>` requires a literal depth today — not
                    // a const-param-resolvable expression.
                    let depth_span = self.peek_span();
                    let old_no_angle = self.no_angle;
                    self.no_angle = true;
                    let depth_expr = self.parse_expr()?;
                    self.no_angle = old_no_angle;
                    let stages: u32 = match &depth_expr.kind {
                        ExprKind::Literal(LitKind::Dec(n))
                        | ExprKind::Literal(LitKind::Hex(n))
                        | ExprKind::Literal(LitKind::Bin(n))
                        | ExprKind::Literal(LitKind::Sized(_, n)) => *n as u32,
                        _ => {
                            return Err(CompileError::general(
                                &format!(
                                    "`{}<pipelined, N>(...)` requires N to be a compile-time integer literal",
                                    ident.name
                                ),
                                depth_span,
                            ));
                        }
                    };
                    self.expect(TokenKind::Gt)?;
                    self.expect(TokenKind::LParen)?;
                    let mut call_args = Vec::new();
                    while !self.check(TokenKind::RParen) {
                        call_args.push(self.parse_expr()?);
                        if !self.eat(TokenKind::Comma) {
                            break;
                        }
                    }
                    let end = self.expect(TokenKind::RParen)?;
                    let span = ident.span.merge(end.span);
                    Ok(Expr {
                        kind: ExprKind::PipelinedCall(ident.name, call_args, stages),
                        span,
                        parenthesized: false,
                    })
                } else if ident.name == "scaled_quantize" && self.check(TokenKind::Lt) {
                    // `scaled_quantize<policy, rounding>(v)` — the block
                    // quantizer's optional policy/rounding selectors.
                    //
                    // Gated on the callee NAME rather than on a token shape:
                    // `<` after an identifier is otherwise a comparison, and
                    // `scaled_quantize` is a reserved builtin, so there is no
                    // expression this can steal. (`fma<pipelined, N>` gates on
                    // the `pipelined` keyword instead, which is the same
                    // narrowness by a different route.)
                    //
                    // The selectors ride along as trailing `Ident` args, the
                    // convention `MethodCall` already documents ("type_args
                    // encoded as exprs"), so no new ExprKind is needed.
                    self.advance(); // consume `<`
                                    // The output format is MANDATORY and comes first; the two
                                    // selectors are optional and default to the OCP §6.3
                                    // policy with RNE.
                    let fmt = self.parse_type_expr()?;
                    // Trailing selectors after the mandatory format. Two
                    // shapes: `, pipelined, N` (a latency-N staged datapath,
                    // arch#955 — default policy/rounding) or the ordinary
                    // `, policy, rounding` pair. Combining an explicit policy
                    // with `pipelined` is a later extension.
                    let mut stages: Option<u32> = None;
                    let (policy, rounding) = if self.check(TokenKind::Comma)
                        && self.peek_real_kind_at(1) == Some(TokenKind::Pipelined)
                    {
                        self.advance(); // `,`
                        self.advance(); // `pipelined`
                        self.expect(TokenKind::Comma)?;
                        let depth_span = self.peek_span();
                        let old_no_angle = self.no_angle;
                        self.no_angle = true;
                        let depth_expr = self.parse_expr()?;
                        self.no_angle = old_no_angle;
                        stages = Some(match &depth_expr.kind {
                            ExprKind::Literal(LitKind::Dec(n))
                            | ExprKind::Literal(LitKind::Hex(n))
                            | ExprKind::Literal(LitKind::Bin(n))
                            | ExprKind::Literal(LitKind::Sized(_, n)) => *n as u32,
                            _ => {
                                return Err(CompileError::general(
                                    "`scaled_quantize<Fmt, pipelined, N>(v)` requires N to be a                                      compile-time integer literal",
                                    depth_span,
                                ))
                            }
                        });
                        (None, RoundMode::Rne)
                    } else if self.eat(TokenKind::Comma) {
                        let p = self.expect_ident()?;
                        self.expect(TokenKind::Comma)?;
                        let r = self.expect_ident()?;
                        let policy = match p.name.as_str() {
                            "floor_pow2" => ScalePolicy::FloorPow2,
                            "ceil_pow2" => ScalePolicy::CeilPow2,
                            "exact" => ScalePolicy::Exact,
                            other => {
                                return Err(CompileError::general(
                                    &format!(
                                        "unknown scale policy `{other}` — expected `floor_pow2` \
                                         (OCP §6.3), `ceil_pow2` (NVIDIA) or `exact` \
                                         (`RNE(amax / elem_max)`, for a non-power-of-two scale \
                                         such as `UE4M3`)"
                                    ),
                                    p.span,
                                ))
                            }
                        };
                        let rounding = match r.name.as_str() {
                            "rne" => RoundMode::Rne,
                            "rtz" => RoundMode::Rtz,
                            "rna" => RoundMode::Rna,
                            other => {
                                return Err(CompileError::general(
                                    &format!(
                                        "unknown rounding mode `{other}` — expected `rne` (the \
                                         default), `rtz` or `rna`. `stochastic` is not \
                                         implemented: it needs an entropy source, which is a \
                                         datapath question rather than a rounding-mode one"
                                    ),
                                    r.span,
                                ))
                            }
                        };
                        (Some(policy), rounding)
                    } else {
                        // The policy default is scale-dependent and `fmt` may
                        // be an alias, so leave it unwritten for typecheck to
                        // settle rather than guessing `floor_pow2` here.
                        (None, RoundMode::Rne)
                    };
                    // `expect_angle_close`, not `expect(Gt)`: the format may
                    // be written inline (`scaled_quantize<ScaledVec<..>>(v)`),
                    // which the lexer munches into a single `>>`.
                    self.expect_angle_close()?;
                    self.expect(TokenKind::LParen)?;
                    let value = self.parse_expr()?;
                    let end = self.expect(TokenKind::RParen)?;
                    let span = ident.span.merge(end.span);
                    Ok(Expr {
                        kind: ExprKind::ScaledQuantize(
                            Box::new(value),
                            Box::new(fmt),
                            policy,
                            rounding,
                            stages,
                        ),
                        span,
                        parenthesized: false,
                    })
                } else if self.check(TokenKind::LParen) {
                    // Function call: Name(arg, ...)
                    self.advance(); // consume `(`
                    let mut call_args = Vec::new();
                    while !self.check(TokenKind::RParen) {
                        call_args.push(self.parse_expr()?);
                        if !self.eat(TokenKind::Comma) {
                            break;
                        }
                    }
                    let end = self.expect(TokenKind::RParen)?;
                    let span = ident.span.merge(end.span);
                    Ok(Expr {
                        kind: ExprKind::FunctionCall(ident.name, call_args),
                        span,
                        parenthesized: false,
                    })
                } else {
                    let span = ident.span;
                    Ok(Expr {
                        kind: ExprKind::Ident(ident.name),
                        span,
                        parenthesized: false,
                    })
                }
            }
            // match expression: match scrutinee  pat => expr, ... end match
            Some(TokenKind::Match) => {
                let start = self.advance().span; // consume `match`
                let scrutinee = self.parse_expr()?;
                let mut arms: Vec<ExprMatchArm> = Vec::new();
                while !self.check_end_match() {
                    let pattern = self.parse_pattern()?;
                    self.expect(TokenKind::FatArrow)?;
                    let value = self.parse_expr()?;
                    self.eat(TokenKind::Comma);
                    arms.push(ExprMatchArm { pattern, value });
                }
                self.expect(TokenKind::End)?;
                self.expect(TokenKind::Match)?;
                let end_span = self
                    .tokens
                    .get(self.pos.saturating_sub(1))
                    .map(|t| t.span)
                    .unwrap_or(start);
                Ok(Expr {
                    kind: ExprKind::ExprMatch(Box::new(scrutinee), arms),
                    span: start.merge(end_span),
                    parenthesized: false,
                })
            }
            Some(other) => Err(CompileError::unexpected_token(
                "expression",
                &other.to_string(),
                self.peek_span(),
            )),
            None => Err(CompileError::UnexpectedEof),
        }
    }

    fn parse_literal(&mut self) -> Result<Expr, CompileError> {
        let tok = self.advance();
        let kind = match &tok.kind {
            TokenKind::DecLiteral(s) => {
                let v = s
                    .replace('_', "")
                    .parse::<u64>()
                    .map_err(|_| CompileError::general("invalid decimal literal", tok.span))?;
                ExprKind::Literal(LitKind::Dec(v))
            }
            TokenKind::FloatLiteral(s) => {
                let v = s
                    .replace('_', "")
                    .parse::<f64>()
                    .map_err(|_| CompileError::general("invalid float literal", tok.span))?;
                ExprKind::Literal(LitKind::Float(v.to_bits()))
            }
            TokenKind::HexLiteral(s) => {
                let v = u64::from_str_radix(&s[2..].replace('_', ""), 16)
                    .map_err(|_| CompileError::general("invalid hex literal", tok.span))?;
                ExprKind::Literal(LitKind::Hex(v))
            }
            TokenKind::BinLiteral(s) => {
                let v = u64::from_str_radix(&s[2..].replace('_', ""), 2)
                    .map_err(|_| CompileError::general("invalid binary literal", tok.span))?;
                ExprKind::Literal(LitKind::Bin(v))
            }
            TokenKind::SizedLiteral(s) => {
                // format: WIDTH'BASE_CHAR VALUE
                // WIDTH may be a numeric literal or a param identifier
                let parts: Vec<&str> = s.splitn(2, '\'').collect();
                let base_char = parts[1].chars().next().unwrap();
                let digits = &parts[1][1..].replace('_', "");
                let value = match base_char {
                    'h' | 'H' => u64::from_str_radix(digits, 16),
                    'b' | 'B' => u64::from_str_radix(digits, 2),
                    'd' | 'D' => digits.parse::<u64>(),
                    _ => {
                        return Err(CompileError::general(
                            "invalid sized literal base",
                            tok.span,
                        ))
                    }
                }
                .map_err(|_| CompileError::general("invalid sized literal value", tok.span))?;

                // Try numeric width first; if that fails, treat as param identifier
                match parts[0].parse::<u32>() {
                    Ok(width) => ExprKind::Literal(LitKind::Sized(width, value)),
                    Err(_) => {
                        let width_str = parts[0];
                        if !width_str.is_empty()
                            && width_str.chars().all(|c| c.is_alphanumeric() || c == '_')
                        {
                            ExprKind::Literal(LitKind::ParamSized(width_str.to_string(), value))
                        } else {
                            return Err(CompileError::general(
                                "invalid sized literal width",
                                tok.span,
                            ));
                        }
                    }
                }
            }
            _ => unreachable!(),
        };
        Ok(Expr {
            kind,
            span: tok.span,
            parenthesized: false,
        })
    }

    fn peek_binop(&self) -> Option<BinOp> {
        match self.peek_kind()? {
            // Don't treat `+ :` or `- :` as binary ops — they are part-select separators
            TokenKind::Plus if self.peek_kind_at(self.pos + 1) == Some(TokenKind::Colon) => None,
            TokenKind::Minus if self.peek_kind_at(self.pos + 1) == Some(TokenKind::Colon) => None,
            TokenKind::Plus if self.peek_kind_at(self.pos + 1) == Some(TokenKind::Percent) => {
                Some(BinOp::AddWrap)
            }
            TokenKind::Minus if self.peek_kind_at(self.pos + 1) == Some(TokenKind::Percent) => {
                Some(BinOp::SubWrap)
            }
            TokenKind::Star if self.peek_kind_at(self.pos + 1) == Some(TokenKind::Percent) => {
                Some(BinOp::MulWrap)
            }
            TokenKind::Plus => Some(BinOp::Add),
            TokenKind::Minus => Some(BinOp::Sub),
            TokenKind::Star => Some(BinOp::Mul),
            TokenKind::Slash => Some(BinOp::Div),
            TokenKind::Percent => Some(BinOp::Mod),
            TokenKind::EqEq => Some(BinOp::Eq),
            TokenKind::BangEq => Some(BinOp::Neq),
            TokenKind::Lt if !self.no_angle => Some(BinOp::Lt),
            TokenKind::LtEq if !self.no_lteq => Some(BinOp::Lte),
            TokenKind::Gt if !self.no_angle => Some(BinOp::Gt),
            TokenKind::GtEq if !self.no_angle => Some(BinOp::Gte),
            TokenKind::And => Some(BinOp::And),
            TokenKind::Or => Some(BinOp::Or),
            TokenKind::Implies => Some(BinOp::Implies),
            TokenKind::PipeImplies => Some(BinOp::Implies),
            TokenKind::PipeImpliesNext => Some(BinOp::ImpliesNext),
            TokenKind::Amp => Some(BinOp::BitAnd),
            TokenKind::Pipe => Some(BinOp::BitOr),
            TokenKind::Caret => Some(BinOp::BitXor),
            TokenKind::Shl => Some(BinOp::Shl),
            TokenKind::Shr => Some(BinOp::Shr),
            _ => None,
        }
    }

    // ── FSM ───────────────────────────────────────────────────────────────────

    fn parse_fsm(&mut self) -> Result<FsmDecl, CompileError> {
        let start = self.expect(TokenKind::Fsm)?.span;
        let name = self.expect_ident()?;
        let inner_doc = self.consume_inner_doc();
        self.seq_default = None;

        let mut params = Vec::new();
        let mut ports = Vec::new();
        let mut regs = Vec::new();
        let mut lets = Vec::new();
        let mut wires = Vec::new();
        let mut state_names: Vec<Ident> = Vec::new();
        let mut default_state: Option<Ident> = None;
        let mut default_comb: Vec<Stmt> = Vec::new();
        let mut default_seq: Vec<Stmt> = Vec::new();
        let mut states: Vec<StateBody> = Vec::new();
        let mut asserts: Vec<AssertDecl> = Vec::new();

        while !self.check_end_fsm() {
            match self.peek_kind() {
                _ if self.check_param() => params.push(self.parse_param_decl()?),
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Reg) => regs.push(self.parse_reg_decl()?),
                Some(TokenKind::Wire) => wires.push(self.parse_wire_decl()?),
                Some(TokenKind::Let) => lets.push(self.parse_let_binding()?),
                // `state [A, B, C]` — flat declaration list
                _ if self.check_contextual("state")
                    && self.pos + 1 < self.tokens.len()
                    && self.tokens[self.pos + 1].kind == TokenKind::LBracket =>
                {
                    self.advance(); // consume `state`
                    self.expect(TokenKind::LBracket)?;
                    loop {
                        state_names.push(self.expect_ident()?);
                        if !self.eat(TokenKind::Comma) {
                            break;
                        }
                        // allow trailing comma before `]`
                        if self.check(TokenKind::RBracket) {
                            break;
                        }
                    }
                    self.expect(TokenKind::RBracket)?;
                }
                Some(TokenKind::Default) => {
                    // Peek ahead: `default seq on ...;` sets the seq clock default.
                    // Only treat it as the one-liner form if `seq` is on the same line
                    // (no newline between `default` and `seq`), so that a `default` block
                    // whose first body line is `seq ...` is not misidentified.
                    let default_span = self.tokens[self.pos].span;
                    let next_is_seq_same_line = self.pos + 1 < self.tokens.len()
                        && self.tokens[self.pos + 1].kind == TokenKind::Seq
                        && !self.has_newline_between(
                            default_span.end,
                            self.tokens[self.pos + 1].span.start,
                        );
                    if next_is_seq_same_line {
                        self.parse_seq_default_decl()?;
                        continue;
                    }
                    self.advance(); // consume `default`
                    if self.check_contextual("state") {
                        // `default state Name;`
                        self.advance();
                        let ds = self.expect_ident()?;
                        self.expect(TokenKind::Semi)?;
                        default_state = Some(ds);
                    } else {
                        // `default ... end default` block
                        while !(self.check(TokenKind::End)
                            && self.pos + 1 < self.tokens.len()
                            && self.tokens[self.pos + 1].kind == TokenKind::Default)
                        {
                            match self.peek_kind() {
                                Some(TokenKind::Comb) => {
                                    let cb = self.parse_comb_block()?;
                                    default_comb.extend(cb.stmts);
                                }
                                Some(TokenKind::Seq) => {
                                    let rb = self.parse_always_block()?;
                                    default_seq.extend(rb.stmts);
                                }
                                Some(other) => {
                                    return Err(CompileError::unexpected_token(
                                        "comb or seq inside default block",
                                        &other.to_string(),
                                        self.peek_span(),
                                    ));
                                }
                                None => return Err(CompileError::UnexpectedEof),
                            }
                        }
                        self.expect(TokenKind::End)?;
                        self.expect(TokenKind::Default)?;
                    }
                }
                // `state Name ... end state Name` — state body
                _ if self.check_contextual("state") => {
                    states.push(self.parse_state_body()?);
                }
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    asserts.push(self.parse_assert_decl()?);
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "param, port, reg, let, state, default, assert, or cover",
                        &other.to_string(),
                        self.peek_span(),
                    ));
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Fsm)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        // `default state Name;` is required for real `fsm` declarations
        // but NOT for `.archi` interface stubs (which have no body). The
        // parser accepts a missing default_state here and lets the
        // post-parse tagger decide whether this turned out to be an
        // interface stub. The "real fsm needs default_state" rule moved
        // into resolve.rs (see `Item::Fsm` arm: emits the diagnostic
        // when `!common.is_interface && default_state.is_none()`).

        Ok(FsmDecl {
            common: ConstructCommon {
                name,
                params,
                ports,
                asserts,
                span: start.merge(closing.span),
                doc: None,
                inner_doc,
                is_interface: false,
            },
            regs,
            lets,
            wires,
            state_names,
            default_state,
            default_comb,
            default_seq,
            states,
        })
    }

    fn check_end_fsm(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Fsm
    }

    fn parse_state_body(&mut self) -> Result<StateBody, CompileError> {
        let start = self.expect_contextual("state")?.span;
        let name = self.expect_ident()?;

        let mut comb_stmts = Vec::new();
        let mut seq_stmts = Vec::new();
        let mut transitions = Vec::new();

        while !self.check_end_state() {
            match self.peek_kind() {
                Some(TokenKind::Comb) => {
                    let cb = self.parse_comb_block()?;
                    comb_stmts.extend(cb.stmts);
                }
                Some(TokenKind::Seq) => {
                    let rb = self.parse_always_block()?;
                    seq_stmts.extend(rb.stmts);
                }
                Some(TokenKind::RArrow) => {
                    transitions.push(self.parse_transition()?);
                }
                Some(TokenKind::Let) => {
                    // `let x = expr;` inside state — shorthand for comb assignment
                    let l = self.parse_let_binding()?;
                    comb_stmts.push(Stmt::Assign(crate::ast::CombAssign {
                        target: Expr {
                            kind: ExprKind::Ident(l.name.name.clone()),
                            span: l.name.span,
                            parenthesized: false,
                        },
                        value: l.value,
                        span: l.span,
                    }));
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "comb, seq, let, or ->",
                        &other.to_string(),
                        self.peek_span(),
                    ));
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect_contextual("state")?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        Ok(StateBody {
            span: start.merge(closing.span),
            name,
            comb_stmts,
            seq_stmts,
            transitions,
        })
    }

    fn check_end_state(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && matches!(&self.tokens[self.pos + 1].kind, TokenKind::Ident(s) if s == "state")
    }

    fn parse_transition(&mut self) -> Result<Transition, CompileError> {
        let start = self.expect(TokenKind::RArrow)?.span;
        let target = self.expect_ident()?;
        // `when <cond>` is optional — omitting it means unconditional (always true)
        let condition = if self.eat(TokenKind::When) {
            self.parse_expr()?
        } else {
            Expr {
                kind: ExprKind::Bool(true),
                span: target.span,
                parenthesized: false,
            }
        };
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(Transition {
            target,
            condition,
            span: start.merge(end_span),
        })
    }

    // ── Pipeline ──────────────────────────────────────────────────────────────

    fn parse_pipeline(&mut self) -> Result<PipelineDecl, CompileError> {
        let start = self.expect(TokenKind::Pipeline)?.span;
        let name = self.expect_ident()?;

        let inner_doc = self.consume_inner_doc();
        let mut params = Vec::new();
        let mut ports = Vec::new();
        let mut stages = Vec::new();
        let mut stall_conds = Vec::new();
        let mut flush_directives = Vec::new();
        let mut forward_directives = Vec::new();
        let mut asserts: Vec<AssertDecl> = Vec::new();

        while !self.check_end_pipeline() {
            match self.peek_kind() {
                _ if self.check_param() => params.push(self.parse_param_decl()?),
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Stage) => stages.push(self.parse_stage_decl()?),
                Some(TokenKind::Stall) => stall_conds.push(self.parse_stall_decl()?),
                Some(TokenKind::Flush) => flush_directives.push(self.parse_flush_decl()?),
                Some(TokenKind::Forward) => forward_directives.push(self.parse_forward_decl()?),
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    asserts.push(self.parse_assert_decl()?);
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "param, port, stage, stall, flush, forward, assert, or cover",
                        &other.to_string(),
                        self.peek_span(),
                    ));
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Pipeline)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        Ok(PipelineDecl {
            common: ConstructCommon {
                name,
                params,
                ports,
                asserts,
                span: start.merge(closing.span),
                doc: None,
                inner_doc,
                is_interface: false,
            },
            stages,
            stall_conds,
            flush_directives,
            forward_directives,
        })
    }

    fn parse_stage_decl(&mut self) -> Result<StageDecl, CompileError> {
        let start = self.expect(TokenKind::Stage)?.span;
        let name = self.expect_ident()?;
        self.reg_defaults = None; // reset per-stage

        // Optional per-stage stall condition: `stage Fetch stall when <expr>`
        let stall_cond = if self.eat(TokenKind::Stall) {
            self.expect(TokenKind::When)?;
            Some(self.parse_expr()?)
        } else {
            None
        };

        let mut body = Vec::new();

        // Handle todo! stage body
        if self.check(TokenKind::Todo) {
            self.advance(); // consume todo!
                            // fall through to end stage
        } else {
            while !self.check_end_stage() {
                match self.peek_kind() {
                    Some(TokenKind::Reg) => {
                        if self.peek_default_at(1) {
                            self.parse_reg_default_decl()?;
                        } else {
                            body.push(ModuleBodyItem::RegDecl(self.parse_reg_decl()?));
                        }
                    }
                    Some(TokenKind::Seq) => {
                        body.push(ModuleBodyItem::RegBlock(self.parse_always_block()?));
                    }
                    Some(TokenKind::Comb) => {
                        body.push(ModuleBodyItem::CombBlock(self.parse_comb_block()?));
                    }
                    Some(TokenKind::Let) => {
                        body.push(ModuleBodyItem::LetBinding(self.parse_let_binding()?));
                    }
                    Some(TokenKind::Inst) => {
                        body.push(ModuleBodyItem::Inst(self.parse_inst()?));
                    }
                    Some(TokenKind::PipeReg) => {
                        body.push(ModuleBodyItem::PipeRegDecl(self.parse_pipe_reg_decl()?));
                    }
                    Some(other) => {
                        return Err(CompileError::unexpected_token(
                            "reg, always, comb, let, inst, pipe_reg, or end stage",
                            &other.to_string(),
                            self.peek_span(),
                        ));
                    }
                    None => return Err(CompileError::UnexpectedEof),
                }
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Stage)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        Ok(StageDecl {
            span: start.merge(closing.span),
            name,
            stall_cond,
            body,
        })
    }

    fn parse_stall_decl(&mut self) -> Result<StallDecl, CompileError> {
        let start = self.expect(TokenKind::Stall)?.span;
        self.expect(TokenKind::When)?;
        let condition = self.parse_expr()?;
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(StallDecl {
            condition,
            span: start.merge(end_span),
        })
    }

    fn parse_flush_decl(&mut self) -> Result<FlushDecl, CompileError> {
        let start = self.expect(TokenKind::Flush)?.span;
        let target_stage = self.expect_ident()?;
        self.expect(TokenKind::When)?;
        let condition = self.parse_expr()?;
        // Optional `clear` modifier: also reset stage data registers,
        // not just `valid_r`. Useful for security / speculation
        // scenarios where stale data in flushed regs is a hazard.
        let clear = self.eat_contextual("clear");
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(FlushDecl {
            target_stage,
            condition,
            clear,
            span: start.merge(end_span),
        })
    }

    fn parse_forward_decl(&mut self) -> Result<ForwardDecl, CompileError> {
        let start = self.expect(TokenKind::Forward)?.span;
        let dest = self.parse_expr()?;
        self.expect(TokenKind::From)?;
        let source = self.parse_expr()?;
        self.expect(TokenKind::When)?;
        let condition = self.parse_expr()?;
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(ForwardDecl {
            dest,
            source,
            condition,
            span: start.merge(end_span),
        })
    }

    fn check_end_pipeline(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Pipeline
    }

    fn check_end_stage(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Stage
    }

    // ── FIFO ──────────────────────────────────────────────────────────────────

    fn parse_fifo(&mut self) -> Result<FifoDecl, CompileError> {
        let start = self.expect(TokenKind::Fifo)?.span;
        let name = self.expect_ident()?;

        let inner_doc = self.consume_inner_doc();
        let mut kind: Option<FifoKind> = None;
        let mut latency: u32 = 0;
        let mut params = Vec::new();
        let mut ports = Vec::new();
        let mut asserts: Vec<AssertDecl> = Vec::new();

        while !self.check_end_fifo() {
            match self.peek_kind() {
                Some(TokenKind::Kind) => {
                    self.advance();
                    let val = self.expect_ident()?;
                    self.expect(TokenKind::Semi)?;
                    kind = Some(match val.name.as_str() {
                        "fifo" => FifoKind::Fifo,
                        "lifo" => FifoKind::Lifo,
                        other => {
                            return Err(CompileError::general(
                                &format!("unknown fifo kind `{other}`; expected fifo or lifo"),
                                val.span,
                            ))
                        }
                    });
                }
                Some(TokenKind::Latency) => {
                    self.advance();
                    let lit_span = self.peek_span();
                    latency = match self.peek_kind() {
                        Some(TokenKind::DecLiteral(s)) => {
                            let value = s.parse::<u32>().map_err(|_| {
                                CompileError::general("expected integer after `latency`", lit_span)
                            })?;
                            self.advance();
                            value
                        }
                        _ => {
                            return Err(CompileError::general(
                                "expected integer after `latency`",
                                lit_span,
                            ))
                        }
                    };
                    self.expect(TokenKind::Semi)?;
                }
                _ if self.check_param() => params.push(self.parse_param_decl()?),
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    asserts.push(self.parse_assert_decl()?);
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "kind, latency, param, port, assert, or cover",
                        &other.to_string(),
                        self.peek_span(),
                    ));
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Fifo)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        Ok(FifoDecl {
            common: ConstructCommon {
                name,
                params,
                ports,
                asserts,
                span: start.merge(closing.span),
                doc: None,
                inner_doc,
                is_interface: false,
            },
            kind: kind.unwrap_or(FifoKind::Fifo),
            latency,
        })
    }

    fn check_end_fifo(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Fifo
    }

    // ── Synchronizer ─────────────────────────────────────────────────────────

    fn parse_synchronizer(&mut self) -> Result<SynchronizerDecl, CompileError> {
        let start = self.expect(TokenKind::Synchronizer)?.span;
        let name = self.expect_ident()?;

        let inner_doc = self.consume_inner_doc();
        let mut params = Vec::new();
        let mut ports = Vec::new();
        let mut kind = None;

        while !self.check_end_synchronizer() {
            match self.peek_kind() {
                _ if self.check_param() => params.push(self.parse_param_decl()?),
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Kind) => {
                    self.advance();
                    // `handshake` is also lexed as its own keyword token
                    // (used in legacy bus handshake-channel blocks), so
                    // accept either an Ident or that specific keyword here.
                    let (kind_name, kind_span) = if self.check(TokenKind::Handshake) {
                        let tok = self.advance();
                        ("handshake".to_string(), tok.span)
                    } else {
                        let val = self.expect_ident()?;
                        (val.name, val.span)
                    };
                    self.expect(TokenKind::Semi)?;
                    kind = Some(match kind_name.as_str() {
                        "ff" => SyncKind::Ff,
                        "gray" => SyncKind::Gray,
                        "handshake" => SyncKind::Handshake,
                        "reset" => SyncKind::Reset,
                        "pulse" => SyncKind::Pulse,
                        other => return Err(CompileError::general(
                            &format!("unknown synchronizer kind `{other}`; expected ff, gray, handshake, reset, or pulse"),
                            kind_span,
                        )),
                    });
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "kind, param, or port",
                        &other.to_string(),
                        self.peek_span(),
                    ));
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Synchronizer)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        Ok(SynchronizerDecl {
            span: start.merge(closing.span),
            name,
            kind: kind.unwrap_or(SyncKind::Ff),
            params,
            ports,
            doc: None,
            inner_doc,
        })
    }

    fn check_end_synchronizer(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Synchronizer
    }

    // ── Clock Gate ────────────────────────────────────────────────────────────

    fn parse_clkgate(&mut self) -> Result<ClkGateDecl, CompileError> {
        let start = self.expect(TokenKind::Clkgate)?.span;
        let name = self.expect_ident()?;

        let inner_doc = self.consume_inner_doc();
        let mut params = Vec::new();
        let mut ports = Vec::new();
        let mut kind = None;

        while !self.check_end_clkgate() {
            match self.peek_kind() {
                _ if self.check_param() => params.push(self.parse_param_decl()?),
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Kind) => {
                    self.advance();
                    // 'and' and 'latch' are both keyword tokens, handle both specially
                    let span = self.peek_span();
                    let kind_val = match self.peek_kind() {
                        Some(TokenKind::And) => {
                            self.advance();
                            "and"
                        }
                        Some(TokenKind::Latch) => {
                            self.advance();
                            "latch"
                        }
                        Some(TokenKind::Ident(_)) => {
                            let val = self.expect_ident()?;
                            match val.name.as_str() {
                                "latch" => "latch",
                                other => {
                                    return Err(CompileError::general(
                                        &format!(
                                            "unknown clkgate kind `{other}`; expected latch or and"
                                        ),
                                        val.span,
                                    ))
                                }
                            }
                        }
                        _ => {
                            return Err(CompileError::unexpected_token(
                                "latch or and",
                                &format!("{:?}", self.peek_kind()),
                                span,
                            ))
                        }
                    };
                    self.expect(TokenKind::Semi)?;
                    kind = Some(match kind_val {
                        "latch" => ClkGateKind::Latch,
                        "and" => ClkGateKind::And,
                        _ => unreachable!(),
                    });
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "kind, param, or port",
                        &other.to_string(),
                        self.peek_span(),
                    ));
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Clkgate)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        Ok(ClkGateDecl {
            span: start.merge(closing.span),
            name,
            kind: kind.unwrap_or(ClkGateKind::Latch),
            params,
            ports,
            doc: None,
            inner_doc,
        })
    }

    fn check_end_clkgate(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Clkgate
    }

    // ── RAM ───────────────────────────────────────────────────────────────────

    fn parse_ram(&mut self) -> Result<RamDecl, CompileError> {
        let start = self.expect(TokenKind::Ram)?.span;
        let name = self.expect_ident()?;

        let inner_doc = self.consume_inner_doc();
        let mut params = Vec::new();
        let mut ports = Vec::new();
        let mut kind: Option<RamKind> = None;
        let mut latency: Option<u32> = None;
        let mut write_mode: Option<RamWriteMode> = None;
        let mut collision: Option<RamCollision> = None;
        let mut store_vars = Vec::new();
        let mut port_groups = Vec::new();
        let mut init: Option<RamInit> = None;
        let mut asserts: Vec<AssertDecl> = Vec::new();

        // Phase 1: attributes (kind, read, write, collision, init)
        while !self.check_end_ram() {
            if self.check(TokenKind::Param)
                || self.check(TokenKind::Port)
                || self.check(TokenKind::Store)
                || self.check(TokenKind::Assert)
                || self.check(TokenKind::Cover)
            {
                break;
            }
            if self.check(TokenKind::Init) {
                init = Some(self.parse_ram_init()?);
            } else if self.check(TokenKind::Kind) {
                self.advance();
                let val = self.expect_ident()?;
                self.expect(TokenKind::Semi)?;
                kind = Some(match val.name.as_str() {
                    "single" => RamKind::Single,
                    "simple_dual" => RamKind::SimpleDual,
                    "true_dual" => RamKind::TrueDual,
                    "rom" => RamKind::Rom,
                    other => return Err(CompileError::general(
                        &format!("unknown ram kind `{other}`; expected single, simple_dual, true_dual, or rom"),
                        val.span,
                    )),
                });
            } else if self.check(TokenKind::Latency) {
                self.advance();
                let lit_span = self.peek_span();
                let val = match self.peek_kind() {
                    Some(TokenKind::DecLiteral(s)) => {
                        let v = s.parse::<u32>().map_err(|_| {
                            CompileError::general("expected integer after `latency`", lit_span)
                        })?;
                        self.advance();
                        v
                    }
                    _ => {
                        return Err(CompileError::general(
                            "expected integer after `latency`",
                            lit_span,
                        ))
                    }
                };
                self.expect(TokenKind::Semi)?;
                latency = Some(val);
            } else if self.check_ident("write") {
                self.advance();
                self.expect(TokenKind::Colon)?;
                let val = self.expect_ident()?;
                self.expect(TokenKind::Semi)?;
                write_mode = Some(match val.name.as_str() {
                    "first" => RamWriteMode::WriteFirst,
                    "read_first" => RamWriteMode::ReadFirst,
                    "no_change" => RamWriteMode::NoChange,
                    other => return Err(CompileError::general(
                        &format!("unknown write mode `{other}`; expected first, read_first, or no_change"),
                        val.span,
                    )),
                });
            } else if self.check_ident("collision") {
                self.advance();
                self.expect(TokenKind::Colon)?;
                let val = self.expect_ident()?;
                self.expect(TokenKind::Semi)?;
                collision = Some(match val.name.as_str() {
                    "port_a_wins" => RamCollision::PortAWins,
                    "port_b_wins" => RamCollision::PortBWins,
                    "undefined" => RamCollision::Undefined,
                    other => {
                        return Err(CompileError::general(
                            &format!("unknown collision policy `{other}`"),
                            val.span,
                        ))
                    }
                });
            } else {
                return Err(CompileError::unexpected_token(
                    "kind, latency, write, collision, or init",
                    &self
                        .peek_kind()
                        .map(|k| k.to_string())
                        .unwrap_or("EOF".into()),
                    self.peek_span(),
                ));
            }
        }

        // Phase 2: params (including `local param`)
        while !self.check_end_ram() && self.check_param() {
            params.push(self.parse_param_decl()?);
        }

        // Phase 3: ports, store, port groups, assert/cover
        while !self.check_end_ram() {
            match self.peek_kind() {
                Some(TokenKind::Port) => {
                    ports.push(self.parse_port_decl()?);
                }
                Some(TokenKind::Ports) => {
                    port_groups.push(self.parse_ram_port_group()?);
                }
                Some(TokenKind::Store) => {
                    store_vars = self.parse_store_block()?;
                }
                Some(TokenKind::Init) => {
                    init = Some(self.parse_ram_init()?);
                }
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    asserts.push(self.parse_assert_decl()?);
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "port, store, init, assert, or cover",
                        &other.to_string(),
                        self.peek_span(),
                    ))
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        let k = kind.ok_or_else(|| {
            CompileError::general("ram is missing required `kind` directive", name.span)
        })?;
        let lat = latency.ok_or_else(|| {
            CompileError::general("ram is missing required `latency` directive", name.span)
        })?;

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Ram)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        Ok(RamDecl {
            common: ConstructCommon {
                name,
                params,
                ports,
                asserts,
                span: start.merge(closing.span),
                doc: None,
                inner_doc,
                is_interface: false,
            },
            kind: k,
            latency: lat,
            write_mode,
            collision,
            store_vars,
            port_groups,
            init,
        })
    }

    fn parse_store_block(&mut self) -> Result<Vec<RamStoreVar>, CompileError> {
        self.expect(TokenKind::Store)?;
        let mut vars = Vec::new();
        while !self.check_end_store() {
            let name = self.expect_ident()?;
            let start = name.span;
            self.expect(TokenKind::Colon)?;
            let ty = self.parse_type_expr()?;
            self.expect(TokenKind::Semi)?;
            let end_span = self
                .tokens
                .get(self.pos.saturating_sub(1))
                .map(|t| t.span)
                .unwrap_or(start);
            vars.push(RamStoreVar {
                name,
                ty,
                span: start.merge(end_span),
            });
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Store)?;
        Ok(vars)
    }

    fn check_end_store(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Store
    }

    fn parse_ram_port_group(&mut self) -> Result<RamPortGroup, CompileError> {
        let start = self.expect(TokenKind::Ports)?.span;
        let name = self.expect_ident()?;
        let mut signals = Vec::new();
        while !self.check_end_port_group() {
            signals.push(self.parse_inner_signal()?);
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Ports)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }
        Ok(RamPortGroup {
            span: start.merge(closing.span),
            name,
            signals,
        })
    }

    fn check_end_port_group(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Ports
    }

    /// Parse a signal declaration inside a port group: `name: in|out TypeExpr;`
    fn parse_inner_signal(&mut self) -> Result<PortDecl, CompileError> {
        let name = self.expect_ident()?;
        let start = name.span;
        self.expect(TokenKind::Colon)?;
        let direction = if self.eat_contextual("in") {
            Direction::In
        } else if self.eat_contextual("out") {
            Direction::Out
        } else {
            return Err(CompileError::unexpected_token(
                "in or out",
                &self
                    .peek_kind()
                    .map(|k| k.to_string())
                    .unwrap_or("EOF".into()),
                self.peek_span(),
            ));
        };
        let ty = self.parse_type_expr()?;
        self.expect(TokenKind::Semi)?;
        let end_span = self
            .tokens
            .get(self.pos.saturating_sub(1))
            .map(|t| t.span)
            .unwrap_or(start);
        Ok(PortDecl {
            name,
            direction,
            ty,
            default: None,
            reg_info: None,
            bus_info: None,
            shared: None,
            unpacked: false,
            unpacked_ascending: false,
            split: false,
            comb_deps: None,
            span: start.merge(end_span),
        })
    }

    fn parse_ram_init(&mut self) -> Result<RamInit, CompileError> {
        self.expect(TokenKind::Init)?;
        self.expect(TokenKind::Colon)?;
        match self.peek_kind() {
            Some(TokenKind::None) => {
                self.advance();
                self.expect(TokenKind::Semi)?;
                Ok(RamInit::None)
            }
            Some(TokenKind::Ident(ref s)) => {
                let s = s.clone();
                match s.as_str() {
                    "zero" => { self.advance(); self.expect(TokenKind::Semi)?; Ok(RamInit::Zero) }
                    "none" => { self.advance(); self.expect(TokenKind::Semi)?; Ok(RamInit::None) }
                    "file" => {
                        self.advance();
                        self.expect(TokenKind::LParen)?;
                        let path = match self.peek_kind() {
                            Some(TokenKind::StringLit(s)) => { let s = s.clone(); self.advance(); s }
                            _ => {
                                // Fallback: scan tokens until , or ) for unquoted paths
                                let mut p = String::new();
                                while !self.check(TokenKind::Comma) && !self.check(TokenKind::RParen) && !self.at_end() {
                                    let tok = self.advance();
                                    p.push_str(&tok.kind.to_string());
                                }
                                p
                            }
                        };
                        let format = if self.check(TokenKind::Comma) {
                            self.advance();
                            let fmt_id = self.expect_ident()?;
                            match fmt_id.name.as_str() {
                                "hex" => FileFormat::Hex,
                                "bin" => FileFormat::Bin,
                                other => return Err(CompileError::general(
                                    &format!("unknown file format `{other}`; expected hex or bin"),
                                    fmt_id.span,
                                )),
                            }
                        } else {
                            FileFormat::Hex // default
                        };
                        self.expect(TokenKind::RParen)?;
                        self.expect(TokenKind::Semi)?;
                        Ok(RamInit::File(path, format))
                    }
                    "value" => {
                        self.advance();
                        let expr = self.parse_expr()?;
                        self.expect(TokenKind::Semi)?;
                        Ok(RamInit::Value(expr))
                    }
                    other => Err(CompileError::general(
                        &format!("unknown init mode `{other}`; expected zero, none, file, value, or [...]"),
                        self.peek_span(),
                    )),
                }
            }
            Some(TokenKind::LBracket) => {
                self.advance();
                let mut values = Vec::new();
                while !self.check(TokenKind::RBracket) && !self.at_end() {
                    let expr = self.parse_expr()?;
                    let val = match &expr.kind {
                        ExprKind::Literal(LitKind::Dec(v)) => *v,
                        ExprKind::Literal(LitKind::Hex(v)) => *v,
                        ExprKind::Literal(LitKind::Bin(v)) => *v,
                        ExprKind::Literal(LitKind::Sized(_, v)) => *v,
                        _ => {
                            return Err(CompileError::general(
                                "init array elements must be integer literals",
                                expr.span,
                            ))
                        }
                    };
                    values.push(val);
                    if self.check(TokenKind::Comma) {
                        self.advance();
                    }
                }
                self.expect(TokenKind::RBracket)?;
                self.expect(TokenKind::Semi)?;
                Ok(RamInit::Array(values))
            }
            Some(other) => Err(CompileError::unexpected_token(
                "zero, none, file, value, or [...]",
                &other.to_string(),
                self.peek_span(),
            )),
            None => Err(CompileError::UnexpectedEof),
        }
    }

    fn check_end_ram(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Ram
    }

    // ── Counter ───────────────────────────────────────────────────────────────

    fn parse_cam(&mut self) -> Result<CamDecl, CompileError> {
        let start = self.expect(TokenKind::Cam)?.span;
        let name = self.expect_ident()?;

        let inner_doc = self.consume_inner_doc();
        let mut params: Vec<ParamDecl> = Vec::new();
        let mut ports: Vec<PortDecl> = Vec::new();
        let mut asserts: Vec<AssertDecl> = Vec::new();

        // params first, then ports / assert / cover. Same shape as counter
        // but no kind/direction/init attributes.
        while !self.check_end_of(TokenKind::Cam) && self.check(TokenKind::Param) {
            params.push(self.parse_param_decl()?);
        }
        while !self.check_end_of(TokenKind::Cam) {
            match self.peek_kind() {
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    asserts.push(self.parse_assert_decl()?);
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "port, assert, or cover",
                        &other.to_string(),
                        self.peek_span(),
                    ))
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Cam)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }
        let end = closing.span;

        Ok(CamDecl {
            common: ConstructCommon {
                name,
                params,
                ports,
                asserts,
                span: Span {
                    start: start.start,
                    end: end.end,
                },
                doc: None,
                inner_doc,
                is_interface: false,
            },
        })
    }

    fn parse_counter(&mut self) -> Result<CounterDecl, CompileError> {
        let start = self.expect(TokenKind::Counter)?.span;
        let name = self.expect_ident()?;

        let inner_doc = self.consume_inner_doc();
        let mut params = Vec::new();
        let mut ports = Vec::new();
        let mut mode: Option<CounterMode> = None;
        let mut direction: Option<CounterDirection> = None;
        let mut init: Option<Expr> = None;

        // Phase 1: attributes (kind, direction, init) — must come first
        while !self.check_end_of(TokenKind::Counter) {
            if self.check(TokenKind::Param)
                || self.check(TokenKind::Port)
                || self.check(TokenKind::Assert)
                || self.check(TokenKind::Cover)
            {
                break;
            }
            if self.check(TokenKind::Init) {
                self.advance();
                self.expect(TokenKind::Colon)?;
                init = Some(self.parse_expr()?);
                self.expect(TokenKind::Semi)?;
            } else if self.check(TokenKind::Kind) {
                self.advance();
                let val = self.expect_ident()?;
                self.expect(TokenKind::Semi)?;
                mode = Some(match val.name.as_str() {
                    "wrap"     => CounterMode::Wrap,
                    "saturate" => CounterMode::Saturate,
                    "gray"     => CounterMode::Gray,
                    "one_hot"  => CounterMode::OneHot,
                    "johnson"  => CounterMode::Johnson,
                    other => return Err(CompileError::general(
                        &format!("unknown counter kind `{other}`; expected wrap, saturate, gray, one_hot, or johnson"),
                        val.span,
                    )),
                });
            } else if self.check_ident("direction") {
                self.advance();
                self.expect(TokenKind::Colon)?;
                let val = self.expect_ident()?;
                self.expect(TokenKind::Semi)?;
                direction = Some(match val.name.as_str() {
                    "up" => CounterDirection::Up,
                    "down" => CounterDirection::Down,
                    "up_down" => CounterDirection::UpDown,
                    other => {
                        return Err(CompileError::general(
                            &format!("unknown counter direction `{other}`"),
                            val.span,
                        ))
                    }
                });
            } else {
                return Err(CompileError::unexpected_token(
                    "kind, direction, or init",
                    &self
                        .peek_kind()
                        .map(|k| k.to_string())
                        .unwrap_or("EOF".into()),
                    self.peek_span(),
                ));
            }
        }

        // Phase 2: params (including `local param`)
        while !self.check_end_of(TokenKind::Counter) && self.check_param() {
            params.push(self.parse_param_decl()?);
        }

        // Phase 3: ports (and assert/cover)
        let mut asserts: Vec<AssertDecl> = Vec::new();
        while !self.check_end_of(TokenKind::Counter) {
            match self.peek_kind() {
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    asserts.push(self.parse_assert_decl()?);
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "port, assert, or cover",
                        &other.to_string(),
                        self.peek_span(),
                    ))
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Counter)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        let mode = mode.unwrap_or(CounterMode::Wrap);
        let direction = direction.unwrap_or(CounterDirection::Up);
        Ok(CounterDecl {
            common: ConstructCommon {
                name,
                params,
                ports,
                asserts,
                span: start.merge(closing.span),
                doc: None,
                inner_doc,
                is_interface: false,
            },
            mode,
            direction,
            init,
        })
    }

    fn check_end_of(&self, kw: TokenKind) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == kw
    }

    // ── Arbiter ───────────────────────────────────────────────────────────────

    fn parse_arbiter(&mut self) -> Result<ArbiterDecl, CompileError> {
        let start = self.expect(TokenKind::Arbiter)?.span;
        let name = self.expect_ident()?;

        let inner_doc = self.consume_inner_doc();
        let mut params = Vec::new();
        let mut ports = Vec::new();
        let mut port_arrays = Vec::new();
        let mut handshakes: Vec<HandshakeMeta> = Vec::new();
        let mut policy: Option<ArbiterPolicy> = None;
        let mut hook: Option<crate::ast::ArbiterHookDecl> = None;
        let mut latency: u32 = 1;

        // Phase 1: attributes (policy, latency)
        while !self.check_end_of(TokenKind::Arbiter) {
            if self.check(TokenKind::Param)
                || self.check(TokenKind::Port)
                || self.check(TokenKind::Ports)
                || self.check(TokenKind::Hook)
                || self.check(TokenKind::Assert)
                || self.check(TokenKind::Cover)
            {
                break;
            }
            if self.check(TokenKind::Latency) {
                self.advance();
                let lit_span = self.peek_span();
                let val = match self.peek_kind() {
                    Some(TokenKind::DecLiteral(s)) => {
                        let v = s.parse::<u32>().map_err(|_| {
                            CompileError::general("expected integer after `latency`", lit_span)
                        })?;
                        self.advance();
                        v
                    }
                    _ => {
                        return Err(CompileError::general(
                            "expected integer after `latency`",
                            lit_span,
                        ))
                    }
                };
                self.expect(TokenKind::Semi)?;
                latency = val;
            } else if self.check_ident("policy") {
                self.advance();
                let val = self.expect_ident()?;
                self.expect(TokenKind::Semi)?;
                policy = Some(match val.name.as_str() {
                    "round_robin" => ArbiterPolicy::RoundRobin,
                    "priority" => ArbiterPolicy::Priority,
                    "lru" => ArbiterPolicy::Lru,
                    "weighted" => {
                        let w = Expr {
                            kind: ExprKind::Literal(LitKind::Dec(1)),
                            span: val.span,
                            parenthesized: false,
                        };
                        ArbiterPolicy::Weighted(w)
                    }
                    _ => ArbiterPolicy::Custom(val),
                });
            } else {
                return Err(CompileError::unexpected_token(
                    "policy",
                    &self
                        .peek_kind()
                        .map(|k| k.to_string())
                        .unwrap_or("EOF".into()),
                    self.peek_span(),
                ));
            }
        }

        // Phase 2: params (including `local param`)
        while !self.check_end_of(TokenKind::Arbiter) && self.check_param() {
            params.push(self.parse_param_decl()?);
        }

        // Phase 3: ports, port arrays, hook, assert/cover
        let mut asserts: Vec<AssertDecl> = Vec::new();
        while !self.check_end_of(TokenKind::Arbiter) {
            match self.peek_kind() {
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Ports) => port_arrays.push(self.parse_port_array()?),
                Some(TokenKind::Handshake) | Some(TokenKind::HandshakeChannel) => {
                    // `handshake_channel` desugars to either a flat group of
                    // PortDecls (no `[N]`) or a PortArrayDecl (with `[N]`).
                    // Reuses the same payload/variant/direction parser as the
                    // bus-body path; see doc/archive/plan_handshake_construct.md.
                    let (decls, opt_array, meta) = self.parse_handshake_channel_construct_port()?;
                    ports.extend(decls);
                    if let Some(arr) = opt_array {
                        port_arrays.push(arr);
                    }
                    handshakes.push(meta);
                }
                Some(TokenKind::Hook) => {
                    hook = Some(self.parse_arbiter_hook()?);
                }
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    asserts.push(self.parse_assert_decl()?);
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "port, ports, handshake_channel, hook, assert, or cover",
                        &other.to_string(),
                        self.peek_span(),
                    ))
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Arbiter)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        Ok(ArbiterDecl {
            common: ConstructCommon {
                name,
                params,
                ports,
                asserts,
                span: start.merge(closing.span),
                doc: None,
                inner_doc,
                is_interface: false,
            },
            port_arrays,
            policy: policy.unwrap_or(ArbiterPolicy::RoundRobin),
            hook,
            latency,
            handshakes,
            lock_hold: false,
        })
    }

    /// Parse `hook grant_select(req_mask: UInt<N>, ...) -> UInt<N> = FnName(arg1, ...);`
    fn parse_arbiter_hook(&mut self) -> Result<crate::ast::ArbiterHookDecl, CompileError> {
        let start = self.expect(TokenKind::Hook)?.span;
        let hook_name = self.expect_ident()?;

        // Parse formal parameters: (name: Type, ...)
        self.expect(TokenKind::LParen)?;
        let mut params = Vec::new();
        while !self.check(TokenKind::RParen) {
            if !params.is_empty() {
                self.expect(TokenKind::Comma)?;
            }
            let pname = self.expect_ident()?;
            self.expect(TokenKind::Colon)?;
            let pty = self.parse_type_expr()?;
            params.push(crate::ast::FunctionArg {
                name: pname,
                ty: pty,
            });
        }
        self.expect(TokenKind::RParen)?;

        // Parse -> RetType
        self.expect(TokenKind::RArrow)?;
        let ret_ty = self.parse_type_expr()?;

        // Parse = FnName(arg1, arg2, ...);
        self.expect(TokenKind::Eq)?;
        let fn_name = self.expect_ident()?;
        self.expect(TokenKind::LParen)?;
        let mut fn_args = Vec::new();
        while !self.check(TokenKind::RParen) {
            if !fn_args.is_empty() {
                self.expect(TokenKind::Comma)?;
            }
            fn_args.push(self.expect_ident()?);
        }
        self.expect(TokenKind::RParen)?;
        let end = self.expect(TokenKind::Semi)?.span;

        Ok(crate::ast::ArbiterHookDecl {
            hook_name,
            params,
            ret_ty,
            fn_name,
            fn_args,
            span: start.merge(end),
        })
    }

    /// Parse `hook name(args) -> RetType = FnName(args);` inside a module
    fn parse_module_hook_decl(&mut self) -> Result<crate::ast::ModuleHookDecl, CompileError> {
        let start = self.expect(TokenKind::Hook)?.span;
        let hook_name = self.expect_ident()?;

        self.expect(TokenKind::LParen)?;
        let mut params = Vec::new();
        while !self.check(TokenKind::RParen) {
            if !params.is_empty() {
                self.expect(TokenKind::Comma)?;
            }
            let pname = self.expect_ident()?;
            self.expect(TokenKind::Colon)?;
            let pty = self.parse_type_expr()?;
            params.push(crate::ast::FunctionArg {
                name: pname,
                ty: pty,
            });
        }
        self.expect(TokenKind::RParen)?;

        self.expect(TokenKind::RArrow)?;
        let ret_ty = self.parse_type_expr()?;

        self.expect(TokenKind::Eq)?;
        let fn_name = self.expect_ident()?;
        self.expect(TokenKind::LParen)?;
        let mut fn_args = Vec::new();
        while !self.check(TokenKind::RParen) {
            if !fn_args.is_empty() {
                self.expect(TokenKind::Comma)?;
            }
            fn_args.push(self.expect_ident()?);
        }
        self.expect(TokenKind::RParen)?;
        let end = self.expect(TokenKind::Semi)?.span;

        Ok(crate::ast::ModuleHookDecl {
            hook_name,
            params,
            ret_ty,
            fn_name,
            fn_args,
            span: start.merge(end),
        })
    }

    // ── Template ─────────────────────────────────────────────────────────────

    fn parse_template(&mut self) -> Result<crate::ast::TemplateDecl, CompileError> {
        let start = self.expect(TokenKind::Template)?.span;
        let name = self.expect_ident()?;
        let inner_doc = self.consume_inner_doc();

        let mut params = Vec::new();
        let mut ports = Vec::new();
        let mut port_arrays = Vec::new();
        let mut hooks = Vec::new();

        while !self.check_end_of(TokenKind::Template) {
            match self.peek_kind() {
                _ if self.check_param() => params.push(self.parse_param_decl()?),
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Ports) => port_arrays.push(self.parse_port_array()?),
                Some(TokenKind::Hook) => hooks.push(self.parse_template_hook_decl()?),
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "param, port, ports, or hook",
                        &other.to_string(),
                        self.peek_span(),
                    ))
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Template)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        let span = start.merge(closing.span);
        Ok(crate::ast::TemplateDecl {
            name,
            params,
            ports,
            port_arrays,
            hooks,
            span,
            doc: None,
            inner_doc,
        })
    }

    /// Parse `hook name(args) -> RetType;` (no binding — template signature only)
    fn parse_template_hook_decl(&mut self) -> Result<crate::ast::TemplateHookDecl, CompileError> {
        let start = self.expect(TokenKind::Hook)?.span;
        let name = self.expect_ident()?;

        self.expect(TokenKind::LParen)?;
        let mut params = Vec::new();
        while !self.check(TokenKind::RParen) {
            if !params.is_empty() {
                self.expect(TokenKind::Comma)?;
            }
            let pname = self.expect_ident()?;
            self.expect(TokenKind::Colon)?;
            let pty = self.parse_type_expr()?;
            params.push(crate::ast::FunctionArg {
                name: pname,
                ty: pty,
            });
        }
        self.expect(TokenKind::RParen)?;

        self.expect(TokenKind::RArrow)?;
        let ret_ty = self.parse_type_expr()?;
        let end = self.expect(TokenKind::Semi)?.span;

        Ok(crate::ast::TemplateHookDecl {
            name,
            params,
            ret_ty,
            span: start.merge(end),
        })
    }

    /// Parse `ports[N] name ... end ports name`
    fn parse_port_array(&mut self) -> Result<PortArrayDecl, CompileError> {
        let start = self.expect(TokenKind::Ports)?.span;
        self.expect(TokenKind::LBracket)?;
        let count_expr = self.parse_expr()?;
        self.expect(TokenKind::RBracket)?;
        let name = self.expect_ident()?;
        let mut signals = Vec::new();
        while !self.check_end_ports() {
            signals.push(self.parse_inner_signal()?);
        }
        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Ports)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }
        Ok(PortArrayDecl {
            span: start.merge(closing.span),
            count_expr,
            name,
            signals,
        })
    }

    fn check_end_ports(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Ports
    }

    // ── Regfile ───────────────────────────────────────────────────────────────

    fn parse_regfile(&mut self) -> Result<RegfileDecl, CompileError> {
        let start = self.expect(TokenKind::Regfile)?.span;
        let name = self.expect_ident()?;

        let inner_doc = self.consume_inner_doc();
        let mut params = Vec::new();
        let mut ports = Vec::new();
        let mut read_ports: Option<PortArrayDecl> = None;
        let mut write_ports: Option<PortArrayDecl> = None;
        let mut inits: Vec<RegfileInit> = Vec::new();
        let mut forward_write_before_read = false;
        let mut asserts: Vec<AssertDecl> = Vec::new();
        let mut kind: crate::ast::RegfileKind = crate::ast::RegfileKind::Flop;
        let mut flops: crate::ast::RegfileFlops = crate::ast::RegfileFlops::External;

        while !self.check_end_of(TokenKind::Regfile) {
            // Handle the contextual `flops:` sub-config first — `flops` is
            // an Ident token, so it lands in the wildcard arm if checked
            // last and we'd lose the dispatch.
            if self.check_ident("flops") {
                self.advance(); // consume `flops`
                self.expect(TokenKind::Colon)?;
                let val = self.expect_ident()?;
                self.expect(TokenKind::Semi)?;
                flops = match val.name.as_str() {
                    "external" => crate::ast::RegfileFlops::External,
                    "internal" => crate::ast::RegfileFlops::Internal,
                    other => return Err(CompileError::general(
                        &format!("unknown regfile `flops:` value `{other}`; expected `external` or `internal`"),
                        val.span,
                    )),
                };
                continue;
            }
            match self.peek_kind() {
                _ if self.check_param() => params.push(self.parse_param_decl()?),
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Kind) => {
                    self.advance(); // consume `kind`
                                    // `latch` is a reserved keyword, so handle it directly
                                    // alongside the ident path.
                    let span = self.peek_span();
                    let kind_str = match self.peek_kind() {
                        Some(TokenKind::Latch) => {
                            self.advance();
                            "latch".to_string()
                        }
                        Some(TokenKind::Ident(_)) => self.expect_ident()?.name,
                        Some(other) => {
                            return Err(CompileError::unexpected_token(
                                "regfile kind (`flop` or `latch`)",
                                &other.to_string(),
                                span,
                            ))
                        }
                        None => return Err(CompileError::UnexpectedEof),
                    };
                    self.expect(TokenKind::Semi)?;
                    kind = match kind_str.as_str() {
                        "flop" => crate::ast::RegfileKind::Flop,
                        "latch" => crate::ast::RegfileKind::Latch,
                        other => {
                            return Err(CompileError::general(
                                &format!(
                                    "unknown regfile kind `{other}`; expected `flop` or `latch`"
                                ),
                                span,
                            ))
                        }
                    };
                }
                Some(TokenKind::Ports) => {
                    let arr = self.parse_port_array()?;
                    match arr.name.name.as_str() {
                        "read" => read_ports = Some(arr),
                        "write" => write_ports = Some(arr),
                        other => {
                            // accept any name; use name to detect
                            if other.contains("read") {
                                read_ports = Some(arr);
                            } else {
                                write_ports = Some(arr);
                            }
                        }
                    }
                }
                Some(TokenKind::Init) => {
                    let init_span = self.peek_span();
                    self.advance(); // consume "init"
                    self.expect(TokenKind::LBracket)?;
                    let index = self.parse_expr()?;
                    self.expect(TokenKind::RBracket)?;
                    self.expect(TokenKind::Eq)?;
                    let value = self.parse_expr()?;
                    self.expect(TokenKind::Semi)?;
                    inits.push(RegfileInit {
                        index,
                        value,
                        span: init_span,
                    });
                }
                Some(TokenKind::Forward) => {
                    self.advance(); // consume "forward"
                                    // `write_before_read: true;` or similar
                    while !self.check(TokenKind::Semi) && !self.at_end() {
                        if let Some(TokenKind::True) = self.peek_kind() {
                            forward_write_before_read = true;
                        }
                        self.advance();
                    }
                    self.eat(TokenKind::Semi);
                }
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    asserts.push(self.parse_assert_decl()?);
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "param, port, ports, init, forward, assert, or cover",
                        &other.to_string(),
                        self.peek_span(),
                    ))
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Regfile)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        Ok(RegfileDecl {
            common: ConstructCommon {
                name,
                params,
                ports,
                asserts,
                span: start.merge(closing.span),
                doc: None,
                inner_doc,
                is_interface: false,
            },
            read_ports,
            write_ports,
            inits,
            forward_write_before_read,
            kind,
            flops,
        })
    }

    // --- Token utilities ---
    /// Peek the next *meaningful* token kind, transparently skipping any
    /// `///` / `//!` doc tokens at or after `self.pos` (purely look-ahead;
    /// does not advance). Doc tokens are treated as "transparent
    /// whitespace" everywhere except inside `consume_outer_doc_lines` /
    /// `consume_inner_doc_lines`, which use raw token access. This makes
    /// stray doc comments above member-level decls (port/reg/wire/let/
    /// inst/resource) silently ignored instead of producing a confusing
    /// "unexpected token: ///" parse error — see PR-doc-1.6 for the eventual
    /// attachment story.
    fn peek_kind(&self) -> Option<TokenKind> {
        let mut i = self.pos;
        while let Some(t) = self.tokens.get(i) {
            match &t.kind {
                TokenKind::DocOuter(_) | TokenKind::DocInner(_) => {
                    i += 1;
                }
                other => return Some(other.clone()),
            }
        }
        None
    }

    fn peek_kind_at(&self, idx: usize) -> Option<TokenKind> {
        self.tokens.get(idx).map(|t| t.kind.clone())
    }

    /// Like `peek_kind` but for the n-th real (non-doc) token from the
    /// current position. Used by contextual-keyword checks
    /// (`shared function`) where `peek_kind_at(1)` would incorrectly
    /// return the next raw token (which may be a `DocOuter` line).
    fn peek_real_kind_at(&self, n: usize) -> Option<TokenKind> {
        let mut seen = 0usize;
        let mut i = self.pos;
        while let Some(t) = self.tokens.get(i) {
            if matches!(&t.kind, TokenKind::DocOuter(_) | TokenKind::DocInner(_)) {
                i += 1;
                continue;
            }
            if seen == n {
                return Some(t.kind.clone());
            }
            seen += 1;
            i += 1;
        }
        None
    }

    fn peek_span(&self) -> Span {
        self.tokens
            .get(self.pos)
            .map(|t| t.span)
            .unwrap_or(Span::new(0, 0))
    }

    fn at_end(&self) -> bool {
        self.pos >= self.tokens.len()
    }

    fn check(&self, kind: TokenKind) -> bool {
        self.peek_kind().as_ref() == Some(&kind)
    }

    fn check_end_keyword(&self) -> bool {
        self.check(TokenKind::End)
    }

    /// Check if the next token is an identifier with a specific name.
    fn check_ident(&self, name: &str) -> bool {
        matches!(self.peek_kind(), Some(TokenKind::Ident(ref s)) if s == name)
    }

    fn eat(&mut self, kind: TokenKind) -> bool {
        if self.check(kind) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    /// Eat a contextual keyword (lexed as Ident, matched by name).
    fn eat_contextual(&mut self, name: &str) -> bool {
        if self.check_ident(name) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    /// Expect a contextual keyword (lexed as Ident, matched by name).
    fn expect_contextual(&mut self, name: &str) -> Result<Token, CompileError> {
        if self.check_ident(name) {
            Ok(self.advance())
        } else {
            let span = self
                .tokens
                .get(self.pos)
                .map(|t| t.span)
                .unwrap_or(Span { start: 0, end: 0 });
            Err(CompileError::general(&format!("expected `{}`", name), span))
        }
    }

    /// Check if the next token(s) start a param decl: `param` or `local param`.
    /// True if the current token starts a type expression
    /// (UInt/SInt/Bool/Bit/Vec/Clock/Reset/Token/Future). Used at the
    /// inst-site param-override RHS to choose between value and type
    /// parsing — `param T = UInt<DATA_WIDTH>;` vs `param N = 4;`.
    fn is_type_start(&self) -> bool {
        matches!(
            self.peek_kind(),
            Some(
                TokenKind::UInt
                    | TokenKind::SInt
                    | TokenKind::Bool
                    | TokenKind::Bit
                    | TokenKind::KwVec
                    | TokenKind::Clock
                    | TokenKind::Reset
            )
        )
    }

    fn check_param(&self) -> bool {
        if self.check(TokenKind::Param) {
            return true;
        }
        if self.check_ident("local") {
            // Find the position of `local` after skipping any leading
            // doc comments (matching `peek_kind`'s skip semantics), then
            // look at the next non-doc token to see if it's `param`.
            // Without the doc-skip, `local param` declarations preceded
            // by a `///` comment fail to be recognized.
            let mut i = self.pos;
            while let Some(t) = self.tokens.get(i) {
                if matches!(&t.kind, TokenKind::DocOuter(_) | TokenKind::DocInner(_)) {
                    i += 1;
                } else {
                    break;
                }
            }
            // i now points at `local`; look at the next non-doc token.
            let mut j = i + 1;
            while let Some(t) = self.tokens.get(j) {
                if matches!(&t.kind, TokenKind::DocOuter(_) | TokenKind::DocInner(_)) {
                    j += 1;
                } else {
                    return t.kind == TokenKind::Param;
                }
            }
        }
        false
    }

    /// Check if next token is a contextual keyword (for lookahead).
    fn check_contextual(&self, name: &str) -> bool {
        self.check_ident(name)
    }

    /// Advance past the next *meaningful* token, transparently skipping any
    /// stray `///` / `//!` tokens. Mirrors `peek_kind`'s skip semantics so
    /// `expect(TokenKind::Port)` works even with a stray doc above the port.
    /// Direct callers that want raw advance (e.g. `consume_outer_doc_lines`,
    /// `consume_inner_doc_lines`) use `self.pos += 1` instead.
    fn advance(&mut self) -> Token {
        while let Some(t) = self.tokens.get(self.pos) {
            if matches!(&t.kind, TokenKind::DocOuter(_) | TokenKind::DocInner(_)) {
                self.pos += 1;
            } else {
                break;
            }
        }
        let tok = self.tokens[self.pos].clone();
        self.pos += 1;
        tok
    }

    /// Consume the `>` that closes an angle-bracket list, splitting a `>>`
    /// token when the list's last element is itself angle-bracketed.
    ///
    /// The lexer maximal-munches `>>` into a shift, which no other construct
    /// ever hits: `Vec<Vec<T,N>,M>` closes with `>` after a `,`, and a type in
    /// a port declaration is followed by `;`. `scaled_quantize<Fmt>` is the
    /// first place a *type* can end immediately before a closing `>`, so
    /// `scaled_quantize<ScaledVec<FP4E2M1, 4, E8M0>>(v)` would otherwise be a
    /// parse error — and the obvious workaround (declare an alias) must not be
    /// mandatory just because of a tokenizer artifact. Rewriting the token in
    /// place, rather than pushing back a synthetic one, keeps spans honest:
    /// the remaining `>` keeps the second character's position.
    fn expect_angle_close(&mut self) -> Result<Token, CompileError> {
        if self.check(TokenKind::Shr) {
            let tok = self.tokens[self.pos].clone();
            let mut rest = tok.clone();
            rest.kind = TokenKind::Gt;
            rest.span.start += 1;
            self.tokens[self.pos] = rest;
            let mut first = tok;
            first.kind = TokenKind::Gt;
            first.span.end = first.span.start + 1;
            return Ok(first);
        }
        self.expect(TokenKind::Gt)
    }

    fn expect(&mut self, kind: TokenKind) -> Result<Token, CompileError> {
        if self.check(kind.clone()) {
            Ok(self.advance())
        } else {
            Err(CompileError::unexpected_token(
                &kind.to_string(),
                &self
                    .peek_kind()
                    .map(|k| k.to_string())
                    .unwrap_or("EOF".into()),
                self.peek_span(),
            ))
        }
    }

    fn expect_ident(&mut self) -> Result<Ident, CompileError> {
        // Contextual keywords that are valid identifiers in non-keyword positions.
        let contextual_name = match self.peek_kind() {
            Some(TokenKind::Op) => Some("op"),
            Some(TokenKind::Track) => Some("track"),
            Some(TokenKind::Latency) => Some("latency"),
            Some(TokenKind::Pipelined) => Some("pipelined"),
            Some(TokenKind::Kind) => Some("kind"),
            _ => None,
        };
        if let Some(name) = contextual_name {
            let tok = self.advance();
            return Ok(Ident::new(name.to_string(), tok.span));
        }
        match self.peek_kind() {
            Some(TokenKind::Ident(name)) => {
                let tok = self.advance();
                Ok(Ident::new(name, tok.span))
            }
            // `counter` is a construct keyword at the top level but a natural
            // signal name everywhere else. Accept it as an identifier.
            Some(TokenKind::Counter) => {
                let tok = self.advance();
                Ok(Ident::new("counter".to_string(), tok.span))
            }
            Some(other) => {
                let found = other.to_string();
                // If `found` looks like a keyword (starts with a lowercase
                // letter and is all alphanumeric/underscore), upgrade the
                // error message to name the reserved word and suggest a
                // quick workaround. Otherwise fall back to the generic
                // "expected identifier" form.
                let is_reserved_keyword = found.starts_with(|c: char| c.is_ascii_lowercase())
                    && found.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                if is_reserved_keyword {
                    Err(CompileError::general(
                        &format!(
                            "'{found}' is a reserved ARCH keyword and cannot be used as an \
                             identifier here. Rename it (e.g. '{found}_', 's_{found}', or \
                             'my_{found}')."
                        ),
                        self.peek_span(),
                    ))
                } else {
                    Err(CompileError::unexpected_token(
                        "identifier",
                        &found,
                        self.peek_span(),
                    ))
                }
            }
            None => Err(CompileError::unexpected_token(
                "identifier",
                "EOF",
                self.peek_span(),
            )),
        }
    }

    // ── Linklist ──────────────────────────────────────────────────────────────

    fn parse_linklist(&mut self) -> Result<LinklistDecl, CompileError> {
        let start = self.expect(TokenKind::Linklist)?.span;
        let name = self.expect_ident()?;

        let inner_doc = self.consume_inner_doc();
        let mut params = Vec::new();
        let mut ports = Vec::new();
        let mut kind: Option<LinklistKind> = None;
        let mut track_tail = false;
        let mut track_length = false;
        let mut ops = Vec::new();
        let mut asserts: Vec<AssertDecl> = Vec::new();

        while !self.check_end_linklist() {
            match self.peek_kind() {
                _ if self.check_param() => params.push(self.parse_param_decl()?),
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Kind) => {
                    self.advance(); // consume 'kind'
                    let kw = self.expect_ident()?;
                    kind = Some(match kw.name.as_str() {
                        "singly" => LinklistKind::Singly,
                        "doubly" => LinklistKind::Doubly,
                        "circular_singly" => LinklistKind::CircularSingly,
                        "circular_doubly" => LinklistKind::CircularDoubly,
                        other => {
                            return Err(CompileError::unexpected_token(
                                "singly, doubly, circular_singly, or circular_doubly",
                                other,
                                kw.span,
                            ))
                        }
                    });
                    self.eat(TokenKind::Semi);
                }
                Some(TokenKind::Track) => {
                    self.advance(); // consume 'track'
                    let field = self.expect_ident()?;
                    self.expect(TokenKind::Colon)?;
                    let val = match self.peek_kind() {
                        Some(TokenKind::True) => {
                            self.advance();
                            true
                        }
                        Some(TokenKind::False) => {
                            self.advance();
                            false
                        }
                        Some(TokenKind::Ident(ref s)) if s == "true" => {
                            self.advance();
                            true
                        }
                        Some(TokenKind::Ident(ref s)) if s == "false" => {
                            self.advance();
                            false
                        }
                        other => {
                            return Err(CompileError::unexpected_token(
                                "true or false",
                                &other.map(|k| k.to_string()).unwrap_or("EOF".into()),
                                self.peek_span(),
                            ))
                        }
                    };
                    self.eat(TokenKind::Semi);
                    match field.name.as_str() {
                        "tail" => track_tail = val,
                        "length" => track_length = val,
                        other => {
                            return Err(CompileError::unexpected_token(
                                "tail or length",
                                other,
                                field.span,
                            ))
                        }
                    }
                }
                Some(TokenKind::Op) => ops.push(self.parse_op_decl()?),
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    asserts.push(self.parse_assert_decl()?);
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "param, port, kind, track, op, assert, or cover",
                        &other.to_string(),
                        self.peek_span(),
                    ))
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Linklist)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        Ok(LinklistDecl {
            common: ConstructCommon {
                name,
                params,
                ports,
                asserts,
                span: start.merge(closing.span),
                doc: None,
                inner_doc,
                is_interface: false,
            },
            kind: kind.unwrap_or(LinklistKind::Singly),
            track_tail,
            track_length,
            ops,
        })
    }

    fn parse_op_decl(&mut self) -> Result<OpDecl, CompileError> {
        let start = self.expect(TokenKind::Op)?.span;
        let name = self.expect_ident()?;

        let mut latency: u32 = 1;
        let mut pipelined = false;
        let mut ports = Vec::new();
        let mut asserts: Vec<AssertDecl> = Vec::new();

        while !self.check_end_op() {
            match self.peek_kind() {
                Some(TokenKind::Latency) => {
                    self.advance(); // consume 'latency'
                    self.expect(TokenKind::Colon)?;
                    match self.peek_kind() {
                        Some(TokenKind::DecLiteral(ref s)) => {
                            let s = s.clone();
                            latency = s.parse::<u32>().unwrap_or(1);
                            self.advance();
                        }
                        other => {
                            return Err(CompileError::unexpected_token(
                                "integer literal",
                                &other.map(|k| k.to_string()).unwrap_or("EOF".into()),
                                self.peek_span(),
                            ))
                        }
                    }
                    self.eat(TokenKind::Semi);
                }
                Some(TokenKind::Pipelined) => {
                    self.advance(); // consume 'pipelined'
                    self.expect(TokenKind::Colon)?;
                    pipelined = match self.peek_kind() {
                        Some(TokenKind::True) => {
                            self.advance();
                            true
                        }
                        Some(TokenKind::False) => {
                            self.advance();
                            false
                        }
                        Some(TokenKind::Ident(ref s)) if s == "true" => {
                            self.advance();
                            true
                        }
                        Some(TokenKind::Ident(ref s)) if s == "false" => {
                            self.advance();
                            false
                        }
                        other => {
                            return Err(CompileError::unexpected_token(
                                "true or false",
                                &other.map(|k| k.to_string()).unwrap_or("EOF".into()),
                                self.peek_span(),
                            ))
                        }
                    };
                    self.eat(TokenKind::Semi);
                }
                Some(TokenKind::Port) => ports.push(self.parse_port_decl()?),
                Some(TokenKind::Assert) | Some(TokenKind::Cover) | Some(TokenKind::Assume) => {
                    asserts.push(self.parse_assert_decl()?);
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "latency, pipelined, port, assert, or cover",
                        &other.to_string(),
                        self.peek_span(),
                    ))
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Op)?;
        let closing = self.expect_ident()?;
        if closing.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing.name,
                closing.span,
            ));
        }

        Ok(OpDecl {
            common: ConstructCommon {
                name,
                params: Vec::new(),
                ports,
                asserts,
                span: start.merge(closing.span),
                doc: None,
                inner_doc: None,
                is_interface: false,
            },
            latency,
            pipelined,
        })
    }

    fn check_end_linklist(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Linklist
    }

    fn check_end_op(&self) -> bool {
        self.pos + 1 < self.tokens.len()
            && self.tokens[self.pos].kind == TokenKind::End
            && self.tokens[self.pos + 1].kind == TokenKind::Op
    }
}

fn is_method_name(name: &str) -> bool {
    matches!(
        name,
        "trunc" | "zext" | "sext" | "resize" | "reverse"
        // float→int conversions carry a width type-arg: `.to_uint<N>()`
        | "to_uint" | "to_sint"
        // credit_channel write-side sugar (PR #3b-vi). These are only
        // meaningful as bare statements; the parser's `parse_comb_stmt`
        // and `parse_reg_stmt` desugar `port.ch.send(x);` / `.pop();` to
        // the underlying wire assignments. Accepting them here as method
        // names makes parse_expr succeed; in any other context the type
        // checker flags them as unsupported.
        | "send" | "pop" | "no_send" | "no_pop"
    )
}

/// Recognize a bare `port.ch.send(x);` / `port.ch.pop();` method-call
/// statement and return the underlying wire assignments.
///
/// `.send(x)` produces two assigns (valid + data); `.pop()` produces one
/// (credit_return). Runs at parse time without access to the symbol
/// table, so the rewrite is narrowly gated on the exact method names
/// `send` and `pop`. Any mismatch (unknown channel, wrong port, etc.) is
/// caught later at typecheck as a normal unknown-field error.
fn desugar_cc_method_call_assigns(expr: &Expr) -> Option<Vec<CombAssign>> {
    let ExprKind::MethodCall(recv, method, args) = &expr.kind else {
        return None;
    };
    let ExprKind::FieldAccess(port_expr, ch_ident) = &recv.kind else {
        return None;
    };
    if !matches!(&port_expr.kind, ExprKind::Ident(_)) {
        return None;
    }
    let ch = &ch_ident.name;
    let span = expr.span;
    // Emit `port.<ch>.<wire>` (dotted). The elaborate pass
    // (lower_credit_channel_dispatch) collapses this to the flat
    // `port.<ch>_<wire>` form. Direct underscored writes are rejected.
    let ch_expr = Expr::new(
        ExprKind::FieldAccess(port_expr.clone(), Ident::new(ch.clone(), span)),
        span,
    );
    let mk_dot = |wire: &str| -> Expr {
        Expr::new(
            ExprKind::FieldAccess(
                Box::new(ch_expr.clone()),
                Ident::new(wire.to_string(), span),
            ),
            span,
        )
    };
    let one = Expr::new(ExprKind::Literal(LitKind::Sized(1, 1)), span);
    let zero = Expr::new(ExprKind::Literal(LitKind::Sized(1, 0)), span);
    let zero_data = Expr::new(ExprKind::Literal(LitKind::Dec(0)), span);
    match method.name.as_str() {
        "send" if args.len() == 1 => Some(vec![
            CombAssign {
                target: mk_dot("send_valid"),
                value: one.clone(),
                span,
            },
            CombAssign {
                target: mk_dot("send_data"),
                value: args[0].clone(),
                span,
            },
        ]),
        "pop" if args.is_empty() => Some(vec![CombAssign {
            target: mk_dot("credit_return"),
            value: one,
            span,
        }]),
        "no_send" if args.is_empty() => Some(vec![
            CombAssign {
                target: mk_dot("send_valid"),
                value: zero,
                span,
            },
            CombAssign {
                target: mk_dot("send_data"),
                value: zero_data,
                span,
            },
        ]),
        "no_pop" if args.is_empty() => Some(vec![CombAssign {
            target: mk_dot("credit_return"),
            value: zero,
            span,
        }]),
        _ => None,
    }
}

/// Desugar a credit_channel method-call statement into a single Stmt.
/// Multi-assign cases (`.send(x)`) wrap the two assigns in an `if (1'b1)`
/// block so the caller always gets exactly one statement — avoids
/// threading a mutation-buffer through every stmt-list-collection loop.
/// SV synthesis trivially flattens the always-true guard.
fn desugar_cc_method_call_comb_stmt(expr: &Expr) -> Option<Stmt> {
    let assigns = desugar_cc_method_call_assigns(expr)?;
    if assigns.len() == 1 {
        return Some(Stmt::Assign(assigns.into_iter().next().unwrap()));
    }
    let span = expr.span;
    Some(Stmt::IfElse(IfElse {
        cond: Expr::new(ExprKind::Literal(LitKind::Sized(1, 1)), span),
        then_stmts: assigns.into_iter().map(Stmt::Assign).collect(),
        else_stmts: Vec::new(),
        unique: false,
        span,
    }))
}

/// Same idea, seq-block (non-blocking) variant.
fn desugar_cc_method_call_reg_stmt(expr: &Expr) -> Option<Stmt> {
    let assigns = desugar_cc_method_call_assigns(expr)?;
    let reg_assigns: Vec<Stmt> = assigns
        .into_iter()
        .map(|a| {
            Stmt::Assign(RegAssign {
                target: a.target,
                value: a.value,
                span: a.span,
            })
        })
        .collect();
    if reg_assigns.len() == 1 {
        return Some(reg_assigns.into_iter().next().unwrap());
    }
    let span = expr.span;
    Some(Stmt::IfElse(IfElseOf {
        cond: Expr::new(ExprKind::Literal(LitKind::Sized(1, 1)), span),
        then_stmts: reg_assigns,
        else_stmts: Vec::new(),
        unique: false,
        span,
    }))
}

fn prefix_bp() -> u8 {
    21 // unary prefix is highest
}

fn infix_binding_power(op: BinOp) -> (u8, u8) {
    match op {
        // `implies` has the lowest precedence; right-associative so (0,0) makes
        // `a implies b implies c` parse as `a implies (b implies c)`.
        BinOp::Implies | BinOp::ImpliesNext => (0, 0),
        BinOp::Or => (1, 2),
        BinOp::And => (3, 4),
        BinOp::Eq | BinOp::Neq => (5, 6),
        BinOp::Lt | BinOp::Gt | BinOp::Lte | BinOp::Gte => (7, 8),
        BinOp::BitOr => (9, 10),
        BinOp::BitXor => (11, 12),
        BinOp::BitAnd => (13, 14),
        BinOp::Shl | BinOp::Shr => (15, 16),
        BinOp::Add | BinOp::Sub | BinOp::AddWrap | BinOp::SubWrap => (17, 18),
        BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::MulWrap => (19, 20),
    }
}

fn inside_binding_power() -> (u8, u8) {
    // SystemVerilog's `inside` operator is relational, so it binds below
    // shifts and arithmetic and above equality/logical operators.
    (7, 8)
}

impl Parser {
    // ── Function ──────────────────────────────────────────────────────────────

    /// `shared function ...` or `shared(when EXPR) function ...`. `shared` is
    /// a contextual keyword: only special at an item start, followed by
    /// `function` or by `( when`. (The thread-port `shared(or)` / `shared(and)`
    /// annotations never start an item.)
    fn at_shared_function_start(&self) -> bool {
        matches!(self.peek_kind(), Some(TokenKind::Ident(_)))
            && self.peek_str() == "shared"
            && (self.peek_real_kind_at(1) == Some(TokenKind::Function)
                || (self.peek_real_kind_at(1) == Some(TokenKind::LParen)
                    && self.peek_real_kind_at(2) == Some(TokenKind::When)))
    }

    fn parse_function(&mut self) -> Result<FunctionDecl, CompileError> {
        // Optional `shared` / `shared(when EXPR)` modifier.
        let shared = self.at_shared_function_start();
        let mut shared_when = None;
        if shared {
            self.advance(); // consume the `shared` ident
            if self.eat(TokenKind::LParen) {
                self.expect(TokenKind::When)?;
                shared_when = Some(self.parse_expr()?);
                self.expect(TokenKind::RParen)?;
            }
        }
        let start = self.expect(TokenKind::Function)?.span;
        let name = self.expect_ident()?;

        let inner_doc = self.consume_inner_doc();
        // Arg list: (name: Type, ...)
        self.expect(TokenKind::LParen)?;
        let mut args = Vec::new();
        while !self.check(TokenKind::RParen) {
            let arg_name = self.expect_ident()?;
            self.expect(TokenKind::Colon)?;
            let ty = self.parse_type_expr()?;
            args.push(FunctionArg { name: arg_name, ty });
            if !self.eat(TokenKind::Comma) {
                break;
            }
        }
        self.expect(TokenKind::RParen)?;

        // Return type: ->
        self.expect(TokenKind::RArrow)?;
        let ret_ty = self.parse_type_expr()?;

        // Body: let, return, if/elsif/else, for, or assignment
        let body = self.parse_function_body()?;

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Function)?;
        let closing_name = self.expect_ident()?;
        if closing_name.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing_name.name,
                closing_name.span,
            ));
        }

        Ok(FunctionDecl {
            span: start.merge(closing_name.span),
            name,
            args,
            ret_ty,
            body,
            doc: None,
            inner_doc,
            shared,
            shared_when,
        })
    }

    // --- Use ---
    fn parse_use(&mut self) -> Result<UseDecl, CompileError> {
        let start = self.expect(TokenKind::Use)?.span;
        let name = self.expect_ident()?;
        let end = self.expect(TokenKind::Semi)?.span;
        Ok(UseDecl {
            span: start.merge(end),
            name,
            doc: None,
        })
    }

    /// Parse a function body: a sequence of let, return, if/elsif/else, for, or assignment statements.
    fn parse_function_body(&mut self) -> Result<Vec<FunctionBodyItem>, CompileError> {
        let mut body = Vec::new();
        while !self.check_end_keyword()
            && !self.check(TokenKind::Else)
            && !self.check(TokenKind::ElsIf)
        {
            if self.check(TokenKind::Let) {
                body.push(FunctionBodyItem::Let(self.parse_let_binding()?));
            } else if self.check(TokenKind::Return) {
                self.advance();
                let expr = self.parse_expr()?;
                self.expect(TokenKind::Semi)?;
                body.push(FunctionBodyItem::Return(expr));
            } else if self.check(TokenKind::If) {
                body.push(FunctionBodyItem::IfElse(self.parse_function_if()?));
            } else if self.check(TokenKind::For) {
                body.push(FunctionBodyItem::For(self.parse_function_for()?));
            } else {
                // Try parsing as assignment: expr = expr;
                let start_span = self.peek_span();
                let target = self.parse_expr()?;
                self.expect(TokenKind::Eq)?;
                let value = self.parse_expr()?;
                let end = self.expect(TokenKind::Semi)?;
                body.push(FunctionBodyItem::Assign(FunctionAssign {
                    target,
                    value,
                    span: start_span.merge(end.span),
                }));
            }
        }
        Ok(body)
    }

    /// Parse if/elsif/else inside a function body.
    fn parse_function_if(&mut self) -> Result<FunctionIfElse, CompileError> {
        let start = self.expect(TokenKind::If)?.span;
        let cond = self.parse_expr()?;
        self.reject_then_delimiter()?;
        let then_body = self.parse_function_body()?;

        let else_body = if self.check(TokenKind::ElsIf) {
            // elsif → parse as nested if
            vec![FunctionBodyItem::IfElse(self.parse_function_elsif()?)]
        } else if self.check(TokenKind::Else) {
            self.advance();
            self.parse_function_body()?
        } else {
            Vec::new()
        };

        let end = self.expect(TokenKind::End)?;
        self.expect(TokenKind::If)?;

        Ok(FunctionIfElse {
            cond,
            then_body,
            else_body,
            span: start.merge(end.span),
        })
    }

    /// Parse elsif branch (reuses function_if logic without consuming `if` keyword).
    fn parse_function_elsif(&mut self) -> Result<FunctionIfElse, CompileError> {
        let start = self.expect(TokenKind::ElsIf)?.span;
        let cond = self.parse_expr()?;
        self.reject_then_delimiter()?;
        let then_body = self.parse_function_body()?;

        let else_body = if self.check(TokenKind::ElsIf) {
            vec![FunctionBodyItem::IfElse(self.parse_function_elsif()?)]
        } else if self.check(TokenKind::Else) {
            self.advance();
            self.parse_function_body()?
        } else {
            Vec::new()
        };

        // elsif doesn't have its own `end if` — the outer `end if` closes the whole chain
        Ok(FunctionIfElse {
            cond,
            then_body,
            else_body,
            span: start,
        })
    }

    /// Parse for loop inside a function body.
    fn parse_function_for(&mut self) -> Result<FunctionFor, CompileError> {
        let start = self.expect(TokenKind::For)?.span;
        let var = self.expect_ident()?;
        self.expect_contextual("in")?;

        let range = if self.check(TokenKind::LBrace) {
            self.advance();
            let mut values = Vec::new();
            loop {
                values.push(self.parse_expr()?);
                if !self.eat(TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RBrace)?;
            ForRange::ValueList(values)
        } else {
            let range_start = self.parse_expr()?;
            self.expect(TokenKind::DotDot)?;
            let range_end = self.parse_expr()?;
            ForRange::Range(range_start, range_end)
        };

        let body = self.parse_function_body()?;
        let end = self.expect(TokenKind::End)?;
        self.expect(TokenKind::For)?;

        Ok(FunctionFor {
            var,
            range,
            body,
            span: start.merge(end.span),
        })
    }

    // --- Package ---
    fn parse_package(&mut self) -> Result<PackageDecl, CompileError> {
        let start = self.expect(TokenKind::Package)?.span;
        let name = self.expect_ident()?;
        let inner_doc = self.consume_inner_doc();
        let mut params = Vec::new();
        let mut domains = Vec::new();
        let mut enums = Vec::new();
        let mut structs = Vec::new();
        let mut buses = Vec::new();
        let mut functions = Vec::new();
        let mut aliases = Vec::new();

        while !self.check_end_keyword() {
            match self.peek_kind() {
                _ if self.check_param() => params.push(self.parse_param_decl()?),
                Some(TokenKind::Domain) => domains.push(self.parse_domain()?),
                Some(TokenKind::Enum) => enums.push(self.parse_enum()?),
                Some(TokenKind::Struct) => structs.push(self.parse_struct()?),
                Some(TokenKind::Bus) => buses.push(self.parse_bus()?),
                Some(TokenKind::Function) => functions.push(self.parse_function()?),
                // `type Name = TypeExpr;` — same declaration form as a
                // module-scope alias, but published file-wide like the
                // package's other contents.
                Some(TokenKind::Type) => aliases.push(self.parse_type_alias_decl()?),
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "param, domain, enum, struct, bus, function, or type",
                        &other.to_string(),
                        self.peek_span(),
                    ));
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Package)?;
        let closing_name = self.expect_ident()?;
        if closing_name.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing_name.name,
                closing_name.span,
            ));
        }

        Ok(PackageDecl {
            span: start.merge(closing_name.span),
            name,
            params,
            domains,
            enums,
            structs,
            buses,
            functions,
            aliases,
            doc: None,
            inner_doc,
        })
    }

    /// Parse `extern package Name ... end extern package Name`.
    /// Caller has already consumed `extern`.
    fn parse_extern_package(&mut self) -> Result<ExternPackageDecl, CompileError> {
        let start = self.expect(TokenKind::Package)?.span;
        let name = self.expect_ident()?;
        let inner_doc = self.consume_inner_doc();
        let mut types = Vec::new();

        while !self.check(TokenKind::End) {
            match self.peek_kind() {
                Some(TokenKind::Type) => {
                    self.advance(); // consume `type`
                    let ty_name = self.expect_ident()?;
                    self.expect(TokenKind::Semi)?;
                    types.push(ty_name);
                }
                Some(other) => {
                    return Err(CompileError::unexpected_token(
                        "type",
                        &other.to_string(),
                        self.peek_span(),
                    ));
                }
                None => return Err(CompileError::UnexpectedEof),
            }
        }

        self.expect(TokenKind::End)?;
        self.expect(TokenKind::Extern)?;
        self.expect(TokenKind::Package)?;
        let closing_name = self.expect_ident()?;
        if closing_name.name != name.name {
            return Err(CompileError::mismatched_closing(
                &name.name,
                &closing_name.name,
                closing_name.span,
            ));
        }

        Ok(ExternPackageDecl {
            span: start.merge(closing_name.span),
            name,
            types,
            doc: None,
            inner_doc,
        })
    }
}

/// Attach an outer doc-comment string to the construct field that owns it.
///
/// Routes outer doc text to each `Item` variant's owning `doc` field.
/// All top-level constructs now carry a `doc` field (member-level decls
/// — port/reg/wire/let/inst/resource — are deferred to PR-doc-1.6).
fn attach_outer_doc(item: &mut Item, doc: Option<String>) {
    if doc.is_none() {
        return;
    }
    match item {
        Item::Module(m) => m.doc = doc,
        Item::Fsm(f) => f.common.doc = doc,
        Item::Fifo(f) => f.common.doc = doc,
        Item::Ram(r) => r.common.doc = doc,
        Item::Counter(c) => c.common.doc = doc,
        Item::Arbiter(a) => a.common.doc = doc,
        Item::Pipeline(p) => p.common.doc = doc,
        Item::Cam(c) => c.common.doc = doc,
        Item::Linklist(l) => l.common.doc = doc,
        Item::Regfile(r) => r.common.doc = doc,
        Item::Synchronizer(s) => s.doc = doc,
        Item::Clkgate(c) => c.doc = doc,
        Item::Domain(d) => d.doc = doc,
        Item::Struct(s) => s.doc = doc,
        Item::Enum(e) => e.doc = doc,
        Item::Function(f) => f.doc = doc,
        Item::Package(p) => p.doc = doc,
        Item::Use(u) => u.doc = doc,
        Item::Bus(b) => b.doc = doc,
        Item::Template(t) => t.doc = doc,
        Item::ExternPackage(ep) => ep.doc = doc,
    }
}

/// Extract the YAML-frontmatter block from a file's leading `//!` lines.
///
/// The frontmatter is the contiguous run delimited by a `---` line and the
/// next `---` line within the inner-doc block. Returns `None` if either
/// delimiter is missing or no `//!` lines are present. Per spec, the
/// compiler stores the block verbatim — it does not parse the YAML.
fn extract_frontmatter(lines: &[String]) -> Option<String> {
    if lines.is_empty() {
        return None;
    }
    let first_idx = lines.iter().position(|l| l.trim() == "---")?;
    let close_idx = lines
        .iter()
        .enumerate()
        .skip(first_idx + 1)
        .find(|(_, l)| l.trim() == "---")
        .map(|(i, _)| i)?;
    Some(lines[first_idx..=close_idx].join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::tokenize;

    fn parse(src: &str) -> SourceFile {
        let tokens = tokenize(src).unwrap();
        let mut parser = Parser::new(tokens, src);
        parser.parse_source_file().unwrap()
    }

    #[test]
    fn missing_module_closing_name_points_to_ending_with_exact_syntax() {
        for suffix in [
            "",
            "\n",
            " // closing comment\n",
            "\nmodule Next\nend module Next",
        ] {
            let src = format!("module morse_encoder\nend module{suffix}");
            let mut parser = Parser::new(tokenize(&src).unwrap(), &src);
            let error = parser.parse_source_file().unwrap_err();
            assert!(error
                .to_string()
                .contains("expected `end module morse_encoder`"));
            assert!(error
                .to_string()
                .contains("Syntax: module <name> ... end module <name>"));
            assert_eq!(error.span_offset(), src.find("end module").unwrap());
        }
        parse("module morse_encoder\nend module morse_encoder");
        parse("module counter\nend module counter");
        let src = "module M\nend module Other";
        let error = Parser::new(tokenize(src).unwrap(), src)
            .parse_source_file()
            .unwrap_err();
        assert!(matches!(error, CompileError::MismatchedClosingName { .. }));
    }

    #[test]
    fn then_delimiter_points_to_keyword_in_each_if_context() {
        for (open, close, stmt) in [
            ("comb", "end comb", "q = 1;"),
            ("seq on clk rising", "end seq", "q <= 1;"),
            (
                "thread T on clk rising, rst high",
                "end thread T",
                "q <= 1;",
            ),
            (
                "function f(a: Bool) -> UInt<8>",
                "end function f",
                "return 1;",
            ),
        ] {
            for branch in ["if a then", "if a\n STMT\nelsif b then"] {
                let branch = branch.replace("STMT", stmt);
                let src =
                    format!("module M\n{open}\n{branch}\n{stmt}\nend if\n{close}\nend module M");
                let mut parser = Parser::new(tokenize(&src).unwrap(), &src);
                let error = parser.parse_source_file().unwrap_err();
                assert!(
                    error
                        .to_string()
                        .contains("syntax: if <condition> <statements>"),
                    "{src}: {error}"
                );
                assert_eq!(error.span_offset(), src.find("then").unwrap(), "{src}");
                // The suggested edit must eliminate the parser error.
                parse(&src.replace(" then", ""));
            }
        }
    }

    #[test]
    fn if_expression_suggests_ternary_syntax() {
        for statement in ["q <= if a then 1 else 0;", "q <= (if a then 1 else 0);"] {
            let src = format!("module M\nseq on clk rising\n{statement}\nend seq\nend module M");
            let mut parser = Parser::new(tokenize(&src).unwrap(), &src);
            let error = parser.parse_source_file().unwrap_err();
            assert!(error
                .to_string()
                .contains("syntax: <condition> ? <true_expression> : <false_expression>"));
            assert_eq!(error.span_offset(), src.find("if a").unwrap());
            parse(&src.replace("if a then 1 else 0", "a ? 1 : 0"));
        }
    }

    #[test]
    fn local_let_suggests_declaration_scope() {
        let src = "module M\nseq on clk rising\nlet x: UInt<1> = 0;\nend seq\nend module M";
        let mut parser = Parser::new(tokenize(src).unwrap(), src);
        let error = parser.parse_source_file().unwrap_err();
        assert!(error.to_string().contains("at module/FSM scope"));
        assert_eq!(error.span_offset(), src.find("let x").unwrap());
    }

    #[test]
    fn then_remains_a_valid_identifier() {
        for assignment in ["then = 1;", "then[0] = 1;", "then.field = 1;"] {
            parse(&format!(
                "module M\ncomb\nif a\n{assignment}\nend if\nend comb\nend module M"
            ));
        }
        parse("module M\nseq on clk rising\nif a\nthen <= 1;\nend if\nif then\nq <= 0;\nend if\nend seq\nend module M");
    }

    #[test]
    fn test_parse_domain() {
        let sf = parse("domain SysDomain\n  freq_mhz: 100\nend domain SysDomain");
        assert_eq!(sf.items.len(), 1);
        match &sf.items[0] {
            Item::Domain(d) => {
                assert_eq!(d.name.name, "SysDomain");
                assert_eq!(d.fields.len(), 1);
            }
            _ => panic!("expected domain"),
        }
    }

    #[test]
    fn test_parse_struct() {
        let sf = parse("struct MyStruct\n  x: UInt<8>;\n  y: Bool;\nend struct MyStruct");
        match &sf.items[0] {
            Item::Struct(s) => {
                assert_eq!(s.name.name, "MyStruct");
                assert_eq!(s.fields.len(), 2);
            }
            _ => panic!("expected struct"),
        }
    }

    #[test]
    fn test_parse_enum() {
        let sf = parse("enum Color\n  Red,\n  Green,\n  Blue\nend enum Color");
        match &sf.items[0] {
            Item::Enum(e) => {
                assert_eq!(e.name.name, "Color");
                assert_eq!(e.variants.len(), 3);
            }
            _ => panic!("expected enum"),
        }
    }

    #[test]
    fn test_parse_simple_module() {
        let sf = parse(
            "module Counter\n\
             param WIDTH: const = 8;\n\
             port clk: in Clock<SysDomain>;\n\
             port count: out UInt<WIDTH>;\n\
             end module Counter",
        );
        match &sf.items[0] {
            Item::Module(m) => {
                assert_eq!(m.name.name, "Counter");
                assert_eq!(m.params.len(), 1);
                assert_eq!(m.ports.len(), 2);
            }
            _ => panic!("expected module"),
        }
    }

    #[test]
    fn test_parse_ram_init_none_and_zero() {
        let source = |init| {
            format!(
                "domain SysDomain\n  freq_mhz: 100\nend domain SysDomain\n\
                 ram Mem\n  kind single;\n  latency 1;\n  init: {init};\n  param DEPTH: const = 4;\n  param T: type = UInt<8>;\n  port clk: in Clock<SysDomain>;\n  store\n    data: Vec<T, DEPTH>;\n  end store\n  ports access\n    en: in Bool;\n    wen: in Bool;\n    addr: in UInt<2>;\n    wdata: in T;\n    rdata: out T;\n  end ports access\nend ram Mem"
            )
        };

        let none = parse(&source("none"));
        match &none.items[1] {
            Item::Ram(r) => assert!(matches!(r.init, Some(RamInit::None))),
            _ => panic!("expected RAM"),
        }

        let zero = parse(&source("zero"));
        match &zero.items[1] {
            Item::Ram(r) => assert!(matches!(r.init, Some(RamInit::Zero))),
            _ => panic!("expected RAM"),
        }
    }

    #[test]
    fn test_mismatched_closing() {
        let src = "module Foo\nend module Bar";
        let tokens = tokenize(src).unwrap();
        let mut parser = Parser::new(tokens, src);
        assert!(parser.parse_source_file().is_err());
    }

    #[test]
    fn test_parse_expr_arithmetic() {
        let src = "module M\n  let x: UInt<8> = a + b * c;\nend module M";
        let tokens = tokenize(src).unwrap();
        let mut parser = Parser::new(tokens, src);
        let sf = parser.parse_source_file().unwrap();
        match &sf.items[0] {
            Item::Module(m) => assert_eq!(m.body.len(), 1),
            _ => panic!("expected module"),
        }
    }

    #[test]
    fn inside_respects_relational_precedence() {
        let parse_value = |value: &str| {
            let src = format!("module M\n  let x: Bool = {value};\nend module M");
            let sf = parse(&src);
            match &sf.items[0] {
                Item::Module(m) => match &m.body[0] {
                    ModuleBodyItem::LetBinding(let_binding) => let_binding.value.kind.clone(),
                    _ => panic!("expected let binding"),
                },
                _ => panic!("expected module"),
            }
        };

        assert!(matches!(
            parse_value("a + b inside {3}"),
            ExprKind::Inside(scrutinee, _) if matches!(scrutinee.kind, ExprKind::Binary(BinOp::Add, _, _))
        ));
        assert!(matches!(
            parse_value("(a + b) inside {3}"),
            ExprKind::Inside(scrutinee, _) if matches!(scrutinee.kind, ExprKind::Binary(BinOp::Add, _, _))
        ));
        assert!(matches!(
            parse_value("a + (b inside {3})"),
            ExprKind::Binary(BinOp::Add, _, rhs) if matches!(rhs.kind, ExprKind::Inside(_, _))
        ));
    }
}
