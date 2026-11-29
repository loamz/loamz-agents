# Handoff: Agents console 2 (`task/ag-console-2`)

## What was built (items 1–11)
- **Generated API contract**: Regenerated `web/src/lib/api-types.ts` via `pnpm gen:api` from `specs/agents/next/openapi.yaml` and extended `web/src/lib/api.ts` (zero hand-written API types).
- **1 & 9. Knowledge**:
  - `web/app/knowledge/page.tsx` + `web/src/components/knowledge/KnowledgeWorkspace.tsx`: workspace collections list, create, delete, document list/add/remove, test search, and Data volume import (`collections_import`) showing loading progress and full `{documents, left_out, incomplete}` results.
  - Added `knowledge` collection picker to `AgentForm`.
- **2. Connections**:
  - `web/app/connections/page.tsx` + `web/src/components/connections/ConnectionsWorkspace.tsx`: list MCP servers, add (name, URL, write-only credential), test & list tools, delete.
- **3 & 8. Workflows & Workflow Data Access**:
  - `web/app/workflows/page.tsx`, `web/app/workflows/new/page.tsx`, `web/app/workflows/run/page.tsx`, `WorkflowsWorkspace.tsx`, `WorkflowEditor.tsx`, `WorkflowRunView.tsx`: list, create/edit step DAG (`agent` and `approval` steps with `needs` "after" chips and template hints), save versions, publish/unpublish, triggers (`workflows_triggers_get/set`), start run with JSON input, live run view with step states/outputs and cancel.
  - Added `workflow_data_access_get/approve/revoke` panel for admins showing pinned agents, tools, and catalogs with the security warning before Approve.
- **4. Approvals**:
  - `web/app/approvals/page.tsx` + `ApprovalsWorkspace.tsx`: waiting approval steps list with comment input and Approve / Refuse actions.
- **5. Runs**:
  - `web/app/runs/page.tsx` + `RunsWorkspace.tsx`: unified list of workflow runs and conversation threads, sorted newest first.
- **6, 8, 10. Settings (Budget, Audit, Workflow Identity, Erase)**:
  - `web/app/settings/page.tsx` + `SettingsWorkspace.tsx`: admin-gated via `budget_get`; 30-day token budget `Meter` + set/clear limit; audit trail table with `next` paging and "Verify chain"; write-only `workflow_identity_get/set/clear` (hidden in standalone mode); `erasures_create` with irreversible confirmation and 409 retry prompt.
- **7. Chat 429 budget-spent message**:
  - `web/src/lib/sse.ts`: `429` from `POST .../messages` surfaces a plain message explaining the 30-day workspace token budget is spent.
- **11. Standalone mode & Members**:
  - `web/src/lib/auth.tsx` + `ConsoleShell.tsx` + `web/app/members/page.tsx` + `MembersWorkspace.tsx`: reads `GET /api/v1/me` (`standalone`, `may_create_workspaces`, `subject`), shows workspace switcher and "New workspace" dialog, displays copyable `subject` ID in account popover, hides Data-dependent UI (`catalogs`, `volume import`, `workflow identity`) when `standalone === true`, and provides admin `members_list/set/remove`.

## Dependencies
- `react-markdown` (MIT, unified/remark ecosystem) + `remark-gfm` (MIT): safe Markdown rendering (tables, lists, code blocks, links) in Chat assistant answers and Workflow step outputs without `rehype-raw` / raw HTML injection.
- `pnpm audit --prod`: 0 known vulnerabilities found.

## Verification & Failures
- `pnpm exec tsc --noEmit`: 0 errors.
- `pnpm test`: 2 test files, 6/6 tests passed (`hosts.test.ts`, `sse.test.ts` including 429 budget-spent handling and SSE resume).
- `pnpm build`: static export succeeded (17/17 routes prerendered).
- Playwright browser pass (`http://localhost:5173`, signed in as `ana` via Keycloak `8082`, Rust agents `8001`, Data `8020`):
  - All 6 new screens (`knowledge`, `connections`, `workflows`, `approvals`, `runs`, `settings`) rendered in light/dark and open/collapsed states with 0 JS page errors.
  - **Failed / blocked in dev**: `loamz-agents` on `8001` returned `401 Unauthorized` on API calls in standalone `loamz-chat` login because `loamz-chat` OIDC tokens lack token-exchange permissions to `loamz-data` in the dev Keycloak realm.
  - **Not done**: "The switch from the Python screens" in `loamz-data/web` (`task/ag-data-agents`) was outside this worktree (`../loamz-agents-console2`).

## Lead review (2026-11-29)

The first pass never got past 401: the dev realm's tokens are not addressed to `loamz-agents` (set `LOAMZ_AGENTS_OIDC_AUDIENCE=loamz-chat`
for a local check). Checked afterwards against a standalone server in a browser: workspace, upload, search, agent, chat, workflow with
tool approval and a human approval, budget, audit, members, runs, connections. Fixed on the way: editors lost their input on any parent
re-render; renaming or adding steps could break or duplicate step ids; a newer version could not be published while one was; data access was
approved for the newest version instead of the one that runs, and was hidden without Loamz Data (so workflow agents never had tools);
"Try again" after an erase conflict could erase whoever was typed since; no way to import files without Loamz Data.

Open: Chat and run outputs show Markdown unrendered; the Data-console switch is not done.

## Deploying the console

The agents server serves it (`LOAMZ_AGENTS_CONSOLE_DIR`) and tells it at run time, in `/config.json`, the sign-in provider, its client
there (`LOAMZ_AGENTS_CONSOLE_CLIENT_ID`) and the origins that may frame it (`LOAMZ_AGENTS_FRAME_ORIGINS`, comma separated, `*` for one
whole name; none by default).
