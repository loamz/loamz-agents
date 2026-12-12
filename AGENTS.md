# Instructions for coding agents (Codex, Antigravity and others)

Read `CLAUDE.md` first: its rules are for everyone, not only Claude. Work on one brief from `tasks/`, in your own worktree and branch.

## Stack (owner rule, 2026-12-12)

One backend language and one web stack, chosen for low memory and CPU use:

- **Backend: Rust.** Every server and service we write. No Go, and no new Python or Node services.
- **Web: TypeScript + React, built by Vite into static files** that Caddy or a Rust server serves. No Next.js, no server rendering, no Node at runtime.
- **Python only as an attachment:** the document reader, the tools we run (MLflow, Airflow, Superset) and user code in sandboxes. SDKs are written in their users' language.
- The console still uses Next.js until `tasks/cx-console-vite.md` is done; after that, `web/` is Vite like the rest.
