//! Generates a zero-dependency, spec-driven CLI (`bin/cli.mjs`) from any [`Deployment`].
//! Every command, flag, and interactive WebSocket REPL action is derived directly from the
//! `.spock` actor actions and `.scotty` routes.

use scotty_ir::{Deployment, MemberKind};
use scotty_syntax::ast::{HttpMethod, RouteArg, RouteCall};
use spock_syntax::ast as spock;

pub fn emit_cli_mjs(dep: &Deployment) -> String {
    // Build a compact JSON metadata descriptor embedded in `bin/cli.mjs`.
    let mut actor_action_params: serde_json::Map<String, serde_json::Value> =
        serde_json::Map::new();
    for item in &dep.spock_ast.items {
        if let spock::Item::Actor(a) = item {
            let mut act_map = serde_json::Map::new();
            for m in &a.methods {
                if m.kind == spock::FnKind::Action {
                    let params: Vec<serde_json::Value> = m
                        .params
                        .iter()
                        .map(|p| {
                            let ty = match &p.ty.kind {
                                spock::TypeExprKind::Path(path, _) => path.last().text.clone(),
                                _ => "String".to_string(),
                            };
                            serde_json::json!({ "name": p.name.text, "type": ty })
                        })
                        .collect();
                    act_map.insert(m.name.text.clone(), serde_json::Value::Array(params));
                }
            }
            actor_action_params.insert(a.name.text.clone(), serde_json::Value::Object(act_map));
        }
    }

    let mut routes_meta = Vec::new();
    for r in &dep.summary.routes {
        let path_params: Vec<String> = r
            .path
            .split('/')
            .filter_map(|s| s.strip_prefix(':').map(ToOwned::to_owned))
            .collect();
        let entry = match &r.call {
            RouteCall::Start { members_arg } => {
                let members_field = match members_arg {
                    Some(RouteArg::BodyField(f)) => Some(f.text.clone()),
                    _ => None,
                };
                serde_json::json!({
                    "kind": "start",
                    "method": r.method.as_str(),
                    "path": r.path,
                    "pathParams": path_params,
                    "scopeParam": r.scope_param,
                    "membersField": members_field,
                })
            }
            RouteCall::State => serde_json::json!({
                "kind": "state",
                "method": r.method.as_str(),
                "path": r.path,
                "pathParams": path_params,
                "scopeParam": r.scope_param,
            }),
            RouteCall::WebSocket { field, .. } => {
                let actor_name = dep
                    .summary
                    .members
                    .iter()
                    .find(|m| m.field_name == field.text)
                    .map(|m| m.actor_name.clone())
                    .unwrap_or_default();
                serde_json::json!({
                    "kind": "ws",
                    "method": "WS",
                    "path": r.path,
                    "pathParams": path_params,
                    "scopeParam": r.scope_param,
                    "field": field.text,
                    "actor": actor_name,
                })
            }
            RouteCall::ActorAction { field, action, args, .. } => {
                let body_fields: Vec<String> = args
                    .iter()
                    .filter_map(|a| match a {
                        RouteArg::BodyField(f) => Some(f.text.clone()),
                        _ => None,
                    })
                    .collect();
                let actor_name = dep
                    .summary
                    .members
                    .iter()
                    .find(|m| m.field_name == field.text)
                    .map(|m| m.actor_name.clone())
                    .unwrap_or_default();
                serde_json::json!({
                    "kind": "action",
                    "method": match r.method { HttpMethod::Ws => "GET", m => m.as_str() },
                    "path": r.path,
                    "pathParams": path_params,
                    "scopeParam": r.scope_param,
                    "field": field.text,
                    "actor": actor_name,
                    "action": action.text,
                    "bodyFields": body_fields,
                })
            }
        };
        routes_meta.push(entry);
    }

    let domain_types: Vec<String> = dep.summary.domain_types.keys().cloned().collect();
    let pool_id_type = dep.summary.members.iter().find_map(|m| match &m.kind {
        MemberKind::Pool { id_type } => Some(id_type.clone()),
        MemberKind::Singleton => None,
    });

    let meta = serde_json::json!({
        "appName": dep.summary.app_name,
        "workerName": dep.summary.worker_name,
        "topology": dep.summary.topology_struct,
        "scopeParam": dep.summary.scope_param,
        "accessRequired": dep.summary.access_required,
        "domainTypes": domain_types,
        "poolIdType": pool_id_type,
        "actorActions": actor_action_params,
        "routes": routes_meta,
    });

    let meta_json = serde_json::to_string_pretty(&meta).expect("cli meta json");

    format!(
        r#"#!/usr/bin/env node
// Generated by scotty (RFD0001) — spec-driven CLI for {app_name}.
// Works against a live Cloudflare Worker (`--url https://...` / `cf dev`)
// OR completely locally in-process via `--sim` (ScottySim).

import {{ execFileSync, spawnSync }} from "node:child_process";
import * as readline from "node:readline";
import worker, {{ ACTOR_CLASSES, TOPOLOGY, INVARIANTS, CF_BINDINGS }} from "../src/index.mjs";
import {{ ScottySim }} from "../src/runtime.mjs";

const META = {meta_json};

function toFlag(name) {{
  return name.replace(/_/g, "-");
}}

function parseArgs(argv) {{
  const positional = [];
  const flags = {{}};
  for (let i = 0; i < argv.length; i++) {{
    const tok = argv[i];
    if (tok === "--") {{
      continue;
    }} else if (tok === "-h" || tok === "--help") {{
      flags.help = true;
    }} else if (tok === "--json") {{
      flags.json = true;
    }} else if (tok === "--sim") {{
      flags.sim = true;
    }} else if (tok.length > 2 && tok.startsWith("--")) {{
      const eq = tok.indexOf("=");
      if (eq !== -1) {{
        const k = tok.slice(2, eq).replace(/-/g, "_");
        flags[k] = tok.slice(eq + 1);
      }} else {{
        const k = tok.slice(2).replace(/-/g, "_");
        const next = argv[i + 1];
        if (next !== undefined && !next.startsWith("--")) {{
          flags[k] = next;
          i++;
        }} else {{
          flags[k] = true;
        }}
      }}
    }} else {{
      positional.push(tok);
    }}
  }}
  return {{ positional, flags }};
}}

function printHelp() {{
  console.log(`${{META.appName}} (${{META.workerName}}) — generated Scotty CLI`);
  console.log("");
  console.log("Global options:");
  console.log("  --url <URL>          Target Worker URL (default: $SCOTTY_URL or http://localhost:5173)");
  console.log("  --access-jwt <JWT>   Cloudflare Access JWT (default: $SCOTTY_ACCESS_JWT or cloudflared)");
  console.log("  --sim                Run locally in-process using ScottySim (no server required)");
  console.log("  --json               Emit raw JSON responses");
  console.log("  -h, --help           Show this help");
  console.log("");
  console.log("Commands (derived from .spock + .scotty):");
  for (const r of META.routes) {{
    const pFlags = r.pathParams.map((p) => `--${{toFlag(p)}} <${{p}}>`).join(" ");
    if (r.kind === "start") {{
      const mFlag = r.membersField ? ` --${{toFlag(r.membersField)}} a,b,c` : "";
      console.log(`  start ${{pFlags}}${{mFlag}}`.trimEnd());
    }} else if (r.kind === "state") {{
      console.log(`  state ${{pFlags}}`.trimEnd());
    }} else if (r.kind === "action") {{
      const bFlags = r.bodyFields.map((f) => `--${{toFlag(f)}} <${{f}}>`).join(" ");
      console.log(`  ${{`${{r.field}} ${{r.action}} ${{pFlags}} ${{bFlags}}`.replace(/\s+/g, " ").trim()}}`);
    }} else if (r.kind === "ws") {{
      const acts = Object.entries(META.actorActions[r.actor] || {{}})
        .map(([name, ps]) => `${{name}}(${{ps.map((p) => p.name).join(", ")}})`)
        .join(", ");
      console.log(`  ws ${{r.field}} ${{pFlags}}   # interactive WS REPL: ${{acts}}`.trimEnd());
    }}
  }}
}}

function resolveAccessJwt(url, flags) {{
  if (flags.access_jwt) return String(flags.access_jwt);
  if (process.env.SCOTTY_ACCESS_JWT) return process.env.SCOTTY_ACCESS_JWT;
  if (url.startsWith("https://")) {{
    const origin = new URL(url).origin;
    try {{
      const tok = execFileSync("cloudflared", ["access", "token", `-app=${{origin}}`], {{
        encoding: "utf8",
        stdio: ["ignore", "pipe", "ignore"],
      }}).trim();
      if (tok && tok.split(".").length === 3) return tok;
    }} catch {{
      // cloudflared unavailable or not logged in yet
    }}
  }}
  return null;
}}

function tryCloudflaredLogin(url) {{
  const origin = new URL(url).origin;
  const res = spawnSync("cloudflared", ["access", "login", origin], {{
    stdio: ["inherit", "ignore", "inherit"],
  }});
  if (res.status !== 0) return null;
  try {{
    const tok = execFileSync("cloudflared", ["access", "token", `-app=${{origin}}`], {{
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    }}).trim();
    return tok && tok.split(".").length === 3 ? tok : null;
  }} catch {{
    return null;
  }}
}}

function buildAuthHeaders(baseUrl, flags, jwtOverride = null) {{
  const headers = {{}};
  if (process.env.CF_ACCESS_CLIENT_ID && process.env.CF_ACCESS_CLIENT_SECRET) {{
    headers["CF-Access-Client-Id"] = process.env.CF_ACCESS_CLIENT_ID.trim();
    headers["CF-Access-Client-Secret"] = process.env.CF_ACCESS_CLIENT_SECRET.trim();
  }}
  const jwt = jwtOverride || resolveAccessJwt(baseUrl, flags);
  if (jwt) {{
    headers["Cf-Access-Jwt-Assertion"] = jwt;
    headers["cf-access-token"] = jwt;
    headers["Cookie"] = `CF_Authorization=${{jwt}}`;
  }}
  return {{ headers, jwt }};
}}

function isAccessRedirect(resp) {{
  if (resp.status !== 302 && resp.status !== 303 && resp.status !== 401 && resp.status !== 403) {{
    return false;
  }}
  const loc = resp.headers.get("location") || "";
  const www = resp.headers.get("www-authenticate") || "";
  return loc.includes("cloudflareaccess.com") || loc.includes("/cdn-cgi/access/login") || www.includes("Cloudflare-Access");
}}

function buildPath(pattern, pathParams, flags) {{
  let out = pattern;
  for (const p of pathParams) {{
    const val = flags[p];
    if (val === undefined || val === true || val === "") {{
      throw new Error(`missing required flag --${{toFlag(p)}} <${{p}}>`);
    }}
    out = out.replace(`:${{p}}`, encodeURIComponent(String(val)));
  }}
  return out;
}}

function makeSim() {{
  const domainSamples = {{}};
  for (const ty of META.domainTypes) {{
    const p = ty.toLowerCase();
    domainSamples[ty] = [`${{p}}1`, `${{p}}2`, `${{p}}3`];
  }}
  return new ScottySim({{
    classes: ACTOR_CLASSES,
    topology: TOPOLOGY,
    invariants: INVARIANTS,
    cfBindings: CF_BINDINGS,
    domainSamples,
    seed: 1,
    manualFlush: false,
    bypassAccess: true,
  }});
}}

async function runHttpRoute(route, flags) {{
  const baseUrl = String(flags.url || process.env.SCOTTY_URL || "http://localhost:5173").replace(/\/+$/, "");
  const pathname = buildPath(route.path, route.pathParams, flags);
  const fullUrl = `${{baseUrl}}${{pathname}}`;

  let {{ headers: authHeaders, jwt }} = flags.sim
    ? {{ headers: {{}}, jwt: null }}
    : buildAuthHeaders(baseUrl, flags);
  if (META.accessRequired && !flags.sim && !jwt && !authHeaders["CF-Access-Client-Id"]) {{
    if (baseUrl.startsWith("https://") && process.stdin.isTTY) {{
      const fresh = tryCloudflaredLogin(baseUrl);
      if (fresh) {{
        ({{ headers: authHeaders, jwt }} = buildAuthHeaders(baseUrl, flags, fresh));
      }}
    }}
    if (!jwt && !authHeaders["CF-Access-Client-Id"]) {{
      const origin = baseUrl.startsWith("http") ? new URL(baseUrl).origin : baseUrl;
      throw new Error(
        `this app requires Cloudflare Access. Run \`cloudflared access login ${{origin}}\`, pass --access-jwt <token>, set $SCOTTY_ACCESS_JWT, or use --sim.`,
      );
    }}
  }}
  const headers = {{ "content-type": "application/json", ...authHeaders }};

  let bodyObj = undefined;
  if (route.kind === "start" && route.membersField) {{
    const raw = flags[route.membersField];
    const list =
      typeof raw === "string"
        ? raw.startsWith("[")
          ? JSON.parse(raw)
          : raw.split(",").map((s) => s.trim()).filter(Boolean)
        : [];
    bodyObj = {{ [route.membersField]: list }};
  }} else if (route.kind === "action") {{
    bodyObj = {{}};
    for (const f of route.bodyFields) {{
      if (flags[f] === undefined) {{
        throw new Error(`missing required flag --${{toFlag(f)}} <${{f}}>`);
      }}
      bodyObj[f] = flags[f];
    }}
  }}

  const makeInit = (hdrs) => ({{
    method: route.method,
    headers: hdrs,
    redirect: "manual",
    ...(bodyObj !== undefined ? {{ body: JSON.stringify(bodyObj) }} : {{}}),
  }});

  let resp;
  if (flags.sim) {{
    const sim = makeSim();
    resp = await worker.fetch(new Request(fullUrl, makeInit(headers)), sim.env);
  }} else {{
    resp = await fetch(fullUrl, makeInit(headers));
    if (isAccessRedirect(resp)) {{
      const origin = new URL(baseUrl).origin;
      if (process.stdin.isTTY) {{
        console.error(`Cloudflare Access login required for ${{origin}}; opening cloudflared...`);
        const fresh = tryCloudflaredLogin(baseUrl);
        if (fresh) {{
          const {{ headers: retryAuth }} = buildAuthHeaders(baseUrl, flags, fresh);
          resp = await fetch(fullUrl, makeInit({{ "content-type": "application/json", ...retryAuth }}));
        }}
      }}
      if (isAccessRedirect(resp)) {{
        throw new Error(
          `Cloudflare Access authentication required for ${{origin}}. Run: cloudflared access login ${{origin}}`,
        );
      }}
    }}
  }}

  const text = await resp.text();
  let parsed = null;
  try {{
    parsed = JSON.parse(text);
  }} catch {{
    // non-json response
  }}

  if (flags.json) {{
    console.log(parsed ? JSON.stringify({{ status: resp.status, body: parsed }}) : text);
  }} else {{
    console.log(`HTTP ${{resp.status}}`);
    console.log(parsed ? JSON.stringify(parsed, null, 2) : text);
  }}
  if (!resp.ok) process.exit(1);
}}

function tokenizeReplLine(line) {{
  const out = [];
  let cur = "";
  let quote = null;
  for (let i = 0; i < line.length; i++) {{
    const c = line[i];
    if (quote) {{
      if (c === quote) quote = null;
      else cur += c;
    }} else if (c === '"' || c === "'") {{
      quote = c;
    }} else if (/\s/.test(c)) {{
      if (cur.length > 0) {{
        out.push(cur);
        cur = "";
      }}
    }} else {{
      cur += c;
    }}
  }}
  if (cur.length > 0) out.push(cur);
  return out;
}}

function formatWsMsg(msg, asJson) {{
  if (asJson) return JSON.stringify(msg);
  if (msg.type === "snapshot") {{
    return `[snapshot ${{msg.actor}}] ${{JSON.stringify(msg.state)}}`;
  }}
  if (msg.type === "event") {{
    return `[event ${{msg.action}}(${{(msg.args || []).map((a) => JSON.stringify(a)).join(", ")}})] ${{JSON.stringify(msg.state)}}`;
  }}
  if (msg.type === "ack") {{
    return `[ok ${{msg.action}}]`;
  }}
  if (msg.type === "error") {{
    return `[error ${{msg.status || 409}}] ${{msg.error}}`;
  }}
  return JSON.stringify(msg);
}}

async function runWsRepl(route, flags) {{
  const actions = META.actorActions[route.actor] || {{}};
  const actionHelp = Object.entries(actions)
    .map(([name, ps]) => `  ${{name}} ${{ps.map((p) => `<${{p.name}}>`).join(" ")}}`.trimEnd())
    .join("\n");

  const scopeParam = route.scopeParam || route.pathParams[0];
  const scopeId = scopeParam ? String(flags[scopeParam] || "") : "default";
  if (scopeParam && !scopeId) {{
    throw new Error(`missing required flag --${{toFlag(scopeParam)}} <${{scopeParam}}>`);
  }}

  let sendPayload;
  let closeConn;
  let printAsync = (line) => console.log(line);
  let waitReply = async () => {{}};

  if (flags.sim) {{
    const sim = makeSim();
    const ws = await sim.connectWs(scopeId, route.field);
    let seen = 0;
    const flushNew = () => {{
      const msgs = ws.messages();
      while (seen < msgs.length) {{
        printAsync(formatWsMsg(msgs[seen++], flags.json));
      }}
    }};
    flushNew();
    sendPayload = async (obj) => {{
      await ws.sendJson(obj);
      flushNew();
    }};
    closeConn = async () => {{
      await ws.close();
    }};
  }} else {{
    const baseUrl = String(flags.url || process.env.SCOTTY_URL || "http://localhost:5173").replace(/\/+$/, "");
    const pathname = buildPath(route.path, route.pathParams, flags);
    const httpUrl = `${{baseUrl}}${{pathname}}`;
    const wsUrl = baseUrl.replace(/^http/, "ws") + pathname;
    const origin = new URL(baseUrl).origin;

    let {{ headers: authHeaders, jwt }} = buildAuthHeaders(baseUrl, flags);
    if (META.accessRequired && !jwt && !authHeaders["CF-Access-Client-Id"]) {{
      if (baseUrl.startsWith("https://") && process.stdin.isTTY) {{
        const fresh = tryCloudflaredLogin(baseUrl);
        if (fresh) ({{ headers: authHeaders, jwt }} = buildAuthHeaders(baseUrl, flags, fresh));
      }}
      if (!jwt && !authHeaders["CF-Access-Client-Id"]) {{
        throw new Error(
          `this app requires Cloudflare Access. Run \`cloudflared access login ${{origin}}\`, pass --access-jwt <token>, set $SCOTTY_ACCESS_JWT, or use --sim.`,
        );
      }}
    }}

    const pendingReplies = [];
    const buffered = [];
    let readyToPrint = false;

    const connectSocket = (hdrs) =>
      new Promise((resolve, reject) => {{
        const hasHdrs = Object.keys(hdrs).length > 0;
        const sock = hasHdrs ? new WebSocket(wsUrl, {{ headers: hdrs }}) : new WebSocket(wsUrl);
        sock.addEventListener("message", (ev) => {{
          let parsed = null;
          try {{
            parsed = JSON.parse(String(ev.data));
          }} catch {{
            // raw text
          }}
          const line = parsed ? formatWsMsg(parsed, flags.json) : String(ev.data);
          if (readyToPrint) {{
            printAsync(line);
          }} else {{
            buffered.push(line);
          }}
          if (parsed && pendingReplies.length > 0) {{
            const idx = pendingReplies.findIndex((p) => p.match(parsed));
            if (idx !== -1) {{
              const [entry] = pendingReplies.splice(idx, 1);
              entry.resolve(parsed);
            }}
          }}
        }});
        sock.addEventListener("open", () => resolve(sock));
        sock.addEventListener("error", (err) => {{
          const detail = err?.error?.message || err?.message || "connection rejected";
          reject(new Error(detail));
        }});
      }});

    let ws;
    try {{
      ws = await connectSocket(authHeaders);
    }} catch (firstErr) {{
      // Probe over HTTP to diagnose Cloudflare Access redirects, HTTP status codes, or network errors.
      let probe = null;
      let probeErr = null;
      try {{
        probe = await fetch(httpUrl, {{ headers: authHeaders, redirect: "manual" }});
      }} catch (e) {{
        probeErr = e;
      }}
      if (probe && isAccessRedirect(probe)) {{
        if (process.stdin.isTTY) {{
          console.error(`Cloudflare Access login required for ${{origin}}; opening cloudflared...`);
          const fresh = tryCloudflaredLogin(baseUrl);
          if (fresh) {{
            ({{ headers: authHeaders }} = buildAuthHeaders(baseUrl, flags, fresh));
            ws = await connectSocket(authHeaders);
          }}
        }}
        if (!ws) {{
          throw new Error(
            `Cloudflare Access authentication required for ${{origin}} (HTTP ${{probe.status}}). Run:\n  cloudflared access login ${{origin}}`,
          );
        }}
      }} else if (probe && probe.status !== 426 && probe.status !== 101) {{
        const body = (await probe.text().catch(() => "")).trim().slice(0, 200);
        throw new Error(
          `WebSocket connection failed to ${{wsUrl}} (HTTP ${{probe.status}}${{body ? `: ${{body}}` : ""}})`,
        );
      }} else {{
        const netDetail = probeErr?.cause?.code || probeErr?.message || firstErr.message;
        throw new Error(`WebSocket connection failed to ${{wsUrl}}: ${{netDetail}}`);
      }}
    }}

    readyToPrint = true;
    for (const line of buffered) {{
      console.log(line);
    }}
    buffered.length = 0;

    waitReply = (match) =>
      new Promise((resolve) => {{
        const timer = setTimeout(() => resolve(null), 3000);
        pendingReplies.push({{
          match,
          resolve: (msg) => {{
            clearTimeout(timer);
            resolve(msg);
          }},
        }});
      }});

    sendPayload = async (obj) => {{
      const isState = obj.action === "state";
      const match = isState
        ? (m) => m.type === "snapshot"
        : (m) => (m.type === "ack" || m.type === "error") && (!m.action || m.action === obj.action);
      const p = !process.stdin.isTTY ? waitReply(match) : null;
      ws.send(JSON.stringify(obj));
      if (p) await p;
    }};
    closeConn = async () => {{
      ws.close();
    }};
  }}

  const isTty = Boolean(process.stdin.isTTY);
  if (!flags.json) {{
    console.log(`Connected to ${{route.field}} (${{route.actor}}) [${{scopeId}}]. Commands:`);
    if (actionHelp) console.log(actionHelp);
    console.log("  state | help | quit");
  }}

  const rl = readline.createInterface({{
    input: process.stdin,
    output: isTty ? process.stdout : undefined,
    terminal: isTty,
  }});

  if (isTty) {{
    rl.setPrompt("> ");
    printAsync = (line) => {{
      readline.clearLine(process.stdout, 0);
      readline.cursorTo(process.stdout, 0);
      console.log(line);
      rl.prompt(true);
    }};
    rl.prompt();
  }}

  for await (const rawLine of rl) {{
    const trimmed = rawLine.trim();
    if (!trimmed) {{
      if (isTty) rl.prompt();
      continue;
    }}
    const parts = tokenizeReplLine(trimmed);
    const cmd = parts[0];
    if (cmd === "quit" || cmd === "exit") break;
    if (cmd === "help") {{
      console.log(actionHelp || "(no actions)");
      console.log("  state | quit");
      if (isTty) rl.prompt();
      continue;
    }}
    if (cmd === "state" || cmd === "snapshot") {{
      await sendPayload({{ action: "state" }});
      if (isTty) rl.prompt();
      continue;
    }}
    const params = actions[cmd];
    if (!params) {{
      console.error(`unknown command '${{cmd}}' (type 'help')`);
      if (isTty) rl.prompt();
      continue;
    }}
    let args;
    if (params.length === 0) {{
      args = [];
    }} else if (parts.length - 1 > params.length) {{
      // Join remaining words into the last argument so `post ada hello world!` works naturally.
      args = [
        ...parts.slice(1, params.length),
        parts.slice(params.length).join(" "),
      ];
    }} else {{
      args = parts.slice(1);
    }}
    if (args.length < params.length) {{
      console.error(`usage: ${{cmd}} ${{params.map((p) => `<${{p.name}}>`).join(" ")}}`);
      if (isTty) rl.prompt();
      continue;
    }}
    await sendPayload({{ action: cmd, args }});
    if (isTty) rl.prompt();
  }}

  rl.close();
  await closeConn();
}}

async function main() {{
  const {{ positional, flags }} = parseArgs(process.argv.slice(2));
  if (flags.help || positional.length === 0) {{
    printHelp();
    return;
  }}

  const [cmd, sub] = positional;
  if (cmd === "start") {{
    const r = META.routes.find((x) => x.kind === "start");
    if (!r) throw new Error("this app does not define a `start` route");
    await runHttpRoute(r, flags);
    return;
  }}
  if (cmd === "state") {{
    const r = META.routes.find((x) => x.kind === "state");
    if (!r) throw new Error("this app does not define a `state` route");
    await runHttpRoute(r, flags);
    return;
  }}
  if (cmd === "ws") {{
    const r = META.routes.find((x) => x.kind === "ws" && (!sub || x.field === sub));
    if (!r) throw new Error(`no WebSocket route found for '${{sub || ""}}'`);
    await runWsRepl(r, flags);
    return;
  }}

  const actionRoute = META.routes.find(
    (x) => x.kind === "action" && x.field === cmd && x.action === sub,
  );
  if (actionRoute) {{
    await runHttpRoute(actionRoute, flags);
    return;
  }}

  console.error(`unknown command: ${{positional.join(" ")}}`);
  printHelp();
  process.exit(1);
}}

main().catch((err) => {{
  console.error(`error: ${{err.message || err}}`);
  process.exit(1);
}});
"#,
        app_name = dep.summary.app_name,
        meta_json = meta_json,
    )
}
