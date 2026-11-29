# Brief for Codex: MCP tools and secrets for agents

Read `tasks/lanes.md`, `notes/agents-rust-design.md`, and `rs/crates/server/src/{tools,agents,data}.rs`.

## What to build
A workspace can connect **MCP servers** (Model Context Protocol), and agents can be given their tools.

1. Library: the official Rust SDK `rmcp` from the Model Context Protocol organisation (client side, streamable HTTP; Loamz Data already uses its server side, see `loamz-data/server/server/src/ai/mcp`). Do not write protocol code. Add `rmcp` to `rs/DEPENDENCIES.toml` (backed by: the `modelcontextprotocol` organisation) and run `cargo deny check` and `cargo audit`.
2. Secrets are OpenBao's and nowhere else (as in Data's `kernel/secrets.rs`): a connection's credential is stored in OpenBao KV v2 and the database keeps only its reference (`path#key`). Write a thin client over `reqwest` for the KV v2 calls behind a small `SecretStore` trait in the server crate, as Data does in `loamz-data/server/server/src/kernel/secrets.rs` (read it and follow it); no third-party OpenBao crate, because it would sit in the path of every secret; the settings name OpenBao's address and the server's login like Data's (`LOAMZ_AGENTS_OPENBAO_ADDR`, token file or AppRole). Never print or log a secret; a secret is shown to nobody after it is set.
3. Migration `0005_connections.sql`, `stores/src/connections.rs`: connections (workspace, owner, name, url, secret reference, created); changes with audit in the transaction.
4. `server/src/mcp.rs` (`utoipa`): list/create/delete connections (members see names and tools, never credentials; the owner or a workspace admin changes them), `GET /connections/{id}/tools` (what the server offers, read live with a short timeout), and a `test` call.
5. Tools from connections appear to agents as `mcp.<connection>.<tool>` in the tools list and in `agents.rs`'s check of an agent's tool names; at run time `tools.rs` builds them from the connection (one `Tool` per MCP tool; arguments are the tool's own JSON schema; the answer is the text the tool returns, cut to the same limit as the Data tools).
6. Tests: an `rmcp` server written in the test (in-process, on a random port) with two tools; discovery; a run of the scripted model calling one; a secret never appears in any API answer or log line; a non-member finds nothing.

## Done when
Tests pass on SQLite, clippy and fmt clean, spec regenerated, and `notes/cx-agents-mcp.md` says what was built and what libraries were chosen and why.
