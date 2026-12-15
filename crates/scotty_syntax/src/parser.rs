use crate::ast::*;
use crate::lexer::{SpannedToken, Token, lex};
use crate::{ParseError, Span};

pub fn parse(src: &str) -> Result<ScottyFile, ParseError> {
    let tokens = lex(src)?;
    let mut p = Parser { tokens, pos: 0, eof: Span::new(src.len(), src.len()) };
    p.parse_file()
}

struct Parser {
    tokens: Vec<SpannedToken>,
    pos: usize,
    eof: Span,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos).map(|t| &t.token)
    }

    fn peek_span(&self) -> Span {
        self.tokens.get(self.pos).map_or(self.eof, |t| t.span)
    }

    fn next(&mut self) -> Option<SpannedToken> {
        if self.pos < self.tokens.len() {
            let tok = self.tokens[self.pos].clone();
            self.pos += 1;
            Some(tok)
        } else {
            None
        }
    }

    fn expect(&mut self, expected: &Token, label: &str) -> Result<Span, ParseError> {
        match self.next() {
            Some(st) if &st.token == expected => Ok(st.span),
            Some(st) => Err(ParseError {
                message: format!("expected {label}, found `{:?}`", st.token),
                span: st.span,
            }),
            None => Err(ParseError {
                message: format!("expected {label}, reached end of file"),
                span: self.eof,
            }),
        }
    }

    /// Accepts an identifier or contextual keyword where a field/action/type name is expected.
    fn expect_ident(&mut self, label: &str) -> Result<Ident, ParseError> {
        match self.next() {
            Some(st) => {
                let text = match st.token {
                    Token::Ident(s) => s,
                    Token::KwState => "state".to_string(),
                    Token::KwModel => "model".to_string(),
                    Token::KwDomain => "domain".to_string(),
                    Token::KwAccess => "access".to_string(),
                    Token::KwMailbox => "mailbox".to_string(),
                    Token::KwAuto => "auto".to_string(),
                    Token::KwTimeout => "timeout".to_string(),
                    Token::KwDecide => "decide".to_string(),
                    Token::KwAfter => "after".to_string(),
                    Token::KwBroadcast => "broadcast".to_string(),
                    Token::KwOn => "on".to_string(),
                    Token::KwFrom => "from".to_string(),
                    Token::KwAs => "as".to_string(),
                    Token::KwRoute => "route".to_string(),
                    Token::KwTopology => "topology".to_string(),
                    Token::KwApp => "app".to_string(),
                    Token::KwDurableObject => "durable_object".to_string(),
                    Token::KwUse => "use".to_string(),
                    Token::KwType => "type".to_string(),
                    Token::KwConst => "const".to_string(),
                    other => {
                        return Err(ParseError {
                            message: format!("expected {label}, found `{other:?}`"),
                            span: st.span,
                        });
                    }
                };
                Ok(Ident { text, span: st.span })
            }
            None => Err(ParseError {
                message: format!("expected {label}, reached end of file"),
                span: self.eof,
            }),
        }
    }

    fn expect_str(&mut self, label: &str) -> Result<(String, Span), ParseError> {
        match self.next() {
            Some(SpannedToken { token: Token::Str(s), span }) => Ok((s, span)),
            Some(st) => Err(ParseError {
                message: format!("expected {label} string literal, found `{:?}`", st.token),
                span: st.span,
            }),
            None => Err(ParseError {
                message: format!("expected {label} string literal, reached end of file"),
                span: self.eof,
            }),
        }
    }

    fn parse_file(&mut self) -> Result<ScottyFile, ParseError> {
        let mut uses = Vec::new();
        let mut type_bindings = Vec::new();
        let mut const_bindings = Vec::new();
        let mut app = None;

        while let Some(tok) = self.peek() {
            match tok {
                Token::KwUse => uses.push(self.parse_use()?),
                Token::KwType => type_bindings.push(self.parse_type_binding()?),
                Token::KwConst => const_bindings.push(self.parse_const_binding()?),
                Token::KwApp => {
                    if app.is_some() {
                        return Err(ParseError {
                            message: "duplicate `app` declaration in `.scotty` file".to_string(),
                            span: self.peek_span(),
                        });
                    }
                    app = Some(self.parse_app()?);
                }
                other => {
                    return Err(ParseError {
                        message: format!(
                            "expected `use`, `type`, `const`, or `app`, found `{other:?}`"
                        ),
                        span: self.peek_span(),
                    });
                }
            }
        }

        let app = app.ok_or_else(|| ParseError {
            message: "expected an `app Name { ... }` declaration".to_string(),
            span: self.eof,
        })?;

        Ok(ScottyFile { uses, type_bindings, const_bindings, app })
    }

    fn parse_use(&mut self) -> Result<UseDecl, ParseError> {
        let start = self.expect(&Token::KwUse, "`use`")?;
        let module = self.expect_ident("module name")?;
        let end = self.expect(&Token::Semi, "`;`")?;
        Ok(UseDecl { module, span: start.to(end) })
    }

    fn parse_type_binding(&mut self) -> Result<TypeBinding, ParseError> {
        let start = self.expect(&Token::KwType, "`type`")?;
        let name = self.expect_ident("domain type name")?;
        self.expect(&Token::Eq, "`=`")?;
        let target = self.expect_ident("runtime type name")?;
        let end = self.expect(&Token::Semi, "`;`")?;
        Ok(TypeBinding { name, target, span: start.to(end) })
    }

    fn parse_const_binding(&mut self) -> Result<ConstBinding, ParseError> {
        let start = self.expect(&Token::KwConst, "`const`")?;
        let name = self.expect_ident("constant name")?;
        self.expect(&Token::Eq, "`=`")?;
        let value = self.parse_const_value()?;
        let end = self.expect(&Token::Semi, "`;`")?;
        Ok(ConstBinding { name, value, span: start.to(end) })
    }

    fn parse_const_value(&mut self) -> Result<ConstValue, ParseError> {
        match self.next() {
            Some(SpannedToken { token: Token::Int(n), .. }) => Ok(ConstValue::Int(n)),
            Some(SpannedToken { token: Token::KwTrue, .. }) => Ok(ConstValue::Bool(true)),
            Some(SpannedToken { token: Token::KwFalse, .. }) => Ok(ConstValue::Bool(false)),
            Some(SpannedToken { token: Token::Str(s), .. }) => Ok(ConstValue::Str(s)),
            Some(st) => Err(ParseError {
                message: format!("expected literal value, found `{:?}`", st.token),
                span: st.span,
            }),
            None => Err(ParseError {
                message: "expected literal value, reached end of file".to_string(),
                span: self.eof,
            }),
        }
    }

    fn parse_app(&mut self) -> Result<AppDecl, ParseError> {
        let start = self.expect(&Token::KwApp, "`app`")?;
        let name = self.expect_ident("app name")?;
        self.expect(&Token::LBrace, "`{`")?;

        let mut domain = None;
        let mut access = AccessPolicy::Required;
        let mut topology = None;
        let mut routes = Vec::new();

        while let Some(tok) = self.peek() {
            match tok {
                Token::RBrace => break,
                Token::KwDomain => {
                    self.next();
                    self.expect(&Token::Eq, "`=`")?;
                    domain = Some(self.parse_domain_spec()?);
                    self.expect(&Token::Semi, "`;`")?;
                }
                Token::KwAccess => {
                    self.next();
                    self.expect(&Token::Eq, "`=`")?;
                    let policy = self.expect_ident("access policy (`required` or `none`)")?;
                    access = match policy.text.as_str() {
                        "required" => AccessPolicy::Required,
                        "none" => AccessPolicy::None,
                        other => {
                            return Err(ParseError {
                                message: format!(
                                    "unknown access policy `{other}`; expected `required` or `none`"
                                ),
                                span: policy.span,
                            });
                        }
                    };
                    self.expect(&Token::Semi, "`;`")?;
                }
                Token::KwTopology => {
                    if topology.is_some() {
                        return Err(ParseError {
                            message: "duplicate `topology` block in `app`".to_string(),
                            span: self.peek_span(),
                        });
                    }
                    topology = Some(self.parse_topology()?);
                }
                Token::KwRoute => routes.push(self.parse_route()?),
                other => {
                    return Err(ParseError {
                        message: format!(
                            "unexpected token `{other:?}` inside `app`; expected `domain`, `access`, `topology`, or `route`"
                        ),
                        span: self.peek_span(),
                    });
                }
            }
        }

        let end = self.expect(&Token::RBrace, "`}`")?;
        let topology = topology.ok_or_else(|| ParseError {
            message: format!("`app {}` is missing a `topology` block", name.text),
            span: start.to(end),
        })?;

        Ok(AppDecl { name, domain, access, topology, routes, span: start.to(end) })
    }

    fn parse_domain_spec(&mut self) -> Result<DomainSpec, ParseError> {
        match self.peek() {
            Some(Token::Str(_)) => {
                let (s, span) = self.expect_str("domain")?;
                Ok(DomainSpec::Literal(s, span))
            }
            Some(Token::Ident(s)) if s == "env" => {
                let env_tok = self.next().unwrap();
                self.expect(&Token::LParen, "`(`")?;
                let (var, _) = self.expect_str("environment variable name")?;
                let end = self.expect(&Token::RParen, "`)`")?;
                Ok(DomainSpec::Env(var, env_tok.span.to(end)))
            }
            _ => Err(ParseError {
                message: "expected `env(\"VAR\")` or a domain string literal".to_string(),
                span: self.peek_span(),
            }),
        }
    }

    fn parse_topology(&mut self) -> Result<TopologyDecl, ParseError> {
        let start = self.expect(&Token::KwTopology, "`topology`")?;
        let struct_name = self.expect_ident("Spock struct name")?;
        let scope_param = if self.peek() == Some(&Token::LBracket) {
            self.next();
            let param = self.expect_ident("scope parameter name")?;
            self.expect(&Token::Colon, "`:`")?;
            let ty = self.expect_ident("scope parameter type")?;
            self.expect(&Token::RBracket, "`]`")?;
            Some((param, ty))
        } else {
            None
        };

        self.expect(&Token::LBrace, "`{`")?;

        let mut model = None;
        let mut mailbox = Vec::new();
        let mut durable_objects = Vec::new();

        while let Some(tok) = self.peek() {
            match tok {
                Token::RBrace => break,
                Token::KwModel => {
                    self.next();
                    self.expect(&Token::Eq, "`=`")?;
                    model = Some(self.expect_ident("Spock model name")?);
                    self.expect(&Token::Semi, "`;`")?;
                }
                Token::KwMailbox => {
                    self.next();
                    self.expect(&Token::Eq, "`=`")?;
                    mailbox = self.parse_mailbox_list()?;
                    self.expect(&Token::Semi, "`;`")?;
                }
                Token::KwDurableObject => durable_objects.push(self.parse_durable_object()?),
                other => {
                    return Err(ParseError {
                        message: format!(
                            "unexpected token `{other:?}` inside `topology`; expected `model`, `mailbox`, or `durable_object`"
                        ),
                        span: self.peek_span(),
                    });
                }
            }
        }

        let end = self.expect(&Token::RBrace, "`}`")?;
        Ok(TopologyDecl {
            struct_name,
            scope_param,
            model,
            mailbox,
            durable_objects,
            span: start.to(end),
        })
    }

    fn parse_mailbox_list(&mut self) -> Result<Vec<MailboxOption>, ParseError> {
        self.expect(&Token::LBracket, "`[`")?;
        let mut opts = Vec::new();
        while self.peek() != Some(&Token::RBracket) {
            let opt = self.expect_ident("mailbox option")?;
            let parsed = match opt.text.as_str() {
                "Ordered" => MailboxOption::Ordered,
                "Selective" => MailboxOption::Selective,
                "Unordered" => MailboxOption::Unordered,
                "RepeatsAllowed" => MailboxOption::RepeatsAllowed,
                "Deduplicated" => MailboxOption::Deduplicated,
                "Ephemeral" => MailboxOption::Ephemeral,
                "Durable" => MailboxOption::Durable,
                "Cap" => {
                    self.expect(&Token::LParen, "`(`")?;
                    let n = match self.next() {
                        Some(SpannedToken { token: Token::Int(n), span }) if n > 0 => {
                            let _ = span;
                            n as u64
                        }
                        Some(st) => {
                            return Err(ParseError {
                                message: "expected positive integer in `Cap(N)`".to_string(),
                                span: st.span,
                            });
                        }
                        None => {
                            return Err(ParseError {
                                message: "expected positive integer in `Cap(N)`".to_string(),
                                span: self.eof,
                            });
                        }
                    };
                    self.expect(&Token::RParen, "`)`")?;
                    MailboxOption::Cap(n)
                }
                other => {
                    return Err(ParseError {
                        message: format!("unknown mailbox option `{other}`"),
                        span: opt.span,
                    });
                }
            };
            opts.push(parsed);
            if self.peek() == Some(&Token::Comma) {
                self.next();
            } else {
                break;
            }
        }
        self.expect(&Token::RBracket, "`]`")?;
        Ok(opts)
    }

    fn parse_durable_object(&mut self) -> Result<DurableObjectDecl, ParseError> {
        let start = self.expect(&Token::KwDurableObject, "`durable_object`")?;
        let field = self.expect_ident("topology field name")?;
        self.expect(&Token::LParen, "`(`")?;
        let actor = self.expect_ident("Spock actor name")?;
        self.expect(&Token::RParen, "`)`")?;
        self.expect(&Token::LBrace, "`{`")?;

        let mut state_storage = StateStorage::Sqlite;
        let mut autos = Vec::new();
        let mut timeouts = Vec::new();
        let mut decide = None;
        let mut afters = Vec::new();
        let mut broadcasts = Vec::new();

        while let Some(tok) = self.peek() {
            match tok {
                Token::RBrace => break,
                Token::KwState => {
                    self.next();
                    self.expect(&Token::Eq, "`=`")?;
                    let mode = self.expect_ident("storage mode (`sqlite` or `volatile`)")?;
                    state_storage = match mode.text.as_str() {
                        "sqlite" => StateStorage::Sqlite,
                        "volatile" => StateStorage::Volatile,
                        other => {
                            return Err(ParseError {
                                message: format!(
                                    "unknown storage mode `{other}`; expected `sqlite` or `volatile`"
                                ),
                                span: mode.span,
                            });
                        }
                    };
                    self.expect(&Token::Semi, "`;`")?;
                }
                Token::KwAuto => {
                    self.next();
                    let action = self.expect_ident("action name")?;
                    self.expect(&Token::Semi, "`;`")?;
                    autos.push(action);
                }
                Token::KwTimeout => {
                    let t_start = self.next().unwrap().span;
                    let duration_ms = self.parse_duration_ms()?;
                    self.expect(&Token::Arrow, "`->`")?;
                    let action = self.expect_ident("timeout action name")?;
                    let t_end = self.expect(&Token::Semi, "`;`")?;
                    timeouts.push(TimeoutRule { duration_ms, action, span: t_start.to(t_end) });
                }
                Token::KwDecide => {
                    let d_start = self.next().unwrap().span;
                    let hook = self.parse_js_hook(d_start)?;
                    self.expect(&Token::Semi, "`;`")?;
                    decide = Some(hook);
                }
                Token::KwAfter => {
                    let a_start = self.next().unwrap().span;
                    let action = self.expect_ident("action name")?;
                    let hook = self.parse_js_hook(a_start)?;
                    let a_end = self.expect(&Token::Semi, "`;`")?;
                    afters.push(AfterHook { action, hook, span: a_start.to(a_end) });
                }
                Token::KwBroadcast => {
                    self.next();
                    self.expect(&Token::KwOn, "`on`")?;
                    self.expect(&Token::LBracket, "`[`")?;
                    while self.peek() != Some(&Token::RBracket) {
                        broadcasts.push(self.expect_ident("broadcast action name")?);
                        if self.peek() == Some(&Token::Comma) {
                            self.next();
                        } else {
                            break;
                        }
                    }
                    self.expect(&Token::RBracket, "`]`")?;
                    self.expect(&Token::Semi, "`;`")?;
                }
                other => {
                    return Err(ParseError {
                        message: format!(
                            "unexpected token `{other:?}` inside `durable_object`; expected `state`, `auto`, `timeout`, `decide`, `after`, or `broadcast`"
                        ),
                        span: self.peek_span(),
                    });
                }
            }
        }

        let end = self.expect(&Token::RBrace, "`}`")?;
        Ok(DurableObjectDecl {
            field,
            actor,
            state_storage,
            autos,
            timeouts,
            decide,
            afters,
            broadcasts,
            span: start.to(end),
        })
    }

    fn parse_duration_ms(&mut self) -> Result<u64, ParseError> {
        match self.next() {
            Some(SpannedToken { token: Token::Duration(raw), span }) => {
                let (num_str, mult) = if let Some(s) = raw.strip_suffix("ms") {
                    (s, 1u64)
                } else if let Some(s) = raw.strip_suffix('s') {
                    (s, 1_000u64)
                } else if let Some(s) = raw.strip_suffix('m') {
                    (s, 60_000u64)
                } else if let Some(s) = raw.strip_suffix('h') {
                    (s, 3_600_000u64)
                } else {
                    return Err(ParseError { message: format!("invalid duration `{raw}`"), span });
                };
                let n: u64 = num_str.parse().map_err(|_| ParseError {
                    message: format!("invalid duration `{raw}`"),
                    span,
                })?;
                Ok(n.saturating_mul(mult))
            }
            Some(st) => Err(ParseError {
                message: format!("expected duration like `30s` or `500ms`, found `{:?}`", st.token),
                span: st.span,
            }),
            None => Err(ParseError {
                message: "expected duration, reached end of file".to_string(),
                span: self.eof,
            }),
        }
    }

    fn parse_js_hook(&mut self, start: Span) -> Result<JsHook, ParseError> {
        self.expect(&Token::KwFrom, "`from`")?;
        let (module_path, _) = self.expect_str("JS/TS module path")?;
        self.expect(&Token::KwAs, "`as`")?;
        let export_name = self.expect_ident("exported JS function name")?;
        let span = start.to(export_name.span);
        Ok(JsHook { module_path, export_name, span })
    }

    fn parse_route(&mut self) -> Result<RouteDecl, ParseError> {
        let start = self.expect(&Token::KwRoute, "`route`")?;
        let method_ident = self.expect_ident("HTTP method")?;
        let method = match method_ident.text.as_str() {
            "GET" => HttpMethod::Get,
            "POST" => HttpMethod::Post,
            "PUT" => HttpMethod::Put,
            "DELETE" => HttpMethod::Delete,
            "WS" => HttpMethod::Ws,
            other => {
                return Err(ParseError {
                    message: format!("unsupported HTTP method `{other}`"),
                    span: method_ident.span,
                });
            }
        };
        let (path, _) = self.expect_str("route path")?;
        self.expect(&Token::Arrow, "`->`")?;
        let target = self.parse_route_target(method)?;
        let end = self.expect(&Token::Semi, "`;`")?;
        Ok(RouteDecl { method, path, target, span: start.to(end) })
    }

    fn parse_route_target(&mut self, method: HttpMethod) -> Result<RouteTarget, ParseError> {
        let topology = self.expect_ident("topology name")?;
        let scope_arg = if self.peek() == Some(&Token::LBracket) {
            self.next();
            let arg = self.expect_ident("scope argument")?;
            self.expect(&Token::RBracket, "`]`")?;
            Some(arg)
        } else {
            None
        };
        self.expect(&Token::Dot, "`.`")?;
        let first = self.expect_ident("member or method name")?;

        let call = if self.peek() == Some(&Token::LParen) {
            let args = self.parse_route_args()?;
            match first.text.as_str() {
                "start" => RouteCall::Start { members_arg: args.into_iter().next() },
                "state" => RouteCall::State,
                other => {
                    return Err(ParseError {
                        message: format!(
                            "unknown topology method `{other}`; expected `start(...)`, `state()`, or `<field>.<action>(...)`"
                        ),
                        span: first.span,
                    });
                }
            }
        } else {
            let member_key = if self.peek() == Some(&Token::LBracket) {
                self.next();
                let key = self.parse_route_arg()?;
                self.expect(&Token::RBracket, "`]`")?;
                Some(key)
            } else {
                None
            };
            if method == HttpMethod::Ws && self.peek() != Some(&Token::Dot) {
                RouteCall::WebSocket { field: first, member_key }
            } else {
                self.expect(&Token::Dot, "`.`")?;
                let action = self.expect_ident("actor action name")?;
                let args = self.parse_route_args()?;
                RouteCall::ActorAction { field: first, member_key, action, args }
            }
        };

        Ok(RouteTarget { topology, scope_arg, call })
    }

    fn parse_route_args(&mut self) -> Result<Vec<RouteArg>, ParseError> {
        self.expect(&Token::LParen, "`(`")?;
        let mut args = Vec::new();
        while self.peek() != Some(&Token::RParen) {
            args.push(self.parse_route_arg()?);
            if self.peek() == Some(&Token::Comma) {
                self.next();
            } else {
                break;
            }
        }
        self.expect(&Token::RParen, "`)`")?;
        Ok(args)
    }

    fn parse_route_arg(&mut self) -> Result<RouteArg, ParseError> {
        match self.peek() {
            Some(Token::Int(_)) | Some(Token::KwTrue) | Some(Token::KwFalse)
            | Some(Token::Str(_)) => Ok(RouteArg::Literal(self.parse_const_value()?)),
            _ => {
                let first = self.expect_ident("route argument")?;
                if self.peek() == Some(&Token::Dot) {
                    self.next();
                    let field = self.expect_ident("field name")?;
                    match first.text.as_str() {
                        "body" => Ok(RouteArg::BodyField(field)),
                        "params" => Ok(RouteArg::Param(field)),
                        "auth" => Ok(RouteArg::AuthField(field)),
                        other => Err(ParseError {
                            message: format!(
                                "unknown route argument source `{other}`; expected `body`, `params`, or `auth`"
                            ),
                            span: first.span,
                        }),
                    }
                } else {
                    Ok(RouteArg::Param(first))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_two_phase_scotty() {
        let src = include_str!("../../../examples/two_phase.scotty");
        let file = parse(src).expect("should parse two_phase.scotty");
        assert_eq!(file.uses.len(), 1);
        assert_eq!(file.uses[0].module.text, "two_phase");
        assert_eq!(file.app.name.text, "TwoPhaseApp");
        assert_eq!(file.app.topology.struct_name.text, "TwoPhase");
        assert_eq!(file.app.topology.durable_objects.len(), 2);
        assert_eq!(file.app.routes.len(), 3);
    }

    #[test]
    fn parses_chat_scotty() {
        let src = include_str!("../../../examples/chat.scotty");
        let file = parse(src).expect("should parse chat.scotty");
        assert_eq!(file.const_bindings.len(), 1);
        assert_eq!(file.app.routes.len(), 6);
        assert_eq!(file.app.topology.durable_objects[0].broadcasts.len(), 4);
    }
}
