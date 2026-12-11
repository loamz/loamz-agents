# loamz-agents

The Agents server in Rust (`rs/`), its console (`web/`), the document reader (`reader/`, the only Python), the API spec (`specs/agents/v1`) and deployment (`deploy/`).

- How code is written: `docs/standards.md` (layers, patterns, errors, size). Read it before changing the server.
- Gate: `cd rs && cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`; `cd web && pnpm gen:api && pnpm exec tsc --noEmit && pnpm test && pnpm build`.
- The OpenAPI file is generated: `make spec`. A test fails when it is stale.
- Dependencies: official or popular only; each direct Rust dependency has an entry in `rs/DEPENDENCIES.toml` (`python3 scripts/check-deps.py`).
- Reader: `cd reader && uv run pytest -q` (Python 3.13). Use `uv`, never `pip`.
- Never commit secrets: `.env*`, `*.pem`, `.workspace/` are ignored. Pushes and releases are done by the owner.
- No backward compatibility is needed: delete old code instead of shimming. APIs are versioned (`/api/v1`) and errors are RFC 9457.
