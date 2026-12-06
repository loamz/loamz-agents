# Codex: the code interpreter's sandbox service (gVisor)

Branch from `task/agents-rust` in your own worktree: `git worktree add ../loamz-agents-sandbox -b task/cx-sandbox task/agents-rust`. Work only there. Do not push.
Read `tasks/lanes.md` (dependency rule), `notes/agents-rust-design.md`, and Data's runner, whose gVisor code you should reuse (copy it with its tests; do not depend on the loamz-data checkout): `../loamz-data/server/runner/src/{exec.rs,spec.rs,commit.rs,check.rs}` and `../loamz-data/server/runner/rootfs/`.

## What it is
A new crate `rs/crates/sandbox` (library + binary `loamz-sandbox`): runs model-written Python in gVisor (`runsc`). **The only engine is gVisor** (decided). It is a separate process from the agents server: it holds no model key, no database, no user token. Open source users run it without Loamz Data.

## Contract (HTTP on loopback or an internal network, bearer token from a file; RFC 9457 errors; `utoipa` OpenAPI written to `specs/sandbox/v1/openapi.yaml` with a test holding it equal, like `rs/crates/server/tests/contract.rs`)
- `POST /v1/sessions` `{"id": "<caller's id, [A-Za-z0-9_-]{1,64}>", "mounts": [{"target": "/workspace", "source": "<path relative to the service's data root>", "read_only": false}]}` → 201. Same id with the same mounts is idempotent.
- `POST /v1/sessions/{id}/exec` `{"code": "...", "timeout_ms": 30000}` → `{"ok": bool, "stdout": "", "stderr": "", "truncated": bool, "files": [{"path": "", "size": 0}]}` (`files`: new or changed under `/workspace`).
- `DELETE /v1/sessions/{id}`; `GET /healthz`.
- Also a Rust trait in the crate's library, `CodeRunner` (open, exec, close), with this service's HTTP client as its first adapter: a Loamz Data adapter comes later.

## Behaviour
- **Stateful**: one long-lived Python process per session; variables survive between calls. A call that times out or crashes the process kills the session, and the next call says so.
- Mounts: `source` must resolve inside the data root (`openat2` `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS`, as `commit.rs` does); nothing else of the host is visible; the root filesystem is read-only; `/tmp` is a size-limited tmpfs.
- **No network.** No option to turn it on in this task.
- Limits per session: memory, CPU, processes, output bytes, wall time per call; a cap on sessions; idle sessions are closed (default 10 minutes). Use cgroups where the host allows; refuse to start without limits unless a setting says development.
- The platform is a setting (`systrap` default; WSL2 needs `ptrace`).
- A session's process gets no environment of the service.

## Gate
`cargo fmt`, `clippy -D warnings`, tests, `cargo deny check`, `cargo audit`, `python3 scripts/check-deps.py`. Real gVisor tests run when `LOAMZ_RUNSC` and `LOAMZ_ROOTFS` are set (this machine: `~/.cache/loamz/runsc`, `~/.cache/loamz/rootfs`, platform `ptrace`): state survives between calls; a file written in `/workspace` is on the host; a read-only mount refuses writes; no network; a symlink out of the root is refused; fork bomb and memory limits (or say why they could not be tested here). Report measured start and call latency.
Write `notes/cx-sandbox.md`: how to run it, and whether it works inside a plain Docker container (try it; say exactly which privileges it needed).
Do not touch `rs/crates/server` or `stores`: the lead wires the tool in.
