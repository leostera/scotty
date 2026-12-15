use serde::Serialize;

use crate::Span;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ident {
    pub text: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScottyFile {
    pub uses: Vec<UseDecl>,
    pub type_bindings: Vec<TypeBinding>,
    pub const_bindings: Vec<ConstBinding>,
    pub app: AppDecl,
}

/// `use two_phase;`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UseDecl {
    pub module: Ident,
    pub span: Span,
}

/// `type RM = String;`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TypeBinding {
    pub name: Ident,
    pub target: Ident,
    pub span: Span,
}

/// `const MAX_MSGS = 10000;`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ConstBinding {
    pub name: Ident,
    pub value: ConstValue,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum ConstValue {
    Int(i64),
    Bool(bool),
    Str(String),
}

/// `app TwoPhaseApp { ... }`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AppDecl {
    pub name: Ident,
    pub domain: Option<DomainSpec>,
    pub access: AccessPolicy,
    pub topology: TopologyDecl,
    pub routes: Vec<RouteDecl>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum DomainSpec {
    Env(String, Span),
    Literal(String, Span),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum AccessPolicy {
    Required,
    None,
}

/// `topology TwoPhase[tx_id: String] { ... }`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TopologyDecl {
    pub struct_name: Ident,
    pub scope_param: Option<(Ident, Ident)>,
    pub model: Option<Ident>,
    pub mailbox: Vec<MailboxOption>,
    pub durable_objects: Vec<DurableObjectDecl>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum MailboxOption {
    Ordered,
    Selective,
    Unordered,
    RepeatsAllowed,
    Deduplicated,
    Ephemeral,
    Durable,
    Cap(u64),
}

/// `durable_object tm(TM) { ... }`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DurableObjectDecl {
    pub field: Ident,
    pub actor: Ident,
    pub state_storage: StateStorage,
    pub autos: Vec<Ident>,
    pub timeouts: Vec<TimeoutRule>,
    pub decide: Option<JsHook>,
    pub afters: Vec<AfterHook>,
    pub broadcasts: Vec<Ident>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum StateStorage {
    Sqlite,
    Volatile,
}

/// `timeout 30s -> abort;`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TimeoutRule {
    pub duration_ms: u64,
    pub action: Ident,
    pub span: Span,
}

/// `decide from "./hooks.mjs" as decideFn;`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JsHook {
    pub module_path: String,
    pub export_name: Ident,
    pub span: Span,
}

/// `after join from "./hooks.mjs" as onJoin;`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AfterHook {
    pub action: Ident,
    pub hook: JsHook,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Delete,
    Ws,
}

impl HttpMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            HttpMethod::Get => "GET",
            HttpMethod::Post => "POST",
            HttpMethod::Put => "PUT",
            HttpMethod::Delete => "DELETE",
            HttpMethod::Ws => "WS",
        }
    }
}

/// `route POST "/tx/:tx_id/abort" -> TwoPhase[tx_id].tm.abort();`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RouteDecl {
    pub method: HttpMethod,
    pub path: String,
    pub target: RouteTarget,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RouteTarget {
    pub topology: Ident,
    pub scope_arg: Option<Ident>,
    pub call: RouteCall,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum RouteCall {
    /// `TwoPhase[tx_id].start(body.rms)`
    Start { members_arg: Option<RouteArg> },
    /// `TwoPhase[tx_id].state()`
    State,
    /// `Chat[room_id].room` or `TwoPhase[tx_id].rms[rm]` (WebSocket upgrade)
    WebSocket { field: Ident, member_key: Option<RouteArg> },
    /// `TwoPhase[tx_id].tm.abort()` or `TwoPhase[tx_id].rms[rm].prepare()`
    ActorAction {
        field: Ident,
        member_key: Option<RouteArg>,
        action: Ident,
        args: Vec<RouteArg>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum RouteArg {
    /// `body.user`
    BodyField(Ident),
    /// `params.rm` or bare route param `rm`
    Param(Ident),
    /// `auth.user`
    AuthField(Ident),
    /// literal string / int / bool
    Literal(ConstValue),
}
