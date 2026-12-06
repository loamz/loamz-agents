# Loamz Chat switches to the Rust Agents server (Codex)

Repos: `loamz-chat` (private, worktree `loamz-chat-cx`, branch `task/cx-rust-agents`), `loamz-deploy`. Do not push; no secrets; no new dependency unless official or popular.

Goal: one set of code. Chat shows the Rust Agents console, framed, instead of its own bundled agent screens and Marketplace. After this, nothing in Chat calls the Python Agents server, so Python can be deleted.

State: commit `fd91bb1` already framed the Rust console and deleted the bundled screens (28k lines); `c4d9812` put them back because Python was still needed. Start from `fd91bb1`'s idea, not from scratch: revert `c4d9812`, then fix what it was put back for.

Do:
1. Frame the Rust console in Chat the way Loamz Data does (`loamz-data/web/src/components/AgentFrame.tsx`: `agents-ready` / `agents-token` messages). Marketplace and voice now live in the Rust console (`/marketplace`, mic and speak in chat), so the bundled copies go.
2. Bridge: it sends to Rust threads already. Add `BRIDGE_AGENTS_WORKSPACE` and `BRIDGE_AGENT_ID` to `loamz-deploy` (it still sets `BRIDGE_AGENTS_URL=http://127.0.0.1:8000`) and to the bridge's docs/tests; the Rust server's address and port come from `loamz-agents/deploy/compose/standalone`.
3. Remove every other call to the Python server and any Python-only setting. List what you removed.
4. Keep the messenger look; chat, calls and the rest of Chat do not change. Screenshots before/after for each screen you touched, taken from the real old Chat.

Gate: Chat's own tests (bridge tests need a Postgres 16 `DATABASE_URL`), web typecheck/tests/build, `cargo` fmt/clippy/test. Check against the standalone Agents stack (`127.0.0.1:8011`, Keycloak 8083; sign in as `admin`, password in `loamz-agents/deploy/compose/standalone/secrets/admin_password`, never print it): sign in, send a message through the bridge, see the thread in the Rust console.
Report what you did not verify. Handoff note in `notes/`.
