//! End-to-end tests: compile `.spock` + `.scotty` -> Workers + Durable Objects JS,
//! verify `wrangler.jsonc` security invariants, exercise Router Worker HTTP routes,
//! verify DO eviction persistence, and run randomized DO-DST fault injection.

use std::path::Path;
use std::process::Command;

fn scotty_bin() -> &'static str {
    env!("CARGO_BIN_EXE_scotty")
}

fn examples_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

#[test]
fn build_and_run_two_phase_worker_e2e() {
    let tmp = tempfile::tempdir().unwrap();
    let scotty_file = examples_dir().join("two_phase.scotty");

    let status = Command::new(scotty_bin())
        .args(["build", scotty_file.to_str().unwrap(), "-o", tmp.path().to_str().unwrap()])
        .status()
        .expect("run scotty build");
    assert!(status.success(), "scotty build failed");

    // Verify Cloudflare `cf` security invariants in cloudflare.config.ts + package.json.
    let cf_cfg = std::fs::read_to_string(tmp.path().join("cloudflare.config.ts")).unwrap();
    assert!(cf_cfg.contains("workersDev: false"), "workersDev must be false");
    assert!(cf_cfg.contains("previewUrls: false"), "previewUrls must be false");
    assert!(cf_cfg.contains("storage: \"sqlite\""), "DO classes must use SQLite");
    assert!(tmp.path().join("vite.config.ts").exists(), "vite.config.ts must be generated");
    assert!(tmp.path().join("package.json").exists(), "package.json must be generated");

    // Run real JS test against the generated Router Worker + DO classes:
    // 1. Rejects unauthenticated request when Access header is missing (401).
    // 2. Starts a 2PC transaction with 3 RMs; RMs prepare -> TM auto-commits -> all RMs commit.
    // 3. Evicts all DOs from memory and verifies SQLite state survives intact.
    // 4. Starts a second tx with `forceAbort: true` and explicit abort -> all RMs abort safely.
    let test_js = r#"
import assert from "node:assert/strict";
import worker, { ACTOR_CLASSES, TOPOLOGY, INVARIANTS } from "./src/index.mjs";
import { ScottySim } from "./src/runtime.mjs";

const sim = new ScottySim({
  classes: ACTOR_CLASSES,
  topology: TOPOLOGY,
  invariants: INVARIANTS,
  domainSamples: { RM: ["r1", "r2", "r3"] },
  seed: 42,
  manualFlush: false,
  bypassAccess: false,
});

const prodEnv = sim.env;

// 1. Access guard fail-closed test.
const unauth = await worker.fetch(new Request("https://tx.example.com/tx/t1"), prodEnv);
assert.equal(unauth.status, 401);

const headers = {
  "content-type": "application/json",
  "Cf-Access-Jwt-Assertion": "valid-test-jwt",
};

// 2. Happy path: start tx with r1, r2, r3 -> decideResourceManager prepares -> TM auto-commits -> RMs commit.
const startResp = await worker.fetch(
  new Request("https://tx.example.com/tx/t1/start", {
    method: "POST",
    headers,
    body: JSON.stringify({ rms: ["r1", "r2", "r3"] }),
  }),
  prodEnv,
);
assert.equal(startResp.status, 200);

const stateResp = await worker.fetch(new Request("https://tx.example.com/tx/t1", { headers }), prodEnv);
assert.equal(stateResp.status, 200);
const snap = await stateResp.json();
assert.equal(snap.tm.state.phase, "Committed");
assert.equal(snap.tm.done, true);
for (const r of ["r1", "r2", "r3"]) {
  assert.equal(snap.rms[r].state.phase, "RMCommitted");
  assert.equal(snap.rms[r].done, true);
}

// 3. Evict every DO instance (simulating Cloudflare isolate restart) and verify SQLite state persists.
for (const id of [...sim.instances.keys()]) {
  sim.evict(id);
}
assert.equal(sim.instances.size, 0);
const afterEvict = await (await worker.fetch(new Request("https://tx.example.com/tx/t1", { headers }), prodEnv)).json();
assert.equal(afterEvict.tm.state.phase, "Committed");
assert.equal(afterEvict.rms.r1.state.phase, "RMCommitted");

// 4. Abort path: explicit abort via HTTP route on a fresh transaction.
const start2 = await worker.fetch(
  new Request("https://tx.example.com/tx/t2/start", {
    method: "POST",
    headers,
    body: JSON.stringify({ rms: ["r1", "r2"], forceAbort: true }),
  }),
  prodEnv,
);
assert.equal(start2.status, 200);
const abortResp = await worker.fetch(
  new Request("https://tx.example.com/tx/t2/abort", { method: "POST", headers }),
  prodEnv,
);
assert.equal(abortResp.status, 200);
const snap2 = await (await worker.fetch(new Request("https://tx.example.com/tx/t2", { headers }), prodEnv)).json();
assert.equal(snap2.tm.state.phase, "Aborted");
assert.equal(snap2.rms.r1.state.phase, "RMAborted");
assert.equal(snap2.rms.r2.state.phase, "RMAborted");
console.log("E2E_TWO_PHASE_OK");
"#;

    let test_path = tmp.path().join("test_e2e.mjs");
    std::fs::write(&test_path, test_js).unwrap();

    let out = Command::new("node").arg(&test_path).output().expect("run node e2e");
    assert!(
        out.status.success(),
        "node e2e failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("E2E_TWO_PHASE_OK"));
}

#[test]
fn sim_two_phase_50_seeds_with_all_faults() {
    let scotty_file = examples_dir().join("two_phase.scotty");
    let out = Command::new(scotty_bin())
        .args([
            "sim",
            scotty_file.to_str().unwrap(),
            "--seeds",
            "50",
            "--max-steps",
            "80",
            "--faults",
            "drop,duplicate,reorder,crash",
            "--json",
        ])
        .output()
        .expect("run scotty sim");
    assert!(
        out.status.success(),
        "scotty sim failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid sim json");
    assert_eq!(v["ok"], true);
    assert_eq!(v["seeds"], 50);
    assert!(v["totalEvictions"].as_u64().unwrap() > 0);
}

#[test]
fn build_and_sim_chat_room_e2e() {
    let tmp = tempfile::tempdir().unwrap();
    let scotty_file = examples_dir().join("chat.scotty");

    let build_st = Command::new(scotty_bin())
        .args(["build", scotty_file.to_str().unwrap(), "-o", tmp.path().to_str().unwrap()])
        .status()
        .unwrap();
    assert!(build_st.success());

    // Verify HTTP routes + Hibernatable WebSockets + live broadcasts + DO eviction wakeup!
    let test_js = r#"
import assert from "node:assert/strict";
import worker, { ACTOR_CLASSES, TOPOLOGY, INVARIANTS } from "./src/index.mjs";
import { ScottySim } from "./src/runtime.mjs";

const sim = new ScottySim({
  classes: ACTOR_CLASSES,
  topology: TOPOLOGY,
  invariants: INVARIANTS,
  domainSamples: { User: ["ada", "bea"], MsgText: ["hello"] },
  seed: 7,
  manualFlush: false,
  bypassAccess: true,
});
const env = sim.env;
const headers = { "content-type": "application/json" };

// 1. HTTP post before join must fail `require user in self.members` with 409!
const badPost = await worker.fetch(
  new Request("https://chat.example.com/rooms/lobby/post", {
    method: "POST",
    headers,
    body: JSON.stringify({ user: "ada", text: "hi" }),
  }),
  env,
);
assert.equal(badPost.status, 409);

// 2. Two Hibernatable WebSocket clients connect to `lobby` -> both get initial snapshot.
const wsAda = await sim.connectWs("lobby", "room");
const wsBea = await sim.connectWs("lobby", "room");
assert.equal(wsAda.messages().length, 1);
assert.equal(wsAda.messages()[0].type, "snapshot");
assert.deepEqual(wsAda.messages()[0].state.members, []);

// 3. `ada` joins via WS -> ack to ada + live broadcast event to BOTH ada and bea!
await wsAda.sendJson({ action: "join", user: "ada" });
assert.ok(wsBea.messages().some((m) => m.type === "event" && m.action === "join" && m.state.members.includes("ada")));

// 4. `bea` tries to post over WS before joining -> Spock `require` rejects with 409 error!
await wsBea.sendJson({ action: "post", user: "bea", text: "sneaky" });
const lastBea = wsBea.messages().at(-1);
assert.equal(lastBea.type, "error");
assert.equal(lastBea.status, 409);

// 5. `bea` joins, `ada` posts "hello edge!" -> both clients receive broadcast with message tuple.
await wsBea.sendJson({ action: "join", user: "bea" });
await wsAda.sendJson({ action: "post", user: "ada", text: "hello edge!" });
const postEvt = wsBea.messages().filter((m) => m.type === "event" && m.action === "post").at(-1);
assert.deepEqual(postEvt.state.messages, [["ada", "hello edge!"]]);

// 6. Simulate Cloudflare DO Hibernation/Eviction: drop Room DO from memory!
for (const id of [...sim.instances.keys()]) {
  sim.evict(id);
}
assert.equal(sim.instances.size, 0);

// 7. `bea` posts over existing Hibernatable WS -> wakes DO from SQLite, appends msg #2, broadcasts to BOTH!
await wsBea.sendJson({ action: "post", user: "bea", text: "survived eviction!" });
const afterWake = wsAda.messages().filter((m) => m.type === "event" && m.action === "post").at(-1);
assert.deepEqual(afterWake.state.messages, [
  ["ada", "hello edge!"],
  ["bea", "survived eviction!"],
]);

// 8. HTTP GET /rooms/lobby returns the persisted state.
const snapResp = await worker.fetch(new Request("https://chat.example.com/rooms/lobby"), env);
assert.equal(snapResp.status, 200);
const snap = await snapResp.json();
assert.equal(snap.room.state.messages.length, 2);

console.log("E2E_CHAT_WS_OK");
"#;

    let test_path = tmp.path().join("test_chat.mjs");
    std::fs::write(&test_path, test_js).unwrap();
    let out = Command::new("node").arg(&test_path).output().unwrap();
    assert!(
        out.status.success(),
        "chat e2e failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("E2E_CHAT_WS_OK"));

    let sim_out = Command::new(scotty_bin())
        .args(["sim", scotty_file.to_str().unwrap(), "--seeds", "25", "--json"])
        .output()
        .unwrap();
    assert!(sim_out.status.success());
}

#[test]
fn deploy_dry_run_and_security_gates() {
    let tmp = tempfile::tempdir().unwrap();
    let scotty_file = examples_dir().join("chat.scotty");

    // 1. Fail-closed without custom domain (workers_dev is never allowed).
    let no_dom = Command::new(scotty_bin())
        .args(["deploy", scotty_file.to_str().unwrap(), "--skip-check", "--skip-sim", "--dry-run"])
        .env_remove("CHAT_DOMAIN")
        .output()
        .unwrap();
    assert!(!no_dom.status.success(), "deploy must fail without a custom domain");
    assert!(
        String::from_utf8_lossy(&no_dom.stderr).contains("workers_dev"),
        "error should explain workers_dev is disabled"
    );

    // 2. Fail-closed on live deploy when Cloudflare Access cannot be verified (using two_phase.scotty which declares `access = required;`).
    let tp_scotty = examples_dir().join("two_phase.scotty");
    let live_dir = tmp.path().join("live");
    std::fs::create_dir_all(live_dir.join("node_modules")).unwrap();
    let no_access = Command::new(scotty_bin())
        .args([
            "deploy",
            tp_scotty.to_str().unwrap(),
            "--domain",
            "tx.example.com",
            "--out",
            live_dir.to_str().unwrap(),
            "--skip-check",
            "--skip-sim",
        ])
        .env_remove("CLOUDFLARE_ACCOUNT_ID")
        .env_remove("CLOUDFLARE_API_TOKEN")
        .output()
        .unwrap();
    assert!(!no_access.status.success(), "live deploy must halt when Access cannot be verified");
    assert!(
        String::from_utf8_lossy(&no_access.stderr).contains("Cloudflare Access not verified"),
        "stderr: {}",
        String::from_utf8_lossy(&no_access.stderr)
    );

    // 3. `scotty build --domain` emits a complete `cf` project (`cloudflare.config.ts` + `vite.config.ts` + `package.json`).
    let dry_out_dir = tmp.path().join("cf-proj");
    let built = Command::new(scotty_bin())
        .args([
            "build",
            scotty_file.to_str().unwrap(),
            "--domain",
            "chat.example.com",
            "-o",
            dry_out_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "scotty build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr),
    );
    let cf_cfg = std::fs::read_to_string(dry_out_dir.join("cloudflare.config.ts")).unwrap();
    assert!(cf_cfg.contains("workersDev: false"));
    assert!(cf_cfg.contains("previewUrls: false"));
    assert!(cf_cfg.contains("chat.example.com"));
    assert!(cf_cfg.contains("Room: exports.durableObject({ storage: \"sqlite\" })"));
    assert!(dry_out_dir.join("vite.config.ts").exists());
    assert!(dry_out_dir.join("package.json").exists());
    assert!(dry_out_dir.join("bin/cli.mjs").exists());
}

#[test]
fn generated_cli_works_for_chat_and_two_phase() {
    use std::io::Write as _;
    use std::process::Stdio;

    // 1. Chat app: test --help + interactive WS REPL over piped stdin (`--sim`).
    let chat_dir = tempfile::tempdir().unwrap();
    let chat_scotty = examples_dir().join("chat.scotty");
    assert!(
        Command::new(scotty_bin())
            .args(["build", chat_scotty.to_str().unwrap(), "-o", chat_dir.path().to_str().unwrap()])
            .status()
            .unwrap()
            .success()
    );

    let cli = chat_dir.path().join("bin/cli.mjs");
    let help = Command::new("node").args([cli.to_str().unwrap(), "--help"]).output().unwrap();
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    assert!(help_text.contains("room join --room-id <room_id> --user <user>"));
    assert!(help_text.contains("ws room --room-id <room_id>"));

    let mut child = Command::new("node")
        .args([cli.to_str().unwrap(), "--", "--sim", "ws", "room", "--room-id", "lobby"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "post ada nope").unwrap();
        writeln!(stdin, "join ada").unwrap();
        writeln!(stdin, "post ada hello from generated cli").unwrap();
        writeln!(stdin, "quit").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "chat cli ws failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("[error 409]"), "expected 409 on unjoined post: {stdout}");
    assert!(stdout.contains("[ok join]"), "expected ok join: {stdout}");
    assert!(stdout.contains("hello from generated cli"), "expected posted message: {stdout}");

    // 2. TwoPhase app: test --help + `--sim start` one-shot HTTP command.
    let tp_dir = tempfile::tempdir().unwrap();
    let tp_scotty = examples_dir().join("two_phase.scotty");
    assert!(
        Command::new(scotty_bin())
            .args(["build", tp_scotty.to_str().unwrap(), "-o", tp_dir.path().to_str().unwrap()])
            .status()
            .unwrap()
            .success()
    );
    let tp_cli = tp_dir.path().join("bin/cli.mjs");
    let tp_out = Command::new("node")
        .args([tp_cli.to_str().unwrap(), "--sim", "--json", "start", "--tx-id", "tx1", "--rms", "r1,r2"])
        .output()
        .unwrap();
    assert!(
        tp_out.status.success(),
        "two_phase cli failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&tp_out.stdout),
        String::from_utf8_lossy(&tp_out.stderr),
    );
    let v: serde_json::Value = serde_json::from_slice(&tp_out.stdout).unwrap();
    assert_eq!(v["status"], 200);
    assert_eq!(v["body"]["ok"], true);

    // 3. Omitting `access = required;` disables Access gate in both Worker and generated CLI.
    let open_dir = tempfile::tempdir().unwrap();
    let open_spock = std::fs::read_to_string(examples_dir().join("chat.spock")).unwrap();
    let open_scotty = std::fs::read_to_string(examples_dir().join("chat.scotty"))
        .unwrap()
        .replace("    access = required;\n", "");
    std::fs::write(open_dir.path().join("chat.spock"), open_spock).unwrap();
    std::fs::write(open_dir.path().join("chat.scotty"), open_scotty).unwrap();
    let open_out = open_dir.path().join("dist");
    assert!(
        Command::new(scotty_bin())
            .args([
                "build",
                open_dir.path().join("chat.scotty").to_str().unwrap(),
                "-o",
                open_out.to_str().unwrap(),
            ])
            .status()
            .unwrap()
            .success()
    );
    let idx_js = std::fs::read_to_string(open_out.join("src/index.mjs")).unwrap();
    assert!(!idx_js.contains("Cf-Access-Jwt-Assertion"), "Worker should not require Access when omitted");
    let cli_js = std::fs::read_to_string(open_out.join("bin/cli.mjs")).unwrap();
    assert!(cli_js.contains("\"accessRequired\": false"), "CLI should not require Access when omitted");
}

#[test]
fn cloudflare_stdlib_examples_doc_store_auction_job_queue() {
    let spec_dir = examples_dir().join("spec");

    // 1. DocStore (cloudflare::r2 + cloudflare::kv)
    let doc_dir = tempfile::tempdir().unwrap();
    let doc_scotty = spec_dir.join("doc_store.scotty");
    assert!(
        Command::new(scotty_bin())
            .args(["build", doc_scotty.to_str().unwrap(), "-o", doc_dir.path().to_str().unwrap()])
            .status()
            .unwrap()
            .success()
    );
    let doc_cfg = std::fs::read_to_string(doc_dir.path().join("cloudflare.config.ts")).unwrap();
    assert!(doc_cfg.contains("BLOBS: bindings.r2("), "missing inferred R2 binding:\n{doc_cfg}");
    assert!(doc_cfg.contains("INDEX: bindings.kv()"), "missing inferred KV binding:\n{doc_cfg}");

    let doc_test_js = r#"
import assert from "node:assert/strict";
import worker, { ACTOR_CLASSES, TOPOLOGY, INVARIANTS, CF_BINDINGS } from "./src/index.mjs";
import { ScottySim } from "./src/runtime.mjs";

const sim = new ScottySim({
  classes: ACTOR_CLASSES,
  topology: TOPOLOGY,
  invariants: INVARIANTS,
  cfBindings: CF_BINDINGS,
  domainSamples: { DocId: ["d1", "d2"], Body: ["hello"] },
  seed: 1,
  manualFlush: false,
  bypassAccess: true,
});
const headers = { "content-type": "application/json" };

// Upload d1 -> writes to BOTH R2 (BLOBS) and KV (INDEX)!
const up = await worker.fetch(
  new Request("https://docs.example.com/stores/s1/upload", {
    method: "POST",
    headers,
    body: JSON.stringify({ id: "d1", body: "hello-r2" }),
  }),
  sim.env,
);
assert.equal(up.status, 200);
assert.equal(sim.cfState.r2.BLOBS.get("default/d1"), JSON.stringify("hello-r2"));
assert.equal(sim.cfState.kv.INDEX.get("default/d1"), JSON.stringify("Stored"));

// Duplicate upload rejected by Spock `require !self.blobs.has(id)` -> 409!
const dup = await worker.fetch(
  new Request("https://docs.example.com/stores/s1/upload", {
    method: "POST",
    headers,
    body: JSON.stringify({ id: "d1", body: "overwrite" }),
  }),
  sim.env,
);
assert.equal(dup.status, 409);

// Remove d1 -> deletes from R2 and updates KV to Deleted!
const rm = await worker.fetch(
  new Request("https://docs.example.com/stores/s1/remove", {
    method: "POST",
    headers,
    body: JSON.stringify({ id: "d1" }),
  }),
  sim.env,
);
assert.equal(rm.status, 200);
assert.equal(sim.cfState.r2.BLOBS.has("default/d1"), false);
assert.equal(sim.cfState.kv.INDEX.get("default/d1"), JSON.stringify("Deleted"));
console.log("DOC_STORE_OK");
"#;
    std::fs::write(doc_dir.path().join("test_doc.mjs"), doc_test_js).unwrap();
    let doc_out = Command::new("node").arg(doc_dir.path().join("test_doc.mjs")).output().unwrap();
    assert!(
        doc_out.status.success(),
        "doc_store test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&doc_out.stdout),
        String::from_utf8_lossy(&doc_out.stderr),
    );
    assert!(
        Command::new(scotty_bin())
            .args(["sim", doc_scotty.to_str().unwrap(), "--seeds", "25"])
            .status()
            .unwrap()
            .success()
    );

    // 2. Auction (cloudflare::alarm + Hibernatable WS)
    let auc_dir = tempfile::tempdir().unwrap();
    let auc_scotty = spec_dir.join("auction.scotty");
    assert!(
        Command::new(scotty_bin())
            .args(["build", auc_scotty.to_str().unwrap(), "-o", auc_dir.path().to_str().unwrap()])
            .status()
            .unwrap()
            .success()
    );
    let auc_test_js = r#"
import assert from "node:assert/strict";
import { ACTOR_CLASSES, TOPOLOGY, INVARIANTS, CF_BINDINGS } from "./src/index.mjs";
import { ScottySim } from "./src/runtime.mjs";

const sim = new ScottySim({
  classes: ACTOR_CLASSES,
  topology: TOPOLOGY,
  invariants: INVARIANTS,
  cfBindings: CF_BINDINGS,
  domainSamples: { Bidder: ["ada", "bea"] },
  seed: 3,
  manualFlush: false,
  bypassAccess: true,
});
const ws = await sim.connectWs("item-1", "auction");
// Bid 5 fails MIN_INCREMENT=10 -> 409!
await ws.sendJson({ action: "bid", bidder: "ada", amount: "5" });
assert.equal(ws.messages().at(-1).status, 409);
// Bid 10 succeeds, updates winner & broadcasts!
await ws.sendJson({ action: "bid", bidder: "ada", amount: "10" });
assert.equal(ws.messages().at(-1).type, "ack");
assert.equal(ws.messages().at(-1).state.highest_bid, 10);
// Close auction -> done == true; subsequent bid rejected 409!
await ws.sendJson({ action: "close" });
assert.equal(ws.messages().at(-1).done, true);
await ws.sendJson({ action: "bid", bidder: "bea", amount: "20" });
assert.equal(ws.messages().at(-1).status, 409);
console.log("AUCTION_OK");
"#;
    std::fs::write(auc_dir.path().join("test_auc.mjs"), auc_test_js).unwrap();
    let auc_out = Command::new("node").arg(auc_dir.path().join("test_auc.mjs")).output().unwrap();
    assert!(
        auc_out.status.success(),
        "auction test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&auc_out.stdout),
        String::from_utf8_lossy(&auc_out.stderr),
    );
    assert!(
        Command::new(scotty_bin())
            .args(["sim", auc_scotty.to_str().unwrap(), "--seeds", "25"])
            .status()
            .unwrap()
            .success()
    );

    // 3. JobQueue (cloudflare::queue + cloudflare::r2)
    let jq_dir = tempfile::tempdir().unwrap();
    let jq_scotty = spec_dir.join("job_queue.scotty");
    assert!(
        Command::new(scotty_bin())
            .args(["build", jq_scotty.to_str().unwrap(), "-o", jq_dir.path().to_str().unwrap()])
            .status()
            .unwrap()
            .success()
    );
    let jq_cfg = std::fs::read_to_string(jq_dir.path().join("cloudflare.config.ts")).unwrap();
    assert!(jq_cfg.contains("JOBS: bindings.queue("), "missing inferred Queue binding:\n{jq_cfg}");
    assert!(jq_cfg.contains("RESULTS: bindings.r2("), "missing inferred R2 binding:\n{jq_cfg}");
    assert!(
        Command::new(scotty_bin())
            .args(["sim", jq_scotty.to_str().unwrap(), "--seeds", "25"])
            .status()
            .unwrap()
            .success()
    );
}
