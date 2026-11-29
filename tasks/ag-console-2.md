# Brief for Antigravity: the rest of the Agents console, and the switch from the Python screens

Branch from `task/agents-rust` (it holds your first console, merged, and the grown API). Name it `task/ag-console-2`. Work in `web/` only. Read `notes/ag-agents-console-next.md` (your handoff), `specs/agents/next/openapi.yaml` (regenerate `src/lib/api-types.ts` with `pnpm gen:api`; CI fails if it is stale), and `tasks/lanes.md`.

## What to build (every screen on the generated client, none by hand)
The navigation already has Knowledge and Connections as "Soon". Make them real and add the rest:
1. **Knowledge** (`knowledge_*`: 8 operations): collections of the workspace, create, add documents from a Data volume file (the API names the operations), index status, delete; show which collections an agent may search (the agent form gets a "Knowledge" picker: `knowledge` ids on `NewAgent`/`Definition`; the tool `search_knowledge` is on the tools list).
2. **Connections** (`mcp_*`: 5): MCP servers of the workspace: add (name, URL, optional credential: write-only, never shown again), list the tools each offers, delete. The agent form lists a connection's tools as `mcp.<connection>.<tool>` names from `GET .../tools`.
3. **Workflows** (`workflows_*`: 14): list, create/edit a definition (steps of kind `agent` or `approval`, `needs`, prompts using `{{ input.x }}` and `{{ steps.<id>.output }}`; show the DAG simply, a list with "after" chips is enough), save versions, publish, **triggers** (`workflows_triggers_get/set`: topics that start it), start a run with JSON input, a run page with each step's state and output, cancel.
4. **Approvals**: the waiting steps of the person (the API has the list and the decide call): approve or refuse with a comment.
5. **Runs** (conversation runs and workflow runs): one list, newest first, state, who, time.
6. **Settings > Budget and Audit** (`budget_get/set`, `audit_list/verify`; admins only: a non-admin gets 404, show the page only when it answers): the limit and use over 30 days as a meter, set or clear the limit; the audit trail as a table with paging (`next`), and a "Verify chain" button.
7. A **429** from a message means the workspace budget is spent: say so plainly in Chat.

## The switch from the Python screens (in `loamz-data/web`, branch from `task/data-openapi`, name it `task/ag-data-agents`)
The Data console's Agents area (`web/src/screens/agents`, `knowledge`, `workflows`, `components/AgentsArea.tsx`) talks to the Python Agents API. Replace those screens by framing your console (the same `agents-ready`/`agents-token` protocol Chat already uses): the second sidebar entries (Agents, Tools, Knowledge, Workflows; Runs, Approvals) keep their places and open your console at the matching route. Delete the Python-API screens and their tests in the same commit. Keep the shell rules (48px header, 32px rows, 18px icons, one hover, three surface colours). Gate there: `pnpm test`, `tsc`, and `scripts/e2e-run.sh` (it will need its agent steps pointed at the Rust server: `LOAMZ_AGENTS_URL`; write down what you changed).

## Rules (as before)
- Only the dependencies already in `web/package.json` unless you write the reason in the handoff; every package official or backed by a popular team; run `pnpm audit --prod`.
- Gate: `pnpm exec tsc --noEmit`, `pnpm test`, `pnpm build`, and a browser pass against the dev stack: Data on 8020 started fresh with `scripts/dev.sh` in `loamz-data` on branch `task/data-openapi` (it must be a new build), the Rust agents server on 8001 with `/tmp/claude-1000/agents-rs-up.sh` (if that file is gone, the settings are listed in `rs/crates/server/src/main.rs`), sign in as ana; screenshots light/dark, open/collapsed, of each new screen.
- Write `notes/ag-console-2.md`. Do not push.

## Added after the brief
8. **Workflow data access** (admins): `workflow_identity_get/set/clear` (a Data service principal token, write-only) in Settings, and on a workflow version `workflow_data_access_get/approve/revoke`: show the pinned agents with their tools and catalogs before the Approve button, and say plainly that whoever can start an approved workflow can make its agents read what the identity was granted.
9. **Knowledge is Agents' own** (decided): build item 1. `collections_import` answers `{documents, left_out: [{path, reason}], incomplete: [{path, unread_pages}]}`: show all three. It reads PDF, Office, OpenDocument, HTML, CSV, JSON, images and text; it can take minutes, so show that it is working.
10. **Erase**: `erasures_create` in Settings (admins), with a confirm that says it cannot be undone. A 409 means a conversation is still being answered; offer to try again.
11. **Standalone mode** (a server without Loamz Data; `GET /api/v1/me` says `standalone`): a workspace picker from `workspaces_list`, "New workspace" when `may_create_workspaces`, and a Members page for admins (`members_list/set/remove`; a person is added by their subject, which they see on their own account menu). Hide what needs Data there: catalog pickers, volume import, workflow identity.
