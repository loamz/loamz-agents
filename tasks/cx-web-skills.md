# Codex: web search, web fetch and skills

Branch from `task/agents-rust` in your own worktree: `git worktree add ../loamz-agents-web -b task/cx-web-skills task/agents-rust`. Work only there. Do not push.
Read `tasks/lanes.md` (dependency rule), `notes/agents-rust-design.md`, `rs/crates/server/src/tools.rs`, and for ideas only (not a spec) `server/runtime/src/loamz/runtime/toolkit/{web,skills}`.

## Web
- `web_fetch`: a URL to readable text. **No server-side request forgery**: https only (http behind a setting), public addresses only, resolved once and pinned (as `rs/crates/mcp` does; share that code, do not copy it), no redirects to anywhere unchecked, size and time limits. HTML to text with a popular, maintained crate.
- `web_search`: a `SearchProvider` contract (in a pure crate) with one adapter for the provider the Python code used most (look; Tavily or Exa), called over `reqwest`, no vendor SDK. The key comes from `secret("LOAMZ_AGENTS_SEARCH_API_KEY")` (env or `_FILE`). With no key the tool is not offered.
- Both are tools an agent is given by name, listed by `GET .../tools`, off unless an operator enables web access (`LOAMZ_AGENTS_WEB=on`).

## Skills
- A skill is a `SKILL.md` (front matter name and description, then instructions). A workspace's skills are stored in the database (per workspace lock and audit like every change: see `stores/src/db.rs` `change()`), versioned like agents; an agent version names the skills it uses; their names and descriptions go into the instructions, and a `read_skill` tool returns one's full text.
- Ship the useful ones from `toolkit/skills/*` as built-in, real content (skills are expertise, not "summarize" or "translate").
- No scripts run from a skill (that comes with the sandbox).

## Gate
As in `tasks/lanes.md`, on SQLite and `LOAMZ_TEST_POSTGRES`. Migration number `0014`. Shared files (`lib.rs`, `tools.rs`, `agents.rs`, `openapi.rs`, `tests/common.rs`): the minimum wiring, in a separate commit called "shared wiring". Regenerate `specs/agents/next/openapi.yaml` and `web/src/lib/api-types.ts`. Write `notes/cx-web-skills.md`.
