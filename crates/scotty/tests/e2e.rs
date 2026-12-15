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

    // Verify Cloudflare Workers security invariants in wrangler.jsonc.
    let wrangler = std::fs::read_to_string(tmp.path().join("wrangler.jsonc")).unwrap();
    assert!(wrangler.contains("\"workers_dev\": false"), "workers_dev must be false");
    assert!(wrangler.contains("\"preview_urls\": false"), "preview_urls must be false");
    assert!(wrangler.contains("new_sqlite_classes"), "DO classes must use SQLite");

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

    // Verify require guard rejects posting before joining (409) and allows after joining (200).
    let test_js = r#"
import assert from "node:assert/strict";
import worker, { ACTOR_CLASSES, TOPOLOGY, INVARIANTS } from "./src/index.mjs";
import { ScottySim } from "./src/runtime.mjs";

const sim = new ScottySim({
  classes: ACTOR_CLASSES,
  topology: TOPOLOGY,
  invariants: INVARIANTS,
  domainSamples: { User: ["ada", "bea"] },
  seed: 7,
  manualFlush: false,
  bypassAccess: true,
});
const env = sim.env;
const headers = { "content-type": "application/json" };

// Post before join must fail `require user in self.members` with 409!
const badPost = await worker.fetch(
  new Request("https://chat.example.com/rooms/lobby/post", {
    method: "POST",
    headers,
    body: JSON.stringify({ user: "ada" }),
  }),
  env,
);
assert.equal(badPost.status, 409);

// Join -> 200, duplicate join -> 409, post -> 200 (msg_count == 1).
assert.equal((await worker.fetch(new Request("https://chat.example.com/rooms/lobby/join", {
  method: "POST", headers, body: JSON.stringify({ user: "ada" }),
}), env)).status, 200);
assert.equal((await worker.fetch(new Request("https://chat.example.com/rooms/lobby/join", {
  method: "POST", headers, body: JSON.stringify({ user: "ada" }),
}), env)).status, 409);
const okPost = await worker.fetch(new Request("https://chat.example.com/rooms/lobby/post", {
  method: "POST", headers, body: JSON.stringify({ user: "ada" }),
}), env);
assert.equal(okPost.status, 200);
const postJson = await okPost.json();
assert.equal(postJson.state.msg_count, 1);
console.log("E2E_CHAT_OK");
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
    assert!(String::from_utf8_lossy(&out.stdout).contains("E2E_CHAT_OK"));

    let sim_out = Command::new(scotty_bin())
        .args(["sim", scotty_file.to_str().unwrap(), "--seeds", "25", "--json"])
        .output()
        .unwrap();
    assert!(sim_out.status.success());
}
