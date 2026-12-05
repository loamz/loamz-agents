# Brief for Codex: the Rust SDK (`loamz-rs`)

Work in your own worktree: `git -C ../loamz-rs worktree add ../loamz-rs-cx -b task/cx-sdk` (repo `loamz-rs`, today a 14-line placeholder). Do not push. Do not edit other repos.

## What
A Cargo workspace that is the Rust client of the Loamz REST APIs, generated from the specs, with a small hand-written core:
- `loamz-core`: a credential trait (bearer token from a value, from `LOAMZ_TOKEN`, from `LOAMZ_TOKEN_FILE`; re-read on every call so a refreshed file works), retries with backoff on 429/5xx for idempotent calls (honour `Retry-After`; a 429 that says a quota is spent is not retried), problem+json (RFC 9457) errors as one error type, base URL from `LOAMZ_URL`, workspace from `LOAMZ_WORKSPACE`.
- `loamz-agents`: client generated from `loamz-agents/specs/agents/next/openapi.yaml` (vendor a copy into `contracts/` with its sha256 and source commit, as `loamz-python/contracts/vendor.sh` does). Hand-written on top: streaming of `threads_send_message` (server-sent events: `run.started`, `message.delta`, `tool.started`, `tool.finished`, `run.completed`, `run.failed`) as a `Stream`, resume with `GET .../runs/{run}/events?after=<last id>`, file upload/download.
- `loamz-data`: same, from `loamz-data/specs/data/v1/openapi.yaml` (large; generated code is checked in).
- umbrella crate `loamz` re-exporting both with `Client::from_env()`.
The Python SDK in `loamz-python` is the reference for names and behaviour (`sdk/python/core`, `sdk/python/agents`).

## The known problem
`progenitor` reads OpenAPI 3.0 and our specs are 3.1. Decide: down-convert in the generation script with a well-backed tool, or another generator. Rule: **official or popular, community-backed tools only**; say what else you looked at in the handoff. Do not hand-write a generator.

## Gate
`cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test`, `cargo deny check`, `cargo audit`; a script regenerates from the vendored specs and CI fails on a diff. An example `examples/chat.rs` that signs in with a token, starts a thread and prints the streamed answer; **run it against a real Agents server** (`loamz-agents/deploy/compose/standalone`, canned model: `docker compose -f compose.yml -f check/compose.check.yml up -d --build`; ask the lead for a token) and paste its output in the handoff. Do not claim a check you did not run.
Handoff note: `notes/cx-rust-sdk.md` in `loamz-rs`.
