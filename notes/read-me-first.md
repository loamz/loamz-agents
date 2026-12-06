# Read me first (2026-12-06)

## What this is
Loamz Agents is now a Rust server (`rs/`) with a Next.js console (`web/`). Python is still in the repo, but nothing new uses it. The API is the product: `/api/v1`, spec in `specs/agents/next/openapi.yaml` (generated from the code; a test keeps them equal).

## The one branch to read
`task/agents-rust` in `loamz-agents`. Everything finished is merged into it and pushed. Other branches are leftovers or waiting:

| Branch | Repo | State |
|---|---|---|
| `task/agents-rust` | loamz-agents | **the stable one**: Rust server, console, Marketplace, voice, HTTPS overlay, Rust CI |
| `task/delete-python` | loamz-agents | deletes Python; **do not merge** until `notes/delete-python.md` is done |
| `task/cp-agents-security` | loamz-agents | lockfile fixes for the Python `main` only |
| `task/data-openapi`, `task/cp-data-ci` | loamz-data | Data spec from code; CI repairs |
| `task/cx-rust-agents` | loamz-chat | Chat frames the Rust console |
| `task/chat-rust-agents` | loamz-deploy | deploy config for that |
| `task/cx-sdk` (folder `loamz-rs-cx`) | local only | Rust/Go/TS/Python clients; **parked** |

## What works (verified)
- Chat, thread rename and delete, agent cards and templates, three token limits (5 hours, 7 days, 30 days).
- Marketplace (53 listings), installs with allow/ask/block; installed skills and web tools reach the plain assistant.
- Voice in the API (transcribe, speak, live key); mic and speak buttons in the console.
- Tests: Rust on SQLite and PostgreSQL 19, web 39 tests, `cargo deny`, `cargo audit`.

## What is not proven
- Real voice (microphone, playback) with a real speech provider.
- CI on GitHub: it runs only on a pull request. Open one from `task/agents-rust` into `main`.
- Chat framing the Rust console in production; the sandbox (gVisor) test on a clean runner.

## Try it
Console: http://localhost:8011, user `admin`, password in `deploy/compose/standalone/secrets/admin_password`. The model there is a stub that echoes. Restart: `cd deploy/compose/standalone && docker compose -f compose.yml -f compose.code.yml -f check/compose.check.yml up -d --build`.

## Decisions waiting for you
1. The self-host "cell" compose in `deploy/compose` still builds the Python image: port it to Rust or drop it.
2. Open the pull request, then delete Python.
3. Real OpenAI key run (your own key file).
