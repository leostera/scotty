# RFD 0001: Scotty — Edge-Native Distributed Actors from Spock Specifications

- **Status:** Draft / Prototyping (v0.1)
- **Author:** Leo + Scotty
- **Crates affected:** `scotty_syntax`, `scotty_ir`, `scotty_codegen`, `scotty`

## 1. Summary

Scotty is an edge-native compiler and runtime that turns pure [Spock](https://github.com/leostera/spock) actor specifications (Spock RFD0026) directly into runnable **Cloudflare Workers + SQLite Durable Objects** (JavaScript). A `.spock` file remains 100% pure, unmodified, and verifiable by vanilla `spock`; a companion `.scotty` file supplies the additive realization layer—concrete types, Durable Object topology, HTTP/alarm/auto triggers, JS decision hooks for nondeterministic `any` choices, side-effect hooks, and Cloudflare deployment configuration.

## 2. Motivation

Spock closes the gap between design and implementation via `spock trace` and `spock test`, but authors still write the distributed system twice: once in `.spock` and once in TypeScript/Rust for Cloudflare Workers & Durable Objects. Subtle runtime bugs—forgotten SQLite persistence on eviction, missing outbox retries, duplicate RPC delivery, selective receive ordering, or violated preconditions—creep in across that boundary.

With Spock RFD0026 introducing first-class `actor` declarations, structural `receive` interfaces, orthogonal mailbox axes (`Ordered`/`Selective`/`Unordered`, `RepeatsAllowed`/`Deduplicated`, `Ephemeral`/`Durable`, `Cap(N)`), and fault injection (`drop`, `duplicate`, `reorder`, `crash`), the specification already contains the complete actor state machine and message protocol. Scotty compiles that state machine directly to Durable Objects so the verified protocol *is* the deployed code.

## 3. Goals and Non-Goals

### Goals
- **Zero pollution of `.spock`:** Every `.spock` file remains valid vanilla Spock without runtime annotations.
- **1:1 mailbox & fault fidelity:** Generated Durable Object SQLite tables (`_scotty_state`, `_scotty_inbox`, `_scotty_outbox`, `_scotty_seen`) implement the exact RFD0026 mailbox and crash semantics verified in Spock.
- **Refinement-by-construction for `any`:** Runtime JS hooks and triggers can only select among transitions already permitted by the `.spock` actor; `require` guards execute atomically before SQLite commit.
- **Deterministic DO simulation (`scotty sim`):** Run the exact generated DO JS classes under deterministic DO eviction, RPC drop/duplication/reordering, and alarm jitter while checking compiled `.spock` invariants on every step.
- **Secure-by-default Cloudflare deployment:** Always emit `workers_dev: false`, `preview_urls: false`, and Access-protected custom domains.

### Non-Goals (v0.1)
- Replacing general-purpose TypeScript/Rust for CPU-heavy business logic (Scotty calls JS/TS modules cleanly via `decide` and `after` hooks).
- Multi-cloud or bare-metal runtime targets in v0.1 (Cloudflare Workers + Durable Objects first; P2P mesh runtime is future work while `spockd` mesh / `spock-cloud` handle distributed checking/proving/sim).

## 4. Guide-Level Explanation

Given a pure RFD0026 Two-Phase Commit spec `two_phase.spock` defining `actor TM(TMState)`, `actor ResourceManager(RMState)`, `struct TwoPhase { tm: TM, rms: Map<RM, ResourceManager> }`, and `model durable_object`:

```rust
use two_phase;

type RM = String;

app TwoPhaseApp {
    domain = env("TWO_PHASE_DOMAIN");
    access = required;

    topology TwoPhase[tx_id: String] {
        model = durable_object;
        mailbox = [Ordered, Durable, Deduplicated];

        durable_object tm(TM) {
            state = sqlite;
            auto commit;
            timeout 30s -> abort;
        }

        durable_object rms(ResourceManager) {
            state = sqlite;
            decide from "./two_phase_hooks.mjs" as decideResourceManager;
        }
    }

    route POST "/tx/:tx_id/start" -> TwoPhase[tx_id].start(body.rms);
    route POST "/tx/:tx_id/abort" -> TwoPhase[tx_id].tm.abort();
    route GET  "/tx/:tx_id"       -> TwoPhase[tx_id].state();
}
```

Running `scotty build examples/two_phase.scotty` generates a self-contained Cloudflare `cf` project:
- `cloudflare.config.ts`: Typed `cf/config` declaring SQLite Durable Object bindings & exports, `workersDev: false`, `previewUrls: false`, and custom domain routing.
- `vite.config.ts` & `package.json`: `@cloudflare/vite-plugin` + `cf` scripts (`cf build`, `cf dev`, `cf deploy`).
- `src/index.mjs`: Router Worker + `export class TM extends ScottyDurableObject` + `export class ResourceManager extends ScottyDurableObject`.
- `src/runtime.mjs`: Transactional SQLite actor runtime (with Hibernatable WebSockets) + `ScottySim` deterministic simulator.

## 5. Reference-Level Explanation

### 5.1 Actor-to-Durable-Object Mapping

| Spock RFD0026 Construct | Generated Cloudflare DO Runtime |
| --- | --- |
| `actor A(S)` | `export class A extends DurableObject` |
| `struct Topo { f: A, g: Map<Id, B> }` | Topology keyed by `scope_id`: `f` → `A[scope_id]`, `g[id]` → `B["${scope_id}:${id}"]` |
| `self()` | Actor's own key `id` stored in `_scotty_meta` |
| `init()` | Lazy initialization inside first atomic SQLite turn |
| `done(self)` | Terminal predicate; halts alarms and clears `_scotty_inbox` under `Ephemeral` |
| `require cond;` | Evaluated in memory before SQLite commit; failure leaves state untouched (no sends escape) |
| `send(target, Msg(..))` | Appended to `_scotty_outbox` in the same SQLite transaction as `_scotty_state`; flushed via DO RPC + `alarm()` retry |
| `send_all(Id, Msg(..))` | Iterates registered peer IDs in `_scotty_meta` and enqueues one outbox entry per peer |
| `receive { V(x) [if g] => body }` | Dequeues from `_scotty_inbox` per `Ordered` / `Selective` / `Unordered` |
| `RepeatsAllowed` / `Deduplicated` | Optional `_scotty_seen` message-ID / payload dedup gate |
| `Ephemeral` / `Durable` | In-memory vs. SQLite `_scotty_inbox` and wipe-on-`done` rule |
| `Cap(N)` | Rejects enqueue when `_scotty_inbox` size ≥ `N` |

### 5.2 Resolving Nondeterminism (`any`)

Spock `actor` `loop(self)` bodies use `any { ... }` to allow multiple enabled steps:
1. **`receive { ... }` arms** run automatically whenever a message arrives via DO RPC `deliver(msgId, msg)` or when draining `_scotty_inbox` after a state transition.
2. **Named `action` calls (`self.commit()`, `self.abort()`)** bind in `.scotty` to:
   - HTTP routes (`route POST "/tx/:tx_id/abort" -> TwoPhase[tx_id].tm.abort();`),
   - `auto <action>;` (re-evaluated after every commit; fires as soon as its `require` guards hold),
   - `timeout <dur> -> <action>;` (schedules a DO `alarm()`).
3. **Unnamed local `any` branches** (e.g., `ResourceManager` choosing between preparing and aborting) bind to a `decide from "./hooks.mjs" as fnName;` JS hook returning the chosen branch index (or branch tag). Because the compiled transition only executes one of the `.spock` branches after validating its `require` guards, JS hooks cannot forge illegal states.

### 5.3 Durability & Fault Contract Verification

`scotty check` validates two layers:
1. **Static binding check (`scotty_ir`):** Every referenced `struct`, `actor`, `action`, `model`, and domain type exists in `.spock`; security invariants (`access = required`, no `workers_dev`) hold; if `state = volatile` is declared on an actor, the linked Spock `model` must include `faults = [crash]`.
2. **Formal spec check (`spock check`):** Invokes `spock` (locally or via `--cloud` on `spockd` P2P mesh / `spock-cloud`) on the linked `.spock` model.

### 5.4 Deterministic DO Simulation (`scotty sim`)

`scotty sim` executes the exact generated JS DO classes inside an in-memory Cloudflare DO harness (`ScottySim`) with:
- Deterministic PRNG seeded by `--seeds N`,
- Simulated per-DO SQLite storage with atomic rollback,
- Fault injection: DO eviction/restart (`crash`), RPC drop (`drop`), RPC duplication (`duplicate`), out-of-order delivery (`reorder`), and alarm progression,
- Invariant oracle: compiles every `fn(self) -> Bool` invariant on the topology `struct` to JS and asserts it after every single actor step.

## 6. Security and Privacy

- Generated `cloudflare.config.ts` unconditionally sets `workersDev: false` and `previewUrls: false`.
- `access = required` injects an Access JWT header presence check (`Cf-Access-Jwt-Assertion`) on the Router Worker (fail-closed in production; bypassable only in explicit local simulation).
- Internal DO RPCs (`deliver`, `_state`, `_step`) are only callable via DO stub bindings, never directly exposed on public routes unless explicitly mapped.

## 7. Drawbacks and Alternatives

- **Drawback:** Restricting actors to `.spock`'s pure transition subset means complex I/O lives in JS hooks (`decide` / `after`), whose internal side effects are outside Spock's model checker.
- **Alternative 1 (Single unified `.scotty` language):** Rejected because mixing HTTP routes, SQLite config, and JS FFI into `.spock` breaks vanilla `spock` tooling (LSP, SMT proofs, GPU checker, TLA+ migration).
- **Alternative 2 (WASM compilation instead of JS):** Deferred—JS gives zero-friction DO SQLite, Hibernatable WebSockets, Cloudflare bindings, and readable debug output. WASM remains a clean future codegen backend over `scotty_ir`.

## 8. Future Possibilities

- Hibernatable WebSocket rooms (`route WS`) with `after <action>` broadcasts.
- Distributed `scotty sim --cloud` sharding across `spockd` P2P SWIM mesh and `spock-cloud` Dynamic Workers.
- Continuous live trace conformance (`_scotty_trace` → `spock trace`).
- Multi-runtime backends (local `scottyd` P2P mesh actors alongside Cloudflare DOs).
