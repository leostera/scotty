# scotty 🛸

**Beam Spock actors straight to Cloudflare Durable Objects.**

Write your distributed protocol once in pure [Spock](https://github.com/leostera/spock) (`.spock`, RFD0026 actors), verify every state and failure mode with `spock check` / `spock prove`, then add a `.scotty` binding file to compile those exact actors into runnable **Cloudflare Workers + SQLite Durable Objects**—with zero spec-to-code drift.

## How it works

1. **Logic stays pure (`.spock`):** Define `actor`s, `struct` topologies, `send`/`send_all`/`receive`, invariants, mailboxes (`Ordered`/`Selective`/`Unordered`, `RepeatsAllowed`/`Deduplicated`, `Ephemeral`/`Durable`, `Cap(N)`), and `faults = [drop, duplicate, reorder, crash]`.
2. **Realization is additive (`.scotty`):** Bind uninterpreted domain types to concrete runtime types (`type RM = String`), map each `actor` to a SQLite Durable Object, resolve `any { ... }` choices via HTTP routes, `auto` guards, DO `alarm()` timeouts, or JS/TS decision hooks, and configure custom domains + Cloudflare Access (`workers_dev = false`).
3. **Compile & simulate:** `scotty build` emits a self-contained Cloudflare `cf` project (`cloudflare.config.ts`, `vite.config.ts`, `package.json`, `src/index.mjs`, `src/runtime.mjs`) so you can run `cf dev` or `cf deploy` directly. `scotty sim` runs the exact generated DO classes under a deterministic DO simulator with eviction and network fault injection while asserting your `.spock` invariants on every step.

## Quick start

```sh
cargo gc build --release -p scotty

# Inspect resolved actor topology and structural message interfaces
./target/release/scotty inspect examples/chat.scotty

# Verify the linked Spock spec + validate .scotty bindings
./target/release/scotty check examples/chat.scotty

# Compile to a self-contained Cloudflare `cf` project + spec-driven CLI (`bin/cli.mjs`)
./target/release/scotty build examples/chat.scotty -o dist/chat
./dist/chat/bin/cli.mjs --help
./dist/chat/bin/cli.mjs --sim ws room --room-id lobby   # live local REPL (no server needed)
cd dist/chat && bun install && cf dev                   # or: CHAT_DOMAIN=... cf deploy

# Run deterministic DO simulation (evictions, drops, duplicates, reordering)
./target/release/scotty sim examples/two_phase.scotty --seeds 50 --faults drop,duplicate,reorder,crash

# Full preflight (spock check + DO-DST + Access verification) + `cf deploy`
./target/release/scotty deploy examples/chat.scotty --domain chat.example.com --dry-run
```

## Architecture

- `crates/scotty_syntax` — Lexer, parser, and AST for `.scotty` files.
- `crates/scotty_ir` — Links `.spock` (via `spock_syntax`) + `.scotty`, validates actor/message/model/security contracts.
- `crates/scotty_codegen` — Compiles validated deployments to a Cloudflare `cf` project (`cloudflare.config.ts`, `vite.config.ts`, `package.json`, SQLite DO JS, and `ScottySim`).
- `crates/scotty` — CLI (`inspect`, `check`, `build`, `sim`, `deploy`).
- `docs/rfds/RFD0001-scotty-language.md` — Language design, DO mapping, fault/mailbox contract, and roadmap.

## License

MIT, in [`LICENSE`](LICENSE).
