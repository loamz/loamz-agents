# Brief for Antigravity: bring the old look back to the Agents console

Work in your own worktree: `git -C ../loamz-agents worktree add ../loamz-agents-ag-look -b task/ag-look task/agents-rust` (repo `loamz-agents`, folder `web/`). Do not push. Subagents are fine if the work splits by screen.

## Why
The Next.js console was written from scratch and lost the design the owner liked. Rule: **a port keeps the look; only the code that calls the API changes.** Chat (start page, thread list, message box) and the Agents cards are already back (`web/src/components/chat/*`, `agents/AgentsWorkspace.tsx`). Do the rest.

## Screens to bring back
Compare each against the old one and match it: Tools, Skills, Knowledge, Workflows (list, editor with its graph and step panel, runs tab, triggers, versions), Runs, Approvals, Settings, Agent detail. Where to find the old ones:
- Data's old screens, deleted in commit `1716971c` of `loamz-data`: `git show 1716971c^:web/src/screens/<name>/...` (`agents/`, `knowledge/`, `workflows/`, `components/workflows/StepPanel.tsx`, `WorkflowGraph.tsx`). Copy components and styles; replace the Python API calls with the generated client (`web/src/lib/api.ts`, types from `specs/agents/next/openapi.yaml`).
- The old Agents console (Vite) in the worktree `../loamz-agents-console/web/src` for anything Data did not have.
- Screenshots of the old look are in the owner's chat; ask the lead if unsure.
Where the Rust API has no equivalent (marketplace, voice, pinning, "Describe it"), **leave it out; do not fake it**. List what you left out in the handoff.

## Rules
- Same shell rules as before: 48px header, 32px rows, 18px icons, one hover colour, host surface colours, open and collapsed, light and dark. The design system is `web/src/design`.
- No new dependency without a reason in the handoff; official or popular only.
- Gate: `pnpm exec tsc --noEmit`, `pnpm test`, `pnpm build`, and a browser check against a real server. **Side by side screenshots old vs new, light and dark, for every screen**, attached in `notes/ag-console-old-look.md`. A screen without them is not done. Do not claim a test you did not run; paste the commands and their output.
Server for the check: `loamz-agents/deploy/compose/standalone` (see its README; the canned model is enough).
