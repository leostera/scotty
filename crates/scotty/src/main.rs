//! 🛸 Scotty: beam Spock RFD0026 actors straight to Cloudflare Workers + Durable Objects.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use clap::{Parser, Subcommand};
use scotty_ir::Deployment;
use scotty_syntax::ast::DomainSpec;

#[derive(Parser)]
#[command(name = "scotty", version, about = "Compile Spock actor specs to Cloudflare Workers + Durable Objects")]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Inspect the resolved Spock actor topology, message interfaces, and DO bindings.
    Inspect {
        /// Path to the `.scotty` file.
        file: PathBuf,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Validate `.scotty` bindings and verify the linked `.spock` model with `spock check`.
    Check {
        /// Path to the `.scotty` file.
        file: PathBuf,
        /// Path to the `spock` binary (defaults to `$SCOTTY_SPOCK_BIN` or `spock` on PATH).
        #[arg(long)]
        spock_bin: Option<PathBuf>,
        /// Dispatch `spock check --cloud` to the configured spockd mesh / spock-cloud.
        #[arg(long)]
        cloud: bool,
    },
    /// Compile `.spock` + `.scotty` to a self-contained Cloudflare `cf` project (`cloudflare.config.ts`).
    Build {
        /// Path to the `.scotty` file.
        file: PathBuf,
        /// Output directory for the generated `cf` project (`cloudflare.config.ts`, `src/`).
        #[arg(short, long, default_value = "dist")]
        out: PathBuf,
        /// Optional custom domain to bake into `cloudflare.config.ts` (`workersDev` is always false).
        #[arg(long)]
        domain: Option<String>,
    },
    /// Run deterministic Durable Object simulation (evictions + network faults) on the compiled JS.
    Sim {
        /// Path to the `.scotty` file.
        file: PathBuf,
        /// Number of deterministic seeds to simulate.
        #[arg(long, default_value_t = 25)]
        seeds: u32,
        /// Maximum steps per seed.
        #[arg(long, default_value_t = 80)]
        max_steps: u32,
        /// Comma-separated faults to inject: `drop,duplicate,reorder,crash`.
        #[arg(long, default_value = "drop,duplicate,reorder,crash")]
        faults: String,
        /// Emit JSON summary.
        #[arg(long)]
        json: bool,
    },
    /// Verify, simulate, build, check Cloudflare Access, and deploy to Cloudflare Workers + DOs.
    Deploy {
        /// Path to the `.scotty` file.
        file: PathBuf,
        /// Custom domain (overrides literal or `env("...")` from `.scotty`; never uses workers.dev).
        #[arg(long)]
        domain: Option<String>,
        /// Output build directory (defaults to `.scotty/deploy/<worker-name>`).
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Path to the `spock` binary for preflight verification.
        #[arg(long)]
        spock_bin: Option<PathBuf>,
        /// Run `spock check --cloud` during preflight.
        #[arg(long)]
        cloud: bool,
        /// Number of DO-DST simulation seeds to run before deploying.
        #[arg(long, default_value_t = 20)]
        seeds: u32,
        /// Skip `spock check` preflight.
        #[arg(long)]
        skip_check: bool,
        /// Skip `scotty sim` preflight.
        #[arg(long)]
        skip_sim: bool,
        /// Build and run `cf build` (or `cf deploy --dry-run`) without uploading live.
        #[arg(long)]
        dry_run: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Cmd::Inspect { file, json } => cmd_inspect(&file, json),
        Cmd::Check { file, spock_bin, cloud } => cmd_check(&file, spock_bin.as_deref(), cloud),
        Cmd::Build { file, out, domain } => cmd_build(&file, &out, domain.as_deref()),
        Cmd::Sim { file, seeds, max_steps, faults, json } => {
            cmd_sim(&file, seeds, max_steps, &faults, json)
        }
        Cmd::Deploy {
            file,
            domain,
            out,
            spock_bin,
            cloud,
            seeds,
            skip_check,
            skip_sim,
            dry_run,
        } => cmd_deploy(
            &file,
            domain.as_deref(),
            out.as_deref(),
            spock_bin.as_deref(),
            cloud,
            seeds,
            skip_check,
            skip_sim,
            dry_run,
        ),
    }
}

fn load_or_report(file: &Path) -> Option<Deployment> {
    match scotty_ir::load_deployment(file) {
        Ok(dep) => Some(dep),
        Err(diags) => {
            for d in diags {
                eprintln!("error: {}", d.message);
            }
            None
        }
    }
}

fn cmd_inspect(file: &Path, json: bool) -> ExitCode {
    let Some(dep) = load_or_report(file) else {
        return ExitCode::FAILURE;
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&dep.summary).expect("json"));
        return ExitCode::SUCCESS;
    }

    let s = &dep.summary;
    println!("app {} (worker: {})", s.app_name, s.worker_name);
    println!("  spock:    {}", s.spock_file);
    println!(
        "  topology: {}{}",
        s.topology_struct,
        s.scope_param.as_deref().map(|p| format!("[{p}]")).unwrap_or_default()
    );
    if let Some(m) = &s.model_name {
        println!("  model:    {m}");
    }
    println!(
        "  mailbox:  [{:?}, {:?}, {:?}{}]",
        s.mailbox.ordering,
        s.mailbox.durability,
        s.mailbox.multiplicity,
        s.mailbox.cap.map(|n| format!(", Cap({n})")).unwrap_or_default()
    );
    println!("  access:   {}", if s.access_required { "required (workers_dev=false)" } else { "none (workers_dev=false)" });
    println!("  durable objects:");
    for m in &s.members {
        let msgs = s
            .actors
            .get(&m.actor_name)
            .map(|a| a.messages.keys().cloned().collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        let bcasts = if m.broadcasts.is_empty() {
            String::new()
        } else {
            format!(", broadcast=[{}]", m.broadcasts.join(", "))
        };
        println!(
            "    - {} -> DO {} (binding: {}, {:?}, state={:?}, recv=[{}]{bcasts})",
            m.field_name, m.actor_name, m.do_binding, m.kind, m.state_storage, msgs
        );
    }
    if !s.cf_bindings.is_empty() {
        println!("  cloudflare bindings (inferred from `use cloudflare::*`):");
        for b in &s.cf_bindings {
            println!(
                "    - {}.{} -> env.{} ({:?}, resource: {})",
                b.actor_name, b.state_field, b.env_binding, b.service, b.resource_name
            );
        }
    }
    if !s.invariants.is_empty() {
        println!("  invariants: {}", s.invariants.join(", "));
    }
    println!("  routes: {}", s.routes.len());
    for r in &s.routes {
        println!("    - {} {}", r.method.as_str(), r.path);
    }
    ExitCode::SUCCESS
}

fn cmd_check(file: &Path, spock_bin: Option<&Path>, cloud: bool) -> ExitCode {
    let Some(dep) = load_or_report(file) else {
        return ExitCode::FAILURE;
    };
    println!(
        "ok  scotty bindings valid ({} -> {} DOs, {} routes)",
        file.display(),
        dep.summary.members.len(),
        dep.summary.routes.len()
    );

    let bin = spock_bin
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("SCOTTY_SPOCK_BIN").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("spock"));

    let mut cmd = Command::new(&bin);
    cmd.arg("check").arg(&dep.spock_path);
    if let Some(model) = &dep.summary.model_name {
        cmd.arg("--model").arg(model);
    }
    if cloud {
        cmd.arg("--cloud");
    }

    match cmd.status() {
        Ok(st) if st.success() => ExitCode::SUCCESS,
        Ok(st) => {
            eprintln!("error: `spock check` exited with {st}");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!(
                "error: failed to invoke `{}`: {e} (pass --spock-bin or set $SCOTTY_SPOCK_BIN)",
                bin.display()
            );
            ExitCode::FAILURE
        }
    }
}

fn cmd_build(file: &Path, out: &Path, domain_override: Option<&str>) -> ExitCode {
    let Some(dep) = load_or_report(file) else {
        return ExitCode::FAILURE;
    };
    let resolved = resolve_domain_optional(&dep, domain_override);
    let bundle = match scotty_codegen::generate_with_domain(&dep, resolved.as_deref()) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: codegen failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = bundle.write_to(out) {
        eprintln!("error: failed to write `{}`: {e}", out.display());
        return ExitCode::FAILURE;
    }
    println!("built {} -> {} ({} files)", dep.summary.app_name, out.display(), bundle.files.len());
    for rel in bundle.files.keys() {
        println!("  {}", out.join(rel).display());
    }
    println!("cli:  {}/bin/cli.mjs --help", out.display());
    println!("next: cd {} && bun install && cf deploy", out.display());
    ExitCode::SUCCESS
}

fn resolve_domain_optional(dep: &Deployment, override_domain: Option<&str>) -> Option<String> {
    if let Some(d) = override_domain {
        let trimmed = d.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    match &dep.summary.domain {
        Some(DomainSpec::Literal(d, _)) if !d.trim().is_empty() => Some(d.trim().to_string()),
        Some(DomainSpec::Env(var, _)) => {
            std::env::var(var).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn cmd_deploy(
    file: &Path,
    domain_override: Option<&str>,
    out_override: Option<&Path>,
    spock_bin: Option<&Path>,
    cloud: bool,
    seeds: u32,
    skip_check: bool,
    skip_sim: bool,
    dry_run: bool,
) -> ExitCode {
    let Some(dep) = load_or_report(file) else {
        return ExitCode::FAILURE;
    };

    // 1. Fail-closed custom domain resolution (workers_dev is never enabled).
    let Some(domain) = resolve_domain_optional(&dep, domain_override) else {
        let hint = match &dep.summary.domain {
            Some(DomainSpec::Env(var, _)) => format!("set `${var}` or pass `--domain <host>`"),
            _ => "declare `domain = ...;` in `.scotty` or pass `--domain <host>`".to_string(),
        };
        eprintln!(
            "error: cannot deploy `{}` without a custom domain (`workers_dev` is always disabled); {hint}",
            dep.summary.app_name
        );
        return ExitCode::FAILURE;
    };

    // 2. Formal verification preflight (`spock check`).
    if !skip_check {
        println!("==> [1/4] spock check ({})", dep.spock_path.display());
        if cmd_check(file, spock_bin, cloud) != ExitCode::SUCCESS {
            return ExitCode::FAILURE;
        }
    }

    // 3. Deterministic DO-DST preflight (`scotty sim`).
    if !skip_sim {
        println!("==> [2/4] scotty sim ({seeds} seeds, drop/duplicate/reorder/crash)");
        if cmd_sim(file, seeds, 80, "drop,duplicate,reorder,crash", false) != ExitCode::SUCCESS {
            return ExitCode::FAILURE;
        }
    }

    // 4. Emit Workers + SQLite DO bundle with custom domain & workers_dev = false.
    let out_dir = out_override
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(".scotty/deploy").join(&dep.summary.worker_name));
    println!("==> [3/4] scotty build -> {} (domain: {domain}, workers_dev=false)", out_dir.display());
    let bundle = match scotty_codegen::generate_with_domain(&dep, Some(&domain)) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: codegen failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = bundle.write_to(&out_dir) {
        eprintln!("error: failed to write `{}`: {e}", out_dir.display());
        return ExitCode::FAILURE;
    }

    // 5. Ensure JS dependencies (`@cloudflare/vite-plugin`, `cf`, `vite`) are installed for `cf`.
    if !out_dir.join("node_modules").exists() {
        let (pm, args): (&str, &[&str]) = if Command::new("bun").arg("--version").output().is_ok() {
            ("bun", &["install", "--no-progress"])
        } else {
            ("npm", &["install", "--no-audit", "--no-fund"])
        };
        println!("==> installing cf build deps in {} via `{pm}`", out_dir.display());
        match Command::new(pm).args(args).current_dir(&out_dir).status() {
            Ok(st) if st.success() => {}
            Ok(st) => {
                eprintln!("error: `{pm} install` exited with {st}");
                return ExitCode::FAILURE;
            }
            Err(e) => {
                eprintln!("error: failed to run `{pm}`: {e}");
                return ExitCode::FAILURE;
            }
        }
    }

    // 6. Cloudflare Access verification gate (fail-closed for live deploys).
    if dep.summary.access_required && !dry_run {
        println!("==> [4/4] verifying Cloudflare Access application & policy for `{domain}`");
        if let Err(reason) = verify_cloudflare_access(&domain) {
            eprintln!("error: deployment halted (Cloudflare Access not verified): {reason}");
            return ExitCode::FAILURE;
        }
    } else if dry_run {
        println!("==> [4/4] dry-run: validating `cloudflare.config.ts` bundle with `cf build`");
    }

    // 7. Invoke `cf build` (for --dry-run) or `cf deploy`.
    let mut cmd = Command::new("cf");
    if dry_run {
        cmd.arg("build");
    } else {
        cmd.arg("deploy");
    }
    cmd.current_dir(&out_dir);
    if let Some(DomainSpec::Env(var, _)) = &dep.summary.domain {
        cmd.env(var, &domain);
    }
    match cmd.status() {
        Ok(st) if st.success() => {
            if dry_run {
                println!(
                    "ok  dry-run `cf build` valid for `{}` (domain: {domain}, access: {}, workersDev: false)",
                    dep.summary.worker_name,
                    if dep.summary.access_required { "required" } else { "none" }
                );
            } else {
                println!(
                    "ok  deployed `{}` to https://{domain} via `cf deploy` (workersDev: false)",
                    dep.summary.worker_name
                );
            }
            ExitCode::SUCCESS
        }
        Ok(st) => {
            eprintln!("error: `cf` exited with {st}");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("error: failed to invoke `cf`: {e} (install Cloudflare CLI `cf` to deploy)");
            ExitCode::FAILURE
        }
    }
}

/// Fail-closed check that an active Cloudflare Access application + policy covers `domain`.
fn verify_cloudflare_access(domain: &str) -> Result<(), String> {
    let account_id = std::env::var("CLOUDFLARE_ACCOUNT_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "set `$CLOUDFLARE_ACCOUNT_ID` and `$CLOUDFLARE_API_TOKEN` so scotty can verify an active Access application + policy before deploying".to_string()
        })?;
    let api_token = std::env::var("CLOUDFLARE_API_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "set `$CLOUDFLARE_API_TOKEN` (with Access: Apps and Policies Read) so scotty can verify an active Access application before deploying".to_string()
        })?;

    let js = r#"
const accountId = process.env.CLOUDFLARE_ACCOUNT_ID;
const token = process.env.CLOUDFLARE_API_TOKEN;
const target = process.argv[1].toLowerCase();
const url = `https://api.cloudflare.com/client/v4/accounts/${accountId}/access/apps?per_page=100`;
const resp = await fetch(url, { headers: { Authorization: `Bearer ${token}` } });
if (!resp.ok) {
  console.error(`Cloudflare Access API returned HTTP ${resp.status}`);
  process.exit(2);
}
const data = await resp.json();
if (!data.success || !Array.isArray(data.result)) {
  console.error("Cloudflare Access API returned an unexpected payload");
  process.exit(2);
}
const app = data.result.find((a) => {
  const doms = [a.domain, ...(a.self_hosted_domains || [])].filter(Boolean).map((d) => String(d).toLowerCase());
  return doms.some((d) => d === target || d.startsWith(`${target}/`));
});
if (!app) {
  console.error(`no Cloudflare Access application found matching domain '${target}'`);
  process.exit(3);
}
const polResp = await fetch(
  `https://api.cloudflare.com/client/v4/accounts/${accountId}/access/apps/${app.id}/policies`,
  { headers: { Authorization: `Bearer ${token}` } },
);
const polData = polResp.ok ? await polResp.json() : { result: [] };
const policies = Array.isArray(polData.result) ? polData.result : [];
if (policies.length === 0) {
  console.error(`Access application '${app.name}' (${app.id}) for '${target}' has no active policies`);
  process.exit(4);
}
console.log(JSON.stringify({ appId: app.id, name: app.name, policies: policies.length }));
"#;

    let out = Command::new("node")
        .args(["--input-type=module", "-e", js, domain])
        .env("CLOUDFLARE_ACCOUNT_ID", account_id)
        .env("CLOUDFLARE_API_TOKEN", api_token)
        .output()
        .map_err(|e| format!("failed to run Access verification helper via node: {e}"))?;

    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if msg.is_empty() { "Access API verification failed".to_string() } else { msg })
    }
}

fn cmd_sim(file: &Path, seeds: u32, max_steps: u32, faults_csv: &str, json: bool) -> ExitCode {
    let Some(dep) = load_or_report(file) else {
        return ExitCode::FAILURE;
    };
    let bundle = match scotty_codegen::generate(&dep) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: codegen failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    let tmp = match tempfile::tempdir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: tempdir failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = bundle.write_to(tmp.path()) {
        eprintln!("error: failed to materialize bundle: {e}");
        return ExitCode::FAILURE;
    }

    let mut fault_map = serde_json::Map::new();
    for f in faults_csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        fault_map.insert(f.to_string(), serde_json::Value::Bool(true));
    }

    // Build deterministic sample domain values for each uninterpreted Spock type.
    let mut domain_samples: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for ty in dep.summary.domain_types.keys() {
        let prefix = ty.to_ascii_lowercase();
        domain_samples.insert(
            ty.clone(),
            vec![format!("{prefix}1"), format!("{prefix}2"), format!("{prefix}3")],
        );
    }

    let driver = format!(
        r#"
import {{ ScottySim }} from "./src/runtime.mjs";
import {{ ACTOR_CLASSES, TOPOLOGY, INVARIANTS, CF_BINDINGS }} from "./src/index.mjs";

const seeds = {seeds};
const maxSteps = {max_steps};
const faults = {faults_json};
const domainSamples = {domains_json};

let totalSteps = 0;
let totalEvictions = 0;
let totalDelivered = 0;
let totalDropped = 0;
let totalDuplicated = 0;

for (let seed = 1; seed <= seeds; seed++) {{
  const sim = new ScottySim({{
    classes: ACTOR_CLASSES,
    topology: TOPOLOGY,
    invariants: INVARIANTS,
    cfBindings: CF_BINDINGS,
    domainSamples,
    faults,
    seed,
  }});
  const res = await sim.run({{ scopeId: `tx-${{seed}}`, maxSteps }});
  if (!res.ok) {{
    console.log(JSON.stringify({{ ok: false, failure: res }}));
    process.exit(1);
  }}
  totalSteps += res.steps;
  totalEvictions += res.evictions;
  totalDelivered += res.delivered;
  totalDropped += res.dropped;
  totalDuplicated += res.duplicated;
}}

console.log(JSON.stringify({{
  ok: true,
  app: {app_name},
  seeds,
  totalSteps,
  totalEvictions,
  totalDelivered,
  totalDropped,
  totalDuplicated,
  invariants: Object.keys(INVARIANTS),
  faults,
}}));
"#,
        faults_json = serde_json::Value::Object(fault_map),
        domains_json = serde_json::to_string(&domain_samples).unwrap(),
        app_name = serde_json::to_string(&dep.summary.app_name).unwrap(),
    );

    let driver_path = tmp.path().join("sim_driver.mjs");
    if let Err(e) = std::fs::write(&driver_path, driver) {
        eprintln!("error: failed to write sim driver: {e}");
        return ExitCode::FAILURE;
    }

    let js_runtime = if Command::new("node").arg("--version").output().is_ok() {
        "node"
    } else {
        "bun"
    };

    let output = match Command::new(js_runtime).arg(&driver_path).output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: failed to run `{js_runtime}`: {e}");
            return ExitCode::FAILURE;
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.trim().is_empty() {
        eprintln!("{stderr}");
    }

    if json {
        print!("{stdout}");
    } else if output.status.success() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(stdout.trim()) {
            let invs = v["invariants"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            println!(
                "ok  scotty sim {}: {} seeds, {} steps, {} evictions, {} delivered, {} dropped, {} dupes (invariants: [{}])",
                v["app"].as_str().unwrap_or(""),
                v["seeds"],
                v["totalSteps"],
                v["totalEvictions"],
                v["totalDelivered"],
                v["totalDropped"],
                v["totalDuplicated"],
                invs,
            );
        } else {
            print!("{stdout}");
        }
    } else {
        eprintln!("FAIL scotty sim: {stdout}");
    }

    if output.status.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
