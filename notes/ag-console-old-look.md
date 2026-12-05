# Handoff: Agents console old look (`task/ag-look`)

## What was ported
Brought the old Data / Agents console look back to `web/` using `web/src/design` (`Page`, `PageEmpty`, `PageHeading`, `ObjectHeader`, `Body`, `WithRail`, `DetailBlock`, `DetailRow`, `Section`, `SettingGroup`, `SettingRow`, `DataTable`, `Tabs`, `Meter`) and the generated `openapi-fetch` client (`web/src/lib/api.ts`):

- **Knowledge** (`web/src/components/knowledge/KnowledgeWorkspace.tsx`, `paths.ts`, `state.ts`): ported `Knowledge.tsx`, `paths.ts`, `state.ts` (`foldersFromFiles`, `importStateText`, `isImportBusy`, `lastIndexed`, `leftOut`, `incompleteFiles`) with `Page`, `PageEmpty`, `DataTable`, `WithRail`, `DetailBlock`/`DetailRow`, and `Tabs`, keeping all Rust API operations (collection CRUD, documents, file upload, volume import `{indexed, unchanged, left_out, incomplete}`, and search).
- **Connections / Tools** (`web/src/components/connections/ConnectionsWorkspace.tsx`): ported to `Page`, `PageEmpty`, `Section`, and `DataTable` for MCP servers and tested callable tools, keeping add (write-only credential), test & list tools, and delete.
- **Workflows & Approvals** (`web/src/components/workflows/*`, `web/src/components/approvals/ApprovalsWorkspace.tsx`): ported `WorkflowGraph.tsx`, `StepPanel.tsx`, `model.ts`, `RunsTab.tsx`, `TriggersTab.tsx`, `VersionsTab.tsx`, `WorkflowsWorkspace.tsx`, `WorkflowEditor.tsx`, `WorkflowRunView.tsx`, and `ApprovalsWorkspace.tsx` (`Page`, `ObjectHeader`, `Tabs`, SVG+card DAG graph with `Mark` status indicators, `StepPanel` with cycle-safe `needs`, `DataAccessPanel` for admins when not standalone, `Markdown` step outputs).
- **Runs** (`web/src/components/runs/RunsWorkspace.tsx`): ported to `Page`, `PageEmpty`, `DataTable`.
- **Skills** (`web/src/components/skills/SkillsWorkspace.tsx`): ported list (`Page`, `PageEmpty`, `DataTable`) and detail/editor (`Body`, `ObjectHeader`, `WithRail`, `DetailBlock`/`DetailRow`, `Section`).
- **Agent Detail** (`web/src/components/agents/AgentsWorkspace.tsx`, `AgentForm.tsx`): kept the cards list view and ported `AgentDetailView` to `Body`, `ObjectHeader`, `WithRail` (`DetailBlock`/`DetailRow` metadata + versions), and `Tabs` (`Definition`, `Versions`).
- **Settings** (`web/src/components/settings/SettingsWorkspace.tsx`, `BudgetPanel.tsx`): ported to `Page`, `PageHeading`, `Tabs` (`Budget`, `Audit`, `Workflow identity`, `Erase`), `SettingGroup`, `SettingRow`, `Meter` (5h, 7d, 30d rolling windows), and `DataTable`.

## Left out (no Rust API equivalent)
- Marketplace, voice, agent pinning, and "Describe it"
- Historical workflow version definitions, workflow `params`, workflow `rename`/`pause`/`resume`, and `schedule`/`webhook`/`data_event` triggers
- Data volume folder browsing endpoint (volume import dialog accepts `volumeId` and `volumePath`; `foldersFromFiles` in `paths.ts` is ready when a listing endpoint lands)
- Settings tabs without Rust API backing (`Personalization`, `Models`, `Storage`, `Connectors`, `Archived`)

## Dependencies
- No new packages added to `web/package.json`.

## Side-by-side screenshots (old vs new, light and dark)
Old screenshots were captured from the running `task/agents-rust` standalone server (`http://localhost:8011`); new screenshots were captured from `loamz-agents-ag-look/web` (`http://localhost:5179`) against the Rust `loamz-agents` server (`127.0.0.1:8001`).

| Screen | Old (Light) | New (Light) | Old (Dark) | New (Dark) |
|---|---|---|---|---|
| Agents | ![old](ag-console-old-look/old-agents-light.png) | ![new](ag-console-old-look/new-agents-light.png) | ![old](ag-console-old-look/old-agents-dark.png) | ![new](ag-console-old-look/new-agents-dark.png) |
| Agent Detail | — | ![new](ag-console-old-look/new-agent-detail-light.png) | — | ![new](ag-console-old-look/new-agent-detail-dark.png) |
| Skills | ![old](ag-console-old-look/old-skills-light.png) | ![new](ag-console-old-look/new-skills-light.png) | ![old](ag-console-old-look/old-skills-dark.png) | ![new](ag-console-old-look/new-skills-dark.png) |
| Knowledge | ![old](ag-console-old-look/old-knowledge-light.png) | ![new](ag-console-old-look/new-knowledge-light.png) | ![old](ag-console-old-look/old-knowledge-dark.png) | ![new](ag-console-old-look/new-knowledge-dark.png) |
| Connections | ![old](ag-console-old-look/old-connections-light.png) | ![new](ag-console-old-look/new-connections-light.png) | ![old](ag-console-old-look/old-connections-dark.png) | ![new](ag-console-old-look/new-connections-dark.png) |
| Workflows | ![old](ag-console-old-look/old-workflows-light.png) | ![new](ag-console-old-look/new-workflows-light.png) | ![old](ag-console-old-look/old-workflows-dark.png) | ![new](ag-console-old-look/new-workflows-dark.png) |
| Workflow Editor | — | ![new](ag-console-old-look/new-workflow-editor-light.png) | — | ![new](ag-console-old-look/new-workflow-editor-dark.png) |
| Approvals | ![old](ag-console-old-look/old-approvals-light.png) | ![new](ag-console-old-look/new-approvals-light.png) | ![old](ag-console-old-look/old-approvals-dark.png) | ![new](ag-console-old-look/new-approvals-dark.png) |
| Runs | ![old](ag-console-old-look/old-runs-light.png) | ![new](ag-console-old-look/new-runs-light.png) | ![old](ag-console-old-look/old-runs-dark.png) | ![new](ag-console-old-look/new-runs-dark.png) |
| Settings | ![old](ag-console-old-look/old-settings-light.png) | ![new](ag-console-old-look/new-settings-light.png) | ![old](ag-console-old-look/old-settings-dark.png) | ![new](ag-console-old-look/new-settings-dark.png) |

## Verification output
```sh
cd /home/ravikumar/personal/agent-framework/loamz-agents-ag-look/web
pnpm exec tsc --noEmit   # exit 0
pnpm test                # 8 test files, 25/25 tests passed
pnpm build               # exit 0, 18/18 static routes prerendered into out/
```

Playwright check against `loamz-agents` (`8001`): created workspace, created agent, created workflow, walked all 10 screens in light and dark mode with 0 JS errors and 0 API errors (`config.json` 404 only in `next dev`).
