# scotty

- Scotty is an edge-native distributed actor compiler built on top of [Spock](https://github.com/leostera/spock): `.spock` stays the pure, verifiable source of truth (RFD0026 actors, mailboxes, invariants, faults), and `.scotty` adds the deployment/realization layer that compiles those actors directly to Cloudflare Workers + Durable Objects (SQLite).
- Integration: direct to `main` (small, tested commits). Run Cargo through `cargo gc`: `cargo gc test --workspace`, `cargo gc clippy --workspace --all-targets`.
- Security invariant: generated Cloudflare Worker configs MUST always set `workers_dev: false` and `preview_urls: false` and require custom domains + Cloudflare Access.
- Design decisions live in `docs/rfds/`: start with `RFD0001-scotty-language.md`.
- Keep `.spock` files 100% standard Spock syntax—never add runtime-only keywords to `.spock`.
