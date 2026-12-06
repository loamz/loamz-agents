# Who builds what (Agents in Rust, 2026-11-29)

One branch per lane, branched from `task/agents-rust`; the lead reviews against git and merges. Never push. Write a handoff note in `notes/` when done.

| Lane | Who | Owns (only these files) | Migration |
|---|---|---|---|
| Core: kernel, stores for threads/agents/audit, server for threads/agents, Data client, workflows, governance | Lead | `rs/crates/kernel`, `stores/src/{threads,agents,audit}.rs`, `server/src/{threads,agents,data,member,auth}.rs`, `rs/crates/workflows` (new) | 0001 to 0003, 0006 (workflows), 0007 (governance) |
| Knowledge | Codex | `rs/crates/knowledge`, `stores/src/knowledge.rs`, `server/src/knowledge.rs` | 0004 |
| MCP tools and secrets | Codex | `rs/crates/mcp` (new), `server/src/mcp.rs`, `stores/src/connections.rs` | 0005 |
| Agents console (Next.js) | Antigravity | `loamz-agents/web` (new) | none |
| Data spec from code | Codex | `loamz-data` (`tasks/cx-data-openapi.md`) | none |

Shared rules for every lane:
- **Dependencies (owner's rule, security first).** Every library must be **official or backed by a popular community team** (an organisation or a crate everyone uses: tokio-rs, serde-rs, RustCrypto, hyperium, launchbadge and the like). Anything else is not imported: write the few lines ourselves. A dependency runs inside the process that holds the keys and customers' data; one nobody else reads is a supply-chain risk we cannot review later. Do not write what a backed library already does well either (use `sqlx`, `reqwest`, `rmcp`; do not hand-roll SQL drivers, HTTP or protocol code). Every direct dependency needs an entry in `rs/DEPENDENCIES.toml` in the same change (who backs it, why we need it); `scripts/check-deps.py` and `cargo deny check` (advisories, unmaintained crates, licences, crates.io only) must pass, and so must `cargo audit`. A new dependency also gets a line in your handoff note saying what else was looked at.
- **One capability, one contract; engines are adapters.** Text search, vector search, model calls, secrets, storage: each is a trait in the pure crate that says what is wanted (`PassageIndex`, `Model`, `Embedder`, `SecretStore`), and each engine does it its own way behind it (PostgreSQL `tsvector` and pgvector, SQLite FTS5, memory; OpenAI, another vendor later). Callers and tests only know the trait; swapping an engine changes one adapter and nothing else. Anything built on top of two answers (fusing words and meaning) is written once above the trait.
- Separation of concerns as in the crates: `kernel` and `knowledge` are pure (no database, no web, no vendor), `stores` is the only place with SQL, `server` is the only place with HTTP. A new part is a trait in the pure crate, an implementation behind it, and the smallest wiring.
- Every change and its audit entry are one database transaction (`audit::record` inside the store's transaction); a person's data is always read by workspace and person; a thing a caller may not see is "not found".
- SQL is written once in the portable subset (TEXT ids, BIGINT numbers, `$1`); tests run on real SQLite; no stand-ins in the product (a test double of a trait is fine, in tests).
- The API document is generated from the handlers (`#[utoipa::path]`); `target/debug/loamz-agents openapi > specs/agents/v1/openapi.yaml`; `tests/it/contract.rs` holds code and document equal. Names are clean (`Agent`, not `AgentOut`). Everything is `/api/v1`.
- Keep it simple: the smallest design that removes the most work, no framework of your own, no speculative options. Tests under two minutes; `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` clean.
