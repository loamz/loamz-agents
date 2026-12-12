# loamz-agents

The Agents server in Rust (`rs/`), its console (`web/`), the document reader (`reader/`, the only Python), the API spec (`specs/agents/v1`) and deployment (`deploy/`).

- How code is written: `docs/standards.md` (layers, patterns, errors, size). Read it before changing the server.
- Gate: `cd rs && cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`; `cd web && pnpm gen:api && pnpm exec tsc --noEmit && pnpm test && pnpm build`.
- The OpenAPI file is generated: `make spec`. A test fails when it is stale.
- Dependencies: official or popular only; each direct Rust dependency has an entry in `rs/DEPENDENCIES.toml` (`python3 scripts/check-deps.py`).
- Reader: `cd reader && uv run pytest -q` (Python 3.13). Use `uv`, never `pip`.
- Never commit secrets: `.env*`, `*.pem`, `.workspace/` are ignored. Pushes and releases are done by the owner.
- No backward compatibility is needed: delete old code instead of shimming. APIs are versioned (`/api/v1`) and errors are RFC 9457.

## Stack (owner rule, 2026-12-12)

One backend language and one web stack, chosen for low memory and CPU use:

- **Backend: Rust.** Every server and service we write. No Go, and no new Python or Node services.
- **Web: TypeScript + React, built by Vite into static files** that Caddy or a Rust server serves. No Next.js, no server rendering, no Node at runtime.
- **Python only as an attachment:** the document reader, the tools we run (MLflow, Airflow, Superset) and user code in sandboxes. SDKs are written in their users' language.
- The console still uses Next.js until `tasks/ag-console-vite.md` is done; after that, `web/` is Vite like the rest.
