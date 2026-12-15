//! 🛸 Scotty: beam Spock RFD0026 actors straight to Cloudflare Workers + Durable Objects.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use clap::{Parser, Subcommand};
use scotty_ir::Deployment;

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
    /// Compile `.spock` + `.scotty` to a Cloudflare Workers + SQLite Durable Objects JS bundle.
    Build {
        /// Path to the `.scotty` file.
        file: PathBuf,
        /// Output directory for generated Workers + DO JS and `wrangler.jsonc`.
        #[arg(short, long, default_value = "dist")]
        out: PathBuf,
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
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Cmd::Inspect { file, json } => cmd_inspect(&file, json),
        Cmd::Check { file, spock_bin, cloud } => cmd_check(&file, spock_bin.as_deref(), cloud),
        Cmd::Build { file, out } => cmd_build(&file, &out),
        Cmd::Sim { file, seeds, max_steps, faults, json } => {
            cmd_sim(&file, seeds, max_steps, &faults, json)
        }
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
        println!(
            "    - {} -> DO {} (binding: {}, {:?}, state={:?}, recv=[{}])",
            m.field_name, m.actor_name, m.do_binding, m.kind, m.state_storage, msgs
        );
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

fn cmd_build(file: &Path, out: &Path) -> ExitCode {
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
    if let Err(e) = bundle.write_to(out) {
        eprintln!("error: failed to write `{}`: {e}", out.display());
        return ExitCode::FAILURE;
    }
    println!("built {} -> {} ({} files)", dep.summary.app_name, out.display(), bundle.files.len());
    for rel in bundle.files.keys() {
        println!("  {}", out.join(rel).display());
    }
    ExitCode::SUCCESS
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
import {{ ACTOR_CLASSES, TOPOLOGY, INVARIANTS }} from "./src/index.mjs";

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
