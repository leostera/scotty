//! Typed deployment IR linking a pure Spock actor specification (`.spock`, RFD0026)
//! with its additive Cloudflare Durable Objects realization (`.scotty`, RFD0001).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use scotty_syntax::ast::{
    AccessPolicy, ConstValue, DomainSpec, HttpMethod, JsHook, MailboxOption, RouteArg, RouteCall,
    ScottyFile, StateStorage, TimeoutRule,
};
use serde::Serialize;
use spock_syntax::ast as spock;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub message: String,
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Diagnostic {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Ordering {
    Ordered,
    Selective,
    Unordered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Multiplicity {
    RepeatsAllowed,
    Deduplicated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Durability {
    Ephemeral,
    Durable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct MailboxSpec {
    pub ordering: Ordering,
    pub multiplicity: Multiplicity,
    pub durability: Durability,
    pub cap: Option<u64>,
}

impl Default for MailboxSpec {
    fn default() -> Self {
        Self {
            ordering: Ordering::Ordered,
            multiplicity: Multiplicity::RepeatsAllowed,
            durability: Durability::Durable,
            cap: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ModelFaults {
    pub drop: bool,
    pub duplicate: bool,
    pub reorder: bool,
    pub crash: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum MemberKind {
    Singleton,
    Pool { id_type: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TopologyMember {
    pub field_name: String,
    pub actor_name: String,
    pub do_binding: String,
    pub kind: MemberKind,
    pub state_storage: StateStorage,
    pub autos: Vec<String>,
    pub timeouts: Vec<TimeoutRule>,
    pub decide_hook: Option<JsHook>,
    pub after_hooks: Vec<(String, JsHook)>,
    pub broadcasts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ActorSummary {
    pub name: String,
    pub state_type: String,
    pub has_done: bool,
    pub actions: Vec<String>,
    pub messages: BTreeMap<String, Vec<String>>,
    pub has_local_any: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RouteSpec {
    pub method: HttpMethod,
    pub path: String,
    pub scope_param: Option<String>,
    pub call: RouteCall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum CloudflareService {
    R2,
    Kv,
    Queue,
    Alarm,
    D1,
}

impl CloudflareService {
    pub fn as_str(self) -> &'static str {
        match self {
            CloudflareService::R2 => "r2",
            CloudflareService::Kv => "kv",
            CloudflareService::Queue => "queue",
            CloudflareService::Alarm => "alarm",
            CloudflareService::D1 => "d1",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CloudflareBinding {
    pub actor_name: String,
    pub state_field: String,
    pub service: CloudflareService,
    pub env_binding: String,
    pub resource_name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DeploymentSummary {
    pub app_name: String,
    pub worker_name: String,
    pub spock_file: String,
    pub domain: Option<DomainSpec>,
    pub access_required: bool,
    pub topology_struct: String,
    pub scope_param: Option<String>,
    pub model_name: Option<String>,
    pub mailbox: MailboxSpec,
    pub model_faults: ModelFaults,
    pub domain_types: BTreeMap<String, String>,
    pub consts: BTreeMap<String, ConstValue>,
    pub members: Vec<TopologyMember>,
    pub actors: BTreeMap<String, ActorSummary>,
    pub cf_bindings: Vec<CloudflareBinding>,
    pub invariants: Vec<String>,
    pub routes: Vec<RouteSpec>,
}

/// Complete validated deployment ready for code generation and simulation.
#[derive(Clone, Debug)]
pub struct Deployment {
    pub summary: DeploymentSummary,
    pub scotty_path: PathBuf,
    pub spock_path: PathBuf,
    pub spock_ast: spock::File,
    /// Unit variant constructor names (e.g. `Collecting`, `Commit`) from `.spock`.
    pub unit_variants: BTreeSet<String>,
    /// Payload variant constructor names (e.g. `Prepared`) from `.spock` or `receive` arms.
    pub payload_variants: BTreeMap<String, Vec<String>>,
}

/// Load, parse, link, and validate a `.scotty` file and its referenced `.spock` spec.
pub fn load_deployment(scotty_path: &Path) -> Result<Deployment, Vec<Diagnostic>> {
    let scotty_src = std::fs::read_to_string(scotty_path).map_err(|e| {
        vec![Diagnostic { message: format!("failed to read `{}`: {e}", scotty_path.display()) }]
    })?;
    let scotty_file = scotty_syntax::parse(&scotty_src).map_err(|e| {
        let (line, col) = scotty_syntax::line_col(&scotty_src, e.span.start);
        vec![Diagnostic {
            message: format!("{}:{line}:{col}: {}", scotty_path.display(), e.message),
        }]
    })?;

    if scotty_file.uses.len() != 1 {
        return Err(vec![Diagnostic {
            message: "expected exactly one `use <module>;` referencing a `.spock` specification"
                .to_string(),
        }]);
    }
    let module_name = &scotty_file.uses[0].module.text;
    let base_dir = scotty_path.parent().unwrap_or_else(|| Path::new("."));
    let spock_path = base_dir.join(format!("{module_name}.spock"));
    let spock_src = std::fs::read_to_string(&spock_path).map_err(|e| {
        vec![Diagnostic {
            message: format!(
                "failed to read Spock spec `{}` referenced by `use {module_name};`: {e}",
                spock_path.display()
            ),
        }]
    })?;

    let spock_ast = spock_syntax::parse(&spock_src).map_err(|d| {
        vec![Diagnostic { message: format!("{}: {}", spock_path.display(), d.message) }]
    })?;

    link(scotty_path, &spock_path, &scotty_file, spock_ast)
}

pub fn link(
    scotty_path: &Path,
    spock_path: &Path,
    scotty: &ScottyFile,
    spock_ast: spock::File,
) -> Result<Deployment, Vec<Diagnostic>> {
    let mut errors = Vec::new();

    // Index Spock items.
    let mut spock_atom_types: BTreeSet<String> = BTreeSet::new();
    let mut spock_consts: BTreeSet<String> = BTreeSet::new();
    let mut spock_structs: BTreeMap<String, &spock::StructItem> = BTreeMap::new();
    let mut spock_actors: BTreeMap<String, &spock::ActorItem> = BTreeMap::new();
    let mut spock_models: BTreeMap<String, &spock::ModelItem> = BTreeMap::new();
    let mut spock_impls: BTreeMap<String, Vec<&spock::FnItem>> = BTreeMap::new();
    let mut unit_variants: BTreeSet<String> = BTreeSet::new();
    let mut payload_variants: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // Built-in Spock Option / Result constructors.
    unit_variants.insert("None".to_string());
    payload_variants.insert("Some".to_string(), vec!["val".to_string()]);
    payload_variants.insert("Ok".to_string(), vec!["val".to_string()]);
    payload_variants.insert("Err".to_string(), vec!["err".to_string()]);

    // Detect `use [lib::]cloudflare::<service>` imports (e.g. `r2`, `kv`, `queue`, `alarm`, `d1`).
    let mut cf_use_aliases: BTreeMap<String, CloudflareService> = BTreeMap::new();

    for item in &spock_ast.items {
        match item {
            spock::Item::Use(u) => {
                if u.module.dirs.last().is_some_and(|d| d.text == "cloudflare") {
                    let svc = match u.module.file.text.as_str() {
                        "r2" => Some(CloudflareService::R2),
                        "kv" => Some(CloudflareService::Kv),
                        "queue" => Some(CloudflareService::Queue),
                        "alarm" => Some(CloudflareService::Alarm),
                        "d1" => Some(CloudflareService::D1),
                        _ => None,
                    };
                    if let Some(svc) = svc {
                        cf_use_aliases.insert(u.name().text.clone(), svc);
                    }
                }
            }
            spock::Item::Type(t) => match &t.def {
                spock::TypeDef::Atoms => {
                    spock_atom_types.insert(t.name.text.clone());
                }
                spock::TypeDef::Variant(ctors) => {
                    for c in ctors {
                        match &c.payload {
                            spock::Payload::None => {
                                unit_variants.insert(c.name.text.clone());
                            }
                            spock::Payload::Positional(tys) => {
                                let params =
                                    (0..tys.len()).map(|i| format!("arg{i}")).collect::<Vec<_>>();
                                payload_variants.insert(c.name.text.clone(), params);
                            }
                            spock::Payload::Named(fields) => {
                                let params =
                                    fields.iter().map(|f| f.name.text.clone()).collect::<Vec<_>>();
                                payload_variants.insert(c.name.text.clone(), params);
                            }
                        }
                    }
                }
                spock::TypeDef::Alias(_) => {}
            },
            spock::Item::Const(c) => {
                spock_consts.insert(c.name.text.clone());
            }
            spock::Item::Struct(s) => {
                spock_structs.insert(s.name.text.clone(), s);
            }
            spock::Item::Actor(a) => {
                spock_actors.insert(a.name.text.clone(), a);
            }
            spock::Item::Model(m) => {
                spock_models.insert(m.name.text.clone(), m);
            }
            spock::Item::Impl(imp) => {
                let entry = spock_impls.entry(imp.ty.text.clone()).or_default();
                for f in &imp.items {
                    entry.push(f);
                }
            }
            _ => {}
        }
    }

    // Validate domain type bindings.
    let mut domain_types = BTreeMap::new();
    for tb in &scotty.type_bindings {
        if !spock_atom_types.contains(&tb.name.text) {
            errors.push(Diagnostic {
                message: format!(
                    "type binding `{}` does not match any uninterpreted `type {};` in `{}`",
                    tb.name.text,
                    tb.name.text,
                    spock_path.display()
                ),
            });
        }
        domain_types.insert(tb.name.text.clone(), tb.target.text.clone());
    }
    for atom in &spock_atom_types {
        if !domain_types.contains_key(atom) {
            errors.push(Diagnostic {
                message: format!(
                    "Spock domain type `{atom}` is not bound in `.scotty` (add `type {atom} = String;`)"
                ),
            });
        }
    }

    // Validate const bindings.
    let mut consts = BTreeMap::new();
    for cb in &scotty.const_bindings {
        if !spock_consts.contains(&cb.name.text) {
            errors.push(Diagnostic {
                message: format!(
                    "const binding `{}` does not exist in `{}`",
                    cb.name.text,
                    spock_path.display()
                ),
            });
        }
        consts.insert(cb.name.text.clone(), cb.value.clone());
    }

    // Analyze actors and extract structural receive message interfaces.
    let mut actors = BTreeMap::new();
    for (name, actor) in &spock_actors {
        let mut messages: BTreeMap<String, Vec<String>> = BTreeMap::new();
        if let Some(loop_hook) = &actor.loop_body {
            collect_receive_messages_in_block(&loop_hook.body, &mut messages);
        }
        for m in &actor.methods {
            collect_receive_messages_in_block(&m.body, &mut messages);
        }
        for (variant, params) in &messages {
            if params.is_empty() {
                unit_variants.insert(variant.clone());
            } else {
                payload_variants.insert(variant.clone(), params.clone());
            }
        }
        let actions = actor
            .methods
            .iter()
            .filter(|m| m.kind == spock::FnKind::Action)
            .map(|m| m.name.text.clone())
            .collect::<Vec<_>>();
        let has_local_any = actor
            .loop_body
            .as_ref()
            .is_some_and(|h| block_has_local_nondet_any(&h.body));
        let state_type = type_expr_name(&actor.state).unwrap_or_else(|| "Unknown".to_string());
        actors.insert(
            name.clone(),
            ActorSummary {
                name: name.clone(),
                state_type,
                has_done: actor.done.is_some(),
                actions,
                messages,
                has_local_any,
            },
        );
    }

    // Validate topology struct.
    let topo = &scotty.app.topology;
    let mut topo_fields: BTreeMap<String, (String, MemberKind)> = BTreeMap::new();
    if let Some(s) = spock_structs.get(&topo.struct_name.text) {
        for f in &s.fields {
            if let Some((actor_name, kind)) = classify_actor_field(&f.ty, &spock_actors) {
                topo_fields.insert(f.name.text.clone(), (actor_name, kind));
            }
        }
    } else {
        errors.push(Diagnostic {
            message: format!(
                "topology struct `{}` not found in `{}`",
                topo.struct_name.text,
                spock_path.display()
            ),
        });
    }

    // Resolve linked Spock model (and inherited faults/invariants).
    let mut model_faults = ModelFaults::default();
    let mut model_name = None;
    if let Some(m_ident) = &topo.model {
        model_name = Some(m_ident.text.clone());
        if spock_models.contains_key(&m_ident.text) {
            model_faults = resolve_model_faults(&m_ident.text, &spock_models);
        } else {
            errors.push(Diagnostic {
                message: format!(
                    "model `{}` not found in `{}`",
                    m_ident.text,
                    spock_path.display()
                ),
            });
        }
    }

    // Resolve mailbox options.
    let mut mailbox = MailboxSpec::default();
    for opt in &topo.mailbox {
        match opt {
            MailboxOption::Ordered => mailbox.ordering = Ordering::Ordered,
            MailboxOption::Selective => mailbox.ordering = Ordering::Selective,
            MailboxOption::Unordered => mailbox.ordering = Ordering::Unordered,
            MailboxOption::RepeatsAllowed => mailbox.multiplicity = Multiplicity::RepeatsAllowed,
            MailboxOption::Deduplicated => mailbox.multiplicity = Multiplicity::Deduplicated,
            MailboxOption::Ephemeral => mailbox.durability = Durability::Ephemeral,
            MailboxOption::Durable => mailbox.durability = Durability::Durable,
            MailboxOption::Cap(n) => mailbox.cap = Some(*n),
        }
    }

    // Validate durable_object declarations against topology fields & crash contract.
    let mut members = Vec::new();
    let mut bound_fields = BTreeSet::new();
    for do_decl in &topo.durable_objects {
        bound_fields.insert(do_decl.field.text.clone());
        let Some((expected_actor, kind)) = topo_fields.get(&do_decl.field.text) else {
            errors.push(Diagnostic {
                message: format!(
                    "durable_object `{}` is not an actor field on `struct {}`",
                    do_decl.field.text, topo.struct_name.text
                ),
            });
            continue;
        };
        if expected_actor != &do_decl.actor.text {
            errors.push(Diagnostic {
                message: format!(
                    "durable_object `{}` binds actor `{}`, but `{}.{}` has actor type `{expected_actor}`",
                    do_decl.field.text,
                    do_decl.actor.text,
                    topo.struct_name.text,
                    do_decl.field.text
                ),
            });
        }
        if do_decl.state_storage == StateStorage::Volatile && !model_faults.crash {
            errors.push(Diagnostic {
                message: format!(
                    "durable_object `{}` uses `state = volatile`, which requires `faults = [crash]` on the linked Spock model `{}`",
                    do_decl.field.text,
                    model_name.as_deref().unwrap_or("<none>")
                ),
            });
        }

        if let Some(actor_summary) = actors.get(&do_decl.actor.text) {
            for auto_act in &do_decl.autos {
                if !actor_summary.actions.contains(&auto_act.text) {
                    errors.push(Diagnostic {
                        message: format!(
                            "`auto {}` on `{}` does not match any `action` on `actor {}`",
                            auto_act.text, do_decl.field.text, do_decl.actor.text
                        ),
                    });
                }
            }
            for t in &do_decl.timeouts {
                if !actor_summary.actions.contains(&t.action.text) {
                    errors.push(Diagnostic {
                        message: format!(
                            "`timeout -> {}` on `{}` does not match any `action` on `actor {}`",
                            t.action.text, do_decl.field.text, do_decl.actor.text
                        ),
                    });
                }
            }
            for after in &do_decl.afters {
                if !actor_summary.actions.contains(&after.action.text) {
                    errors.push(Diagnostic {
                        message: format!(
                            "`after {}` on `{}` does not match any `action` on `actor {}`",
                            after.action.text, do_decl.field.text, do_decl.actor.text
                        ),
                    });
                }
            }
            for bcast in &do_decl.broadcasts {
                if !actor_summary.actions.contains(&bcast.text) {
                    errors.push(Diagnostic {
                        message: format!(
                            "`broadcast on [{}]` on `{}` does not match any `action` on `actor {}`",
                            bcast.text, do_decl.field.text, do_decl.actor.text
                        ),
                    });
                }
            }
        }

        members.push(TopologyMember {
            field_name: do_decl.field.text.clone(),
            actor_name: do_decl.actor.text.clone(),
            do_binding: to_upper_snake(&do_decl.actor.text),
            kind: kind.clone(),
            state_storage: do_decl.state_storage,
            autos: do_decl.autos.iter().map(|a| a.text.clone()).collect(),
            timeouts: do_decl.timeouts.clone(),
            decide_hook: do_decl.decide.clone(),
            after_hooks: do_decl
                .afters
                .iter()
                .map(|a| (a.action.text.clone(), a.hook.clone()))
                .collect(),
            broadcasts: do_decl.broadcasts.iter().map(|b| b.text.clone()).collect(),
        });
    }

    for field in topo_fields.keys() {
        if !bound_fields.contains(field) {
            errors.push(Diagnostic {
                message: format!(
                    "actor field `{}.{field}` is missing a `durable_object {field}(...)` declaration",
                    topo.struct_name.text
                ),
            });
        }
    }

    // Validate routes.
    let mut routes = Vec::new();
    for r in &scotty.app.routes {
        if r.target.topology.text != topo.struct_name.text {
            errors.push(Diagnostic {
                message: format!(
                    "route `{}` targets topology `{}`, expected `{}`",
                    r.path, r.target.topology.text, topo.struct_name.text
                ),
            });
        }
        let path_params = extract_path_params(&r.path);
        if let Some(scope_arg) = &r.target.scope_arg
            && !path_params.contains(&scope_arg.text)
        {
            errors.push(Diagnostic {
                message: format!(
                    "route `{}` uses scope parameter `{}` which is not present as `:{}` in the path",
                    r.path, scope_arg.text, scope_arg.text
                ),
            });
        }
        match &r.target.call {
            RouteCall::WebSocket { field, .. } => {
                if !topo_fields.contains_key(&field.text) {
                    errors.push(Diagnostic {
                        message: format!(
                            "WebSocket route `{}` references unknown topology field `{}`",
                            r.path, field.text
                        ),
                    });
                }
            }
            RouteCall::ActorAction { field, action, args, .. } => {
                if let Some((actor_name, _)) = topo_fields.get(&field.text) {
                    if let Some(actor_summary) = actors.get(actor_name)
                        && !actor_summary.actions.contains(&action.text)
                    {
                        errors.push(Diagnostic {
                            message: format!(
                                "route `{}` calls `{}.{}`, which is not an `action` on `actor {actor_name}`",
                                r.path, field.text, action.text
                            ),
                        });
                    }
                } else {
                    errors.push(Diagnostic {
                        message: format!(
                            "route `{}` references unknown topology field `{}`",
                            r.path, field.text
                        ),
                    });
                }
                for arg in args {
                    if let RouteArg::Param(p) = arg
                        && !path_params.contains(&p.text)
                    {
                        errors.push(Diagnostic {
                            message: format!(
                                "route `{}` references path param `{}` which is not in `{}`",
                                r.path, p.text, r.path
                            ),
                        });
                    }
                }
            }
            RouteCall::Start { .. } | RouteCall::State => {}
        }
        routes.push(RouteSpec {
            method: r.method,
            path: r.path.clone(),
            scope_param: r.target.scope_arg.as_ref().map(|i| i.text.clone()),
            call: r.target.call.clone(),
        });
    }

    // Resolve invariants declared on the linked Spock model (falling back to all `fn(self) -> Bool`).
    let model_invariants = model_name
        .as_deref()
        .map(|m| resolve_model_invariants(m, &spock_models))
        .unwrap_or_default();
    let invariants = spock_impls
        .get(&topo.struct_name.text)
        .map(|fns| {
            fns.iter()
                .filter(|f| {
                    f.kind == spock::FnKind::Fn
                        && f.self_param.is_some()
                        && f.params.is_empty()
                        && (model_invariants.is_empty() || model_invariants.contains(&f.name.text))
                })
                .map(|f| f.name.text.clone())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    // Detect Cloudflare stdlib bindings on actor state structs (`blobs: r2::R2`, `index: kv::KV`, etc.).
    let worker_name = to_kebab_case(&scotty.app.name.text);
    let mut cf_bindings = Vec::new();
    for (actor_name, actor) in &spock_actors {
        if let Some(state_name) = type_expr_name(&actor.state)
            && let Some(state_struct) = spock_structs.get(&state_name)
        {
            for field in &state_struct.fields {
                if let Some(svc) = classify_cf_field(&field.ty, &cf_use_aliases) {
                    cf_bindings.push(CloudflareBinding {
                        actor_name: actor_name.clone(),
                        state_field: field.name.text.clone(),
                        service: svc,
                        env_binding: to_upper_snake(&field.name.text),
                        resource_name: format!(
                            "{}-{}",
                            worker_name,
                            to_kebab_case(&field.name.text)
                        ),
                    });
                }
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    let summary = DeploymentSummary {
        app_name: scotty.app.name.text.clone(),
        worker_name,
        spock_file: spock_path.display().to_string(),
        domain: scotty.app.domain.clone(),
        access_required: scotty.app.access == AccessPolicy::Required,
        topology_struct: topo.struct_name.text.clone(),
        scope_param: topo.scope_param.as_ref().map(|(p, _)| p.text.clone()),
        model_name,
        mailbox,
        model_faults,
        domain_types,
        consts,
        members,
        actors,
        cf_bindings,
        invariants,
        routes,
    };

    Ok(Deployment {
        summary,
        scotty_path: scotty_path.to_path_buf(),
        spock_path: spock_path.to_path_buf(),
        spock_ast,
        unit_variants,
        payload_variants,
    })
}

fn classify_cf_field(
    ty: &spock::TypeExpr,
    aliases: &BTreeMap<String, CloudflareService>,
) -> Option<CloudflareService> {
    if let spock::TypeExprKind::Path(path, _) = &ty.kind
        && path.segments.len() >= 2
    {
        let module_alias = &path.segments[path.segments.len() - 2].text;
        let type_name = &path.segments[path.segments.len() - 1].text;
        if let Some(&svc) = aliases.get(module_alias) {
            let matches = matches!(
                (svc, type_name.as_str()),
                (CloudflareService::R2, "R2")
                    | (CloudflareService::Kv, "KV")
                    | (CloudflareService::Queue, "Queue")
                    | (CloudflareService::Alarm, "Alarm")
                    | (CloudflareService::D1, "D1")
            );
            if matches {
                return Some(svc);
            }
        }
    }
    None
}

fn classify_actor_field(
    ty: &spock::TypeExpr,
    actors: &BTreeMap<String, &spock::ActorItem>,
) -> Option<(String, MemberKind)> {
    match &ty.kind {
        spock::TypeExprKind::Path(path, args) => {
            let name = path.last().text.as_str();
            if args.is_empty() && actors.contains_key(name) {
                Some((name.to_string(), MemberKind::Singleton))
            } else if name == "Map" && args.len() == 2 {
                let id_ty = type_expr_name(&args[0])?;
                let val_ty = type_expr_name(&args[1])?;
                if actors.contains_key(&val_ty) {
                    Some((val_ty, MemberKind::Pool { id_type: id_ty }))
                } else {
                    None
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

fn type_expr_name(ty: &spock::TypeExpr) -> Option<String> {
    match &ty.kind {
        spock::TypeExprKind::Path(p, _) => Some(p.last().text.clone()),
        _ => None,
    }
}

fn collect_receive_messages_in_block(
    block: &spock::Block,
    out: &mut BTreeMap<String, Vec<String>>,
) {
    for stmt in &block.stmts {
        match stmt {
            spock::Stmt::Let { value, .. } => collect_receive_messages_in_expr(value, out),
            spock::Stmt::Require { cond, .. } => collect_receive_messages_in_expr(cond, out),
            spock::Stmt::RequireLet { value, .. } => collect_receive_messages_in_expr(value, out),
            spock::Stmt::Send { target, msg, .. } => {
                collect_receive_messages_in_expr(target, out);
                collect_receive_messages_in_expr(msg, out);
            }
            spock::Stmt::SendAll { targets, msg, .. } => {
                collect_receive_messages_in_expr(targets, out);
                collect_receive_messages_in_expr(msg, out);
            }
        }
    }
    collect_receive_messages_in_expr(&block.tail, out);
}

fn collect_receive_messages_in_expr(expr: &spock::Expr, out: &mut BTreeMap<String, Vec<String>>) {
    match &expr.kind {
        spock::ExprKind::Receive { arms } => {
            for arm in arms {
                let params = arm.params.iter().map(|p| p.name.text.clone()).collect::<Vec<_>>();
                out.entry(arm.name.text.clone()).or_insert(params);
                if let Some(g) = &arm.guard {
                    collect_receive_messages_in_expr(g, out);
                }
                collect_receive_messages_in_expr(&arm.body, out);
            }
        }
        spock::ExprKind::If { cond, then, otherwise } => {
            collect_receive_messages_in_expr(cond, out);
            collect_receive_messages_in_block(then, out);
            if let Some(o) = otherwise {
                collect_receive_messages_in_expr(o, out);
            }
        }
        spock::ExprKind::Block(b) => collect_receive_messages_in_block(b, out),
        spock::ExprKind::Any { body, .. } => match body {
            spock::AnyBody::Arms(arms) => {
                for a in arms {
                    collect_receive_messages_in_expr(a, out);
                }
            }
            spock::AnyBody::Block(b) => collect_receive_messages_in_block(b, out),
        },
        spock::ExprKind::Match { scrutinee, arms } => {
            collect_receive_messages_in_expr(scrutinee, out);
            for a in arms {
                collect_receive_messages_in_expr(&a.body, out);
            }
        }
        _ => {}
    }
}

/// Returns true if the `loop` contains a nondeterministic `any` arm that is neither a `receive`
/// block nor a direct `self.<action>(...)` call (e.g., ResourceManager choosing prepare vs abort).
fn block_has_local_nondet_any(block: &spock::Block) -> bool {
    expr_has_local_nondet_any(&block.tail)
}

fn expr_has_local_nondet_any(expr: &spock::Expr) -> bool {
    match &expr.kind {
        spock::ExprKind::Any { binders, body } => match body {
            spock::AnyBody::Arms(arms) if binders.is_empty() => arms.iter().any(|arm| {
                !matches!(
                    &arm.kind,
                    spock::ExprKind::Receive { .. }
                        | spock::ExprKind::Method { .. }
                        | spock::ExprKind::Any { .. }
                )
            }),
            _ => false,
        },
        spock::ExprKind::If { then, otherwise, .. } => {
            block_has_local_nondet_any(then)
                || otherwise.as_deref().is_some_and(expr_has_local_nondet_any)
        }
        spock::ExprKind::Block(b) => block_has_local_nondet_any(b),
        _ => false,
    }
}

fn resolve_model_invariants(
    name: &str,
    models: &BTreeMap<String, &spock::ModelItem>,
) -> BTreeSet<String> {
    let mut visited = BTreeSet::new();
    resolve_model_invariants_rec(name, models, &mut visited)
}

fn resolve_model_invariants_rec(
    name: &str,
    models: &BTreeMap<String, &spock::ModelItem>,
    visited: &mut BTreeSet<String>,
) -> BTreeSet<String> {
    if !visited.insert(name.to_string()) {
        return BTreeSet::new();
    }
    let Some(m) = models.get(name) else {
        return BTreeSet::new();
    };
    let mut invs = m
        .base
        .as_ref()
        .map(|b| resolve_model_invariants_rec(&b.text, models, visited))
        .unwrap_or_default();

    for entry in &m.entries {
        if let spock::ModelEntry::Set { key, value, .. } = entry
            && key.text == "invariants"
            && let spock::ExprKind::Seq(items) = &value.kind
        {
            invs.clear();
            for item in items {
                if let spock::ExprKind::Path(p) = &item.kind {
                    invs.insert(p.last().text.clone());
                }
            }
        }
    }
    invs
}

fn resolve_model_faults(
    name: &str,
    models: &BTreeMap<String, &spock::ModelItem>,
) -> ModelFaults {
    let mut visited = BTreeSet::new();
    resolve_model_faults_rec(name, models, &mut visited)
}

fn resolve_model_faults_rec(
    name: &str,
    models: &BTreeMap<String, &spock::ModelItem>,
    visited: &mut BTreeSet<String>,
) -> ModelFaults {
    if !visited.insert(name.to_string()) {
        return ModelFaults::default();
    }
    let Some(m) = models.get(name) else {
        return ModelFaults::default();
    };
    let mut faults = m
        .base
        .as_ref()
        .map(|b| resolve_model_faults_rec(&b.text, models, visited))
        .unwrap_or_default();

    for entry in &m.entries {
        if let spock::ModelEntry::Set { key, value, .. } = entry
            && key.text == "faults"
            && let spock::ExprKind::Seq(items) = &value.kind
        {
            faults = ModelFaults::default();
            for item in items {
                if let spock::ExprKind::Path(p) = &item.kind {
                    match p.last().text.as_str() {
                        "drop" => faults.drop = true,
                        "duplicate" => faults.duplicate = true,
                        "reorder" => faults.reorder = true,
                        "crash" => faults.crash = true,
                        _ => {}
                    }
                }
            }
        }
    }
    faults
}

fn extract_path_params(path: &str) -> BTreeSet<String> {
    path.split('/')
        .filter_map(|seg| seg.strip_prefix(':').map(ToOwned::to_owned))
        .collect()
}

fn to_upper_snake(name: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_uppercase()
            && i > 0
            && (chars[i - 1].is_lowercase()
                || (i + 1 < chars.len() && chars[i + 1].is_lowercase()))
        {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
    }
    out
}

fn to_kebab_case(name: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_uppercase()
            && i > 0
            && (chars[i - 1].is_lowercase()
                || (i + 1 < chars.len() && chars[i + 1].is_lowercase()))
        {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_two_phase_example() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/two_phase.scotty");
        let dep = load_deployment(&path).expect("two_phase.scotty should link cleanly");
        assert_eq!(dep.summary.worker_name, "two-phase-app");
        assert_eq!(dep.summary.members.len(), 2);
        assert_eq!(dep.summary.actors["TM"].messages.len(), 1);
        assert_eq!(dep.summary.actors["ResourceManager"].messages.len(), 2);
        assert!(dep.summary.actors["ResourceManager"].has_local_any);
        assert_eq!(dep.summary.invariants, vec!["consistent"]);
    }

    #[test]
    fn links_chat_example() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/chat.scotty");
        let dep = load_deployment(&path).expect("chat.scotty should link cleanly");
        assert_eq!(dep.summary.worker_name, "chat-app");
        assert_eq!(dep.summary.members.len(), 1);
        assert_eq!(dep.summary.members[0].broadcasts, vec!["join", "leave", "post", "kick"]);
        assert_eq!(dep.summary.invariants, vec!["messages_bounded"]);
    }

    #[test]
    fn rejects_volatile_state_without_crash_fault_model() {
        let spock_src = include_str!("../../../examples/two_phase.spock");
        let scotty_src = r#"
            use two_phase;
            type RM = String;
            app BadApp {
                domain = "bad.example.com";
                access = required;
                topology TwoPhase[tx_id: String] {
                    model = durable_object;
                    durable_object tm(TM) { state = volatile; }
                    durable_object rms(ResourceManager) { state = sqlite; }
                }
            }
        "#;
        let sf = scotty_syntax::parse(scotty_src).unwrap();
        let sp = spock_syntax::parse(spock_src).unwrap();
        let err = link(Path::new("bad.scotty"), Path::new("two_phase.spock"), &sf, sp)
            .expect_err("volatile state without crash fault should fail");
        assert!(err.iter().any(|d| d.message.contains("state = volatile")));
    }
}
