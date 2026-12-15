//! Compiles Spock AST expressions, blocks, `send`/`send_all`, `receive`, and `loop`
//! decompositions into clean, readable JavaScript.

use std::collections::{BTreeMap, BTreeSet};

use scotty_ir::{CloudflareService, Deployment, MemberKind};
use scotty_syntax::ast::ConstValue;
use spock_syntax::ast as spock;

pub struct ExprCompiler<'a> {
    pub dep: &'a Deployment,
    /// Map from topology field name -> `(field_name, is_pool, id_type_opt)`
    pub topo_fields: BTreeMap<String, (String, bool, Option<String>)>,
    /// Map from pool id type name (e.g. `"RM"`) -> topology field name (e.g. `"rms"`).
    pub id_type_to_field: BTreeMap<String, String>,
    /// Map from Cloudflare state field name -> `(CloudflareService, env_binding)` for current actor/invariant.
    pub cf_fields: BTreeMap<String, (CloudflareService, String)>,
    /// Whether `__stepCtx` is available (true in actions/receive/local, false in init/invariants).
    pub has_step_ctx: bool,
    /// Local variable names currently in scope (so they take precedence over variant names).
    pub locals: BTreeSet<String>,
    /// Whether `self` refers to the actor state or topology struct.
    pub self_expr: String,
    /// JS expression for the `domains` map (`__stepCtx.domains` in actors, `__domains` in invariants).
    pub domains_expr: String,
}

impl<'a> ExprCompiler<'a> {
    pub fn for_actor(dep: &'a Deployment, actor_name: &str, has_step_ctx: bool) -> Self {
        let mut topo_fields = BTreeMap::new();
        let mut id_type_to_field = BTreeMap::new();
        for m in &dep.summary.members {
            match &m.kind {
                MemberKind::Singleton => {
                    topo_fields.insert(m.field_name.clone(), (m.field_name.clone(), false, None));
                }
                MemberKind::Pool { id_type } => {
                    topo_fields.insert(
                        m.field_name.clone(),
                        (m.field_name.clone(), true, Some(id_type.clone())),
                    );
                    id_type_to_field.insert(id_type.clone(), m.field_name.clone());
                }
            }
        }
        let mut cf_fields = BTreeMap::new();
        for b in &dep.summary.cf_bindings {
            if b.actor_name == actor_name {
                cf_fields.insert(b.state_field.clone(), (b.service, b.env_binding.clone()));
            }
        }
        Self {
            dep,
            topo_fields,
            id_type_to_field,
            cf_fields,
            has_step_ctx,
            locals: BTreeSet::new(),
            self_expr: "self".to_string(),
            domains_expr: "__stepCtx.domains".to_string(),
        }
    }

    pub fn for_invariant(dep: &'a Deployment) -> Self {
        let mut c = Self::for_actor(dep, "", false);
        for b in &dep.summary.cf_bindings {
            c.cf_fields.insert(b.state_field.clone(), (b.service, b.env_binding.clone()));
        }
        c.domains_expr = "__domains".to_string();
        c
    }

    pub fn with_locals(&self, extra: impl IntoIterator<Item = String>) -> Self {
        let mut locals = self.locals.clone();
        locals.extend(extra);
        Self {
            dep: self.dep,
            topo_fields: self.topo_fields.clone(),
            id_type_to_field: self.id_type_to_field.clone(),
            cf_fields: self.cf_fields.clone(),
            has_step_ctx: self.has_step_ctx,
            locals,
            self_expr: self.self_expr.clone(),
            domains_expr: self.domains_expr.clone(),
        }
    }

    pub fn compile_block_iife(&self, block: &spock::Block) -> String {
        if block.stmts.is_empty() {
            return self.compile_expr(&block.tail);
        }
        let mut out = String::from("(() => { ");
        let mut cur = self.with_locals([]);
        for stmt in &block.stmts {
            out.push_str(&cur.compile_stmt(stmt));
            out.push(' ');
            if let spock::Stmt::Let { pattern, .. } = stmt {
                collect_pattern_names(pattern, &mut cur.locals);
            }
        }
        out.push_str("return ");
        out.push_str(&cur.compile_expr(&block.tail));
        out.push_str("; })()");
        out
    }

    pub fn compile_stmt(&self, stmt: &spock::Stmt) -> String {
        match stmt {
            spock::Stmt::Let { pattern, value, .. } => {
                let name = pattern_ident(pattern).unwrap_or_else(|| "_tmp".to_string());
                format!("const {name} = {};", self.compile_expr(value))
            }
            spock::Stmt::Require { cond, .. } => {
                format!("if (!({})) throw new RequireError();", self.compile_expr(cond))
            }
            spock::Stmt::RequireLet { pattern, value, .. } => {
                let name = pattern_ident(pattern).unwrap_or_else(|| "_tmp".to_string());
                format!("const {name} = {};", self.compile_expr(value))
            }
            spock::Stmt::Send { target, msg, .. } => {
                let msg_js = self.compile_msg_expr(msg);
                let (field_js, key_js) = self.resolve_send_target(target);
                format!("__stepCtx.send({field_js}, {key_js}, {msg_js});")
            }
            spock::Stmt::SendAll { targets, msg, .. } => {
                let msg_js = self.compile_msg_expr(msg);
                match &targets.kind {
                    spock::ExprKind::Path(p) => {
                        let ty_name = p.last().text.as_str();
                        if let Some(field) = self.id_type_to_field.get(ty_name) {
                            format!(
                                "__stepCtx.sendAll({}, {}, {msg_js});",
                                js_str(ty_name),
                                js_str(field)
                            )
                        } else {
                            // Treat as a Set<Id> local variable; target first pool field.
                            let field = self
                                .id_type_to_field
                                .values()
                                .next()
                                .cloned()
                                .unwrap_or_else(|| "peers".to_string());
                            let set_js = self.compile_expr(targets);
                            format!(
                                "for (const __t of {set_js}) {{ __stepCtx.send({}, __t, {msg_js}); }}",
                                js_str(&field)
                            )
                        }
                    }
                    _ => {
                        let field = self
                            .id_type_to_field
                            .values()
                            .next()
                            .cloned()
                            .unwrap_or_else(|| "peers".to_string());
                        let set_js = self.compile_expr(targets);
                        format!(
                            "for (const __t of {set_js}) {{ __stepCtx.send({}, __t, {msg_js}); }}",
                            js_str(&field)
                        )
                    }
                }
            }
        }
    }

    fn resolve_send_target(&self, target: &spock::Expr) -> (String, String) {
        match &target.kind {
            spock::ExprKind::SelfValue | spock::ExprKind::SelfPid => {
                ("this.spec.fieldName".to_string(), "__stepCtx.actorId".to_string())
            }
            spock::ExprKind::Path(p) => {
                let name = p.last().text.as_str();
                if let Some((field, is_pool, _)) = self.topo_fields.get(name)
                    && !is_pool
                {
                    return (js_str(field), "null".to_string());
                }
                // Otherwise it's a pool actor ID expression (e.g. `rm`); pick the pool field.
                let field = self
                    .id_type_to_field
                    .values()
                    .next()
                    .cloned()
                    .unwrap_or_else(|| name.to_string());
                (js_str(&field), self.compile_expr(target))
            }
            spock::ExprKind::Index { base, index } => {
                if let spock::ExprKind::Path(p) = &base.kind {
                    return (js_str(&p.last().text), self.compile_expr(index));
                }
                let field = self
                    .id_type_to_field
                    .values()
                    .next()
                    .cloned()
                    .unwrap_or_else(|| "peers".to_string());
                (js_str(&field), self.compile_expr(target))
            }
            _ => {
                let field = self
                    .id_type_to_field
                    .values()
                    .next()
                    .cloned()
                    .unwrap_or_else(|| "peers".to_string());
                (js_str(&field), self.compile_expr(target))
            }
        }
    }

    fn compile_msg_expr(&self, expr: &spock::Expr) -> String {
        match &expr.kind {
            spock::ExprKind::Path(p) => js_str(&p.last().text),
            spock::ExprKind::Call { callee, args } => {
                if let spock::ExprKind::Path(p) = &callee.kind {
                    let tag = &p.last().text;
                    let arg_list = args
                        .iter()
                        .map(|a| self.compile_expr(&a.value))
                        .collect::<Vec<_>>()
                        .join(", ");
                    return format!("__tag({}, [{arg_list}])", js_str(tag));
                }
                self.compile_expr(expr)
            }
            _ => self.compile_expr(expr),
        }
    }

    pub fn compile_expr(&self, expr: &spock::Expr) -> String {
        match &expr.kind {
            spock::ExprKind::Bool(b) => if *b { "true" } else { "false" }.to_string(),
            spock::ExprKind::Int(n) => n.to_string(),
            spock::ExprKind::Str(s) => js_str(s),
            spock::ExprKind::Char(c) => js_str(&c.to_string()),
            spock::ExprKind::SelfValue => self.self_expr.clone(),
            spock::ExprKind::SelfPid => "__stepCtx.actorId".to_string(),
            spock::ExprKind::Path(p) => {
                let name = &p.last().text;
                if self.locals.contains(name) {
                    return name.clone();
                }
                if let Some(val) = self.dep.summary.consts.get(name) {
                    return compile_const_value(val);
                }
                if self.dep.unit_variants.contains(name) {
                    return js_str(name);
                }
                name.clone()
            }
            spock::ExprKind::Tuple(elems) => {
                let items = elems.iter().map(|e| self.compile_expr(e)).collect::<Vec<_>>().join(", ");
                format!("[{items}]")
            }
            spock::ExprKind::Set(elems) => {
                let items = elems.iter().map(|e| self.compile_expr(e)).collect::<Vec<_>>().join(", ");
                format!("__set([{items}])")
            }
            spock::ExprKind::Seq(elems) => {
                let items = elems.iter().map(|e| self.compile_expr(e)).collect::<Vec<_>>().join(", ");
                format!("[{items}]")
            }
            spock::ExprKind::Map(entries) => {
                let pairs = entries
                    .iter()
                    .map(|(k, v)| format!("[{}]: {}", self.compile_expr(k), self.compile_expr(v)))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({{ {pairs} }})")
            }
            spock::ExprKind::Struct { fields, base, .. } => {
                let mut parts = Vec::new();
                if let Some(b) = base {
                    parts.push(format!("...({})", self.compile_expr(b)));
                }
                for (fname, fval) in fields {
                    let val_js = match fval {
                        Some(e) => self.compile_expr(e),
                        None => fname.text.clone(),
                    };
                    parts.push(format!("{}: {val_js}", fname.text));
                }
                format!("({{ {} }})", parts.join(", "))
            }
            spock::ExprKind::Field { base, field } => {
                format!("({}).{}", self.compile_expr(base), field.text)
            }
            spock::ExprKind::Component { base, index, .. } => {
                format!("({})[{index}]", self.compile_expr(base))
            }
            spock::ExprKind::Index { base, index } => {
                format!("({})[{}]", self.compile_expr(base), self.compile_expr(index))
            }
            spock::ExprKind::Unary { op, operand } => match op {
                spock::UnaryOp::Not => format!("!({})", self.compile_expr(operand)),
                spock::UnaryOp::Neg => format!("-({})", self.compile_expr(operand)),
            },
            spock::ExprKind::Binary { op, lhs, rhs } => {
                let l = self.compile_expr(lhs);
                let r = self.compile_expr(rhs);
                match op {
                    spock::BinaryOp::Implies => format!("(!({l}) || ({r}))"),
                    spock::BinaryOp::Or => format!("(({l}) || ({r}))"),
                    spock::BinaryOp::And => format!("(({l}) && ({r}))"),
                    spock::BinaryOp::Eq => format!("__eq({l}, {r})"),
                    spock::BinaryOp::Ne => format!("!__eq({l}, {r})"),
                    spock::BinaryOp::Lt => format!("(({l}) < ({r}))"),
                    spock::BinaryOp::Le => format!("(({l}) <= ({r}))"),
                    spock::BinaryOp::Gt => format!("(({l}) > ({r}))"),
                    spock::BinaryOp::Ge => format!("(({l}) >= ({r}))"),
                    spock::BinaryOp::In => format!("__in({l}, {r})"),
                    spock::BinaryOp::Union => format!("__setUnion({l}, {r})"),
                    spock::BinaryOp::Intersect => format!("__setInter({l}, {r})"),
                    spock::BinaryOp::Add => format!("(({l}) + ({r}))"),
                    spock::BinaryOp::Sub => {
                        // In Spock, `-` works on both integers and sets (`self.members - {user}`).
                        format!(
                            "(Array.isArray({l}) ? __setDiff({l}, {r}) : (({l}) - ({r})))"
                        )
                    }
                    spock::BinaryOp::Mul => format!("(({l}) * ({r}))"),
                    spock::BinaryOp::Div => format!("Math.trunc(({l}) / ({r}))"),
                    spock::BinaryOp::Rem => format!("(({l}) % ({r}))"),
                    spock::BinaryOp::Concat => format!("[...({l}), ...({r})]"),
                    spock::BinaryOp::Xor => format!("(({l}) ^ ({r}))"),
                    spock::BinaryOp::Shl => format!("(({l}) << ({r}))"),
                    spock::BinaryOp::Shr => format!("(({l}) >> ({r}))"),
                }
            }
            spock::ExprKind::If { cond, then, otherwise } => {
                let c = self.compile_expr(cond);
                let t = self.compile_block_iife(then);
                let e = otherwise
                    .as_deref()
                    .map(|o| self.compile_expr(o))
                    .unwrap_or_else(|| "undefined".to_string());
                format!("(({c}) ? ({t}) : ({e}))")
            }
            spock::ExprKind::Block(b) => self.compile_block_iife(b),
            spock::ExprKind::Call { callee, args } => {
                if let spock::ExprKind::Path(p) = &callee.kind {
                    if p.segments.len() >= 2 && p.last().text == "empty" && args.is_empty() {
                        let ty = p.segments[p.segments.len() - 2].text.as_str();
                        match ty {
                            "R2" => return "__cfR2Empty()".to_string(),
                            "KV" => return "__cfKVEmpty()".to_string(),
                            "Queue" => return "__cfQueueEmpty()".to_string(),
                            "Alarm" => return "__cfAlarmEmpty()".to_string(),
                            "D1" => return "__cfD1Empty()".to_string(),
                            _ => {}
                        }
                    }
                    let name = &p.last().text;
                    if self.dep.payload_variants.contains_key(name) {
                        let arg_list = args
                            .iter()
                            .map(|a| self.compile_expr(&a.value))
                            .collect::<Vec<_>>()
                            .join(", ");
                        return format!("__tag({}, [{arg_list}])", js_str(name));
                    }
                }
                let arg_list = args
                    .iter()
                    .map(|a| self.compile_expr(&a.value))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({})({arg_list})", self.compile_expr(callee))
            }
            spock::ExprKind::Method { receiver, method, args } => {
                let r = self.compile_expr(receiver);
                let a = args.iter().map(|arg| self.compile_expr(&arg.value)).collect::<Vec<_>>();
                if let Some((svc, binding)) = self.classify_cf_receiver(receiver) {
                    let ctx_arg = if self.has_step_ctx { "__stepCtx" } else { "null" };
                    let b_arg = if binding.is_empty() {
                        "null".to_string()
                    } else {
                        js_str(&binding)
                    };
                    if let Some(js) = compile_cf_method(svc, &r, &method.text, &a, ctx_arg, &b_arg)
                    {
                        return js;
                    }
                }
                match method.text.as_str() {
                    "contains" => format!("__setHas({r}, {})", a.first().map(String::as_str).unwrap_or("undefined")),
                    "contains_key" => format!(
                        "Object.prototype.hasOwnProperty.call({r}, String({}))",
                        a.first().map(String::as_str).unwrap_or("undefined")
                    ),
                    "insert" => format!("__setUnion({r}, [{}])", a.first().map(String::as_str).unwrap_or("undefined")),
                    "remove" => format!(
                        "(Array.isArray({r}) ? __setDiff({r}, [{}]) : (() => {{ const __m = {{ ...({r}) }}; delete __m[String({})]; return __m; }})())",
                        a.first().map(String::as_str).unwrap_or("undefined"),
                        a.first().map(String::as_str).unwrap_or("undefined"),
                    ),
                    "len" => format!("({r}).length"),
                    "is_empty" => format!("(({r}).length === 0)"),
                    "keys" => format!("Object.keys({r})"),
                    "update" => format!(
                        "({{ ...({r}), [{}]: {} }})",
                        a.first().map(String::as_str).unwrap_or("undefined"),
                        a.get(1).map(String::as_str).unwrap_or("undefined")
                    ),
                    "append" => format!("[...({r}), {}]", a.first().map(String::as_str).unwrap_or("undefined")),
                    other => format!("({r}).{other}({})", a.join(", ")),
                }
            }
            spock::ExprKind::Quant { quant, binders, body } => {
                self.compile_quant(*quant, binders, body)
            }
            _ => "undefined".to_string(),
        }
    }

    fn compile_quant(
        &self,
        quant: spock::Quant,
        binders: &[spock::Binder],
        body: &spock::Block,
    ) -> String {
        let mut names = Vec::new();
        let mut loops_open = String::new();
        let mut loops_close = String::new();

        for b in binders {
            let var = pattern_ident(&b.pattern).unwrap_or_else(|| "_x".to_string());
            let dom_js = match &b.domain {
                spock::Domain::In(e) => self.compile_expr(e),
                spock::Domain::Type(ty) => {
                    let ty_name = match &ty.kind {
                        spock::TypeExprKind::Path(p, _) => p.last().text.clone(),
                        _ => "Unknown".to_string(),
                    };
                    format!("({}[{}] || [])", self.domains_expr, js_str(&ty_name))
                }
            };
            loops_open.push_str(&format!("for (const {var} of {dom_js}) {{ "));
            loops_close.push_str("} ");
            names.push(var);
        }

        let inner = self.with_locals(names);
        let body_js = inner.compile_block_iife(body);

        match quant {
            spock::Quant::All => {
                format!("(() => {{ {loops_open}if (!({body_js})) return false; {loops_close}return true; }})()")
            }
            spock::Quant::Exists => {
                format!("(() => {{ {loops_open}if ({body_js}) return true; {loops_close}return false; }})()")
            }
            spock::Quant::Choose => {
                let first = binders
                    .first()
                    .and_then(|b| pattern_ident(&b.pattern))
                    .unwrap_or_else(|| "_x".to_string());
                format!("(() => {{ {loops_open}if ({body_js}) return {first}; {loops_close}throw new RequireError('choose empty'); }})()")
            }
        }
    }

    fn classify_cf_receiver(&self, receiver: &spock::Expr) -> Option<(CloudflareService, String)> {
        match &receiver.kind {
            spock::ExprKind::Field { field, .. } => self.cf_fields.get(&field.text).cloned(),
            spock::ExprKind::Call { callee, .. } => {
                if let spock::ExprKind::Path(p) = &callee.kind
                    && p.segments.len() >= 2
                {
                    let ty = p.segments[p.segments.len() - 2].text.as_str();
                    let svc = match ty {
                        "R2" => Some(CloudflareService::R2),
                        "KV" => Some(CloudflareService::Kv),
                        "Queue" => Some(CloudflareService::Queue),
                        "Alarm" => Some(CloudflareService::Alarm),
                        "D1" => Some(CloudflareService::D1),
                        _ => None,
                    }?;
                    return Some((svc, String::new()));
                }
                None
            }
            spock::ExprKind::Method { receiver: inner, .. } => self.classify_cf_receiver(inner),
            _ => None,
        }
    }
}

fn compile_cf_method(
    svc: CloudflareService,
    r: &str,
    method: &str,
    a: &[String],
    ctx_arg: &str,
    b_arg: &str,
) -> Option<String> {
    let a0 = a.first().map(String::as_str).unwrap_or("undefined");
    let a1 = a.get(1).map(String::as_str).unwrap_or("undefined");
    let js = match (svc, method) {
        (CloudflareService::R2, "has") => format!("__cfR2Has({r}, {a0})"),
        (CloudflareService::R2, "put") => format!("__cfR2Put({r}, {a0}, {a1}, {ctx_arg}, {b_arg})"),
        (CloudflareService::R2, "put_if_absent") => {
            format!("__cfR2PutIfAbsent({r}, {a0}, {a1}, {ctx_arg}, {b_arg})")
        }
        (CloudflareService::R2, "delete") => format!("__cfR2Delete({r}, {a0}, {ctx_arg}, {b_arg})"),
        (CloudflareService::Kv, "has_committed") => format!("__cfKVHasCommitted({r}, {a0})"),
        (CloudflareService::Kv, "has_cached") => format!("__cfKVHasCached({r}, {a0})"),
        (CloudflareService::Kv, "put") => format!("__cfKVPut({r}, {a0}, {a1}, {ctx_arg}, {b_arg})"),
        (CloudflareService::Kv, "delete") => format!("__cfKVDelete({r}, {a0}, {ctx_arg}, {b_arg})"),
        (CloudflareService::Kv, "sync_key") => format!("__cfKVSyncKey({r}, {a0})"),
        (CloudflareService::Kv, "evict_cache") => format!("__cfKVEvictCache({r}, {a0})"),
        (CloudflareService::Queue, "enqueue") => {
            format!("__cfQueueEnqueue({r}, {a0}, {ctx_arg}, {b_arg})")
        }
        (CloudflareService::Queue, "has_pending") => format!("__cfQueueHasPending({r}, {a0})"),
        (CloudflareService::Queue, "mark_delivered") => format!("__cfQueueMarkDelivered({r}, {a0})"),
        (CloudflareService::Queue, "redeliver") => format!("__cfQueueRedeliver({r}, {a0})"),
        (CloudflareService::Alarm, "is_scheduled") => format!("__cfAlarmIsScheduled({r})"),
        (CloudflareService::Alarm, "set") => format!("__cfAlarmSet({r}, {ctx_arg}, {b_arg})"),
        (CloudflareService::Alarm, "cancel") => format!("__cfAlarmCancel({r}, {ctx_arg}, {b_arg})"),
        (CloudflareService::Alarm, "fire") => format!("__cfAlarmFire({r})"),
        (CloudflareService::D1, "has") => format!("__cfD1Has({r}, {a0})"),
        (CloudflareService::D1, "upsert") => {
            format!("__cfD1Upsert({r}, {a0}, {a1}, {ctx_arg}, {b_arg})")
        }
        (CloudflareService::D1, "delete") => format!("__cfD1Delete({r}, {a0}, {ctx_arg}, {b_arg})"),
        _ => return None,
    };
    Some(js)
}

/// Extracted runtime handlers from an actor's `loop(self)` body.
pub struct LoopDecomposition<'a> {
    pub receive_groups: Vec<GuardedReceive<'a>>,
    pub local_groups: Vec<GuardedLocalBranches<'a>>,
}

pub struct GuardedReceive<'a> {
    pub guards: Vec<(bool, &'a spock::Expr)>, // (positive, cond)
    pub arms: &'a [spock::ReceiveArm],
}

pub struct GuardedLocalBranches<'a> {
    pub guards: Vec<(bool, &'a spock::Expr)>,
    pub branches: Vec<&'a spock::Expr>,
}

pub fn decompose_loop<'a>(block: &'a spock::Block) -> LoopDecomposition<'a> {
    let mut out = LoopDecomposition { receive_groups: Vec::new(), local_groups: Vec::new() };
    let mut guards = Vec::new();
    decompose_expr(&block.tail, &mut guards, &mut out);
    out
}

fn decompose_expr<'a>(
    expr: &'a spock::Expr,
    guards: &mut Vec<(bool, &'a spock::Expr)>,
    out: &mut LoopDecomposition<'a>,
) {
    match &expr.kind {
        spock::ExprKind::Receive { arms } => {
            out.receive_groups.push(GuardedReceive { guards: guards.clone(), arms });
        }
        spock::ExprKind::If { cond, then, otherwise } => {
            guards.push((true, cond));
            decompose_expr(&then.tail, guards, out);
            guards.pop();
            if let Some(o) = otherwise {
                guards.push((false, cond));
                decompose_expr(o, guards, out);
                guards.pop();
            }
        }
        spock::ExprKind::Block(b) => {
            decompose_expr(&b.tail, guards, out);
        }
        spock::ExprKind::Any { binders, body: spock::AnyBody::Arms(arms) } => {
            let mut local_arms = Vec::new();
            for arm in arms {
                match &arm.kind {
                    spock::ExprKind::Receive { .. } => decompose_expr(arm, guards, out),
                    spock::ExprKind::Method { .. } => {
                        // Named `self.action(...)` calls are triggered via routes / auto / timeout.
                    }
                    spock::ExprKind::Any { .. } => {
                        // Quantified `any u: User { self.join(u), ... }` are triggered via routes/actions.
                        decompose_expr(arm, guards, out);
                    }
                    _ if binders.is_empty() => {
                        local_arms.push(arm);
                    }
                    _ => {}
                }
            }
            if !local_arms.is_empty() {
                out.local_groups
                    .push(GuardedLocalBranches { guards: guards.clone(), branches: local_arms });
            }
        }
        _ => {}
    }
}

pub fn compile_guard_list(c: &ExprCompiler<'_>, guards: &[(bool, &spock::Expr)]) -> String {
    if guards.is_empty() {
        return "null".to_string();
    }
    let parts = guards
        .iter()
        .map(|(pos, cond)| {
            let js = c.compile_expr(cond);
            if *pos { format!("({js})") } else { format!("!({js})") }
        })
        .collect::<Vec<_>>()
        .join(" && ");
    format!("(self) => ({parts})")
}

pub fn compile_const_value(v: &ConstValue) -> String {
    match v {
        ConstValue::Int(n) => n.to_string(),
        ConstValue::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        ConstValue::Str(s) => js_str(s),
    }
}

pub fn js_str(s: &str) -> String {
    serde_json::to_string(s).expect("string json")
}

fn pattern_ident(p: &spock::Pattern) -> Option<String> {
    match &p.kind {
        spock::PatternKind::Path(path) => Some(path.last().text.clone()),
        _ => None,
    }
}

fn collect_pattern_names(p: &spock::Pattern, out: &mut BTreeSet<String>) {
    match &p.kind {
        spock::PatternKind::Path(path) => {
            out.insert(path.last().text.clone());
        }
        spock::PatternKind::Tuple(ps) | spock::PatternKind::Positional(_, ps) => {
            for sub in ps {
                collect_pattern_names(sub, out);
            }
        }
        _ => {}
    }
}
