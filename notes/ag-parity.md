# Old-look parity pass (`task/ag-parity`)

## Changes made
- **Marketplace** (`web/src/components/marketplace/MarketplaceWorkspace.tsx`, `installLogic.ts`, `Detail.tsx`, `web/app/agents/new/page.tsx`):
  - Added the **Tools** (`kind=tool`, 11 items) and **Agent templates** (`kind=agent`, 8 items) tabs alongside **Skills**, **Connectors**, and **Plugins**.
  - Clicking `+` or `Use template` on an Agent template opens `/agents/new?market=<id>`, fetching `GET .../marketplace/{item}` to pre-fill `agent_name` and `instructions`.
  - Fixed the `"Built in"` section subheading copy per tab (`Skills from Loamz.`, `Tools from Loamz.`, `Plugins from Loamz.`, `Templates from Loamz.`).
  - Updated `web/src/__tests__/marketplace.test.ts` for the new `tools` and `agents` tabs.

## Parity table (new console vs old references)

| Screen | Reference | Look match & differences |
|---|---|---|
| Chat start & thread (`new-chat-start-*.png`, `new-chat-thread-*.png`) | `loamz-chat/web/src/agents/console/` | Matches greeting, 2 template cards, rounded composer with Mic (`VoiceRecorder`) + orange Send, and Speak (`AudioPlayer`) on assistant Markdown answers. Live realtime call panel omitted per brief. |
| Agents cards & Detail (`new-agents-cards-*.png`) | `loamz-chat` / `loamz-data` `Agents.tsx` | Cards list and `ObjectHeader` + `WithRail` (`Metadata`, `Versions`) + `Tabs` (`Definition`, `Versions`) match. Pinning, voice, and "Describe it" omitted per brief. |
| Marketplace (`new-marketplace-*-*.png`) | `loamz-chat/web/src/agents/marketplace/` | Matches 2-column grid, coloured `IconTile` + `TrustMark`, `Discover`/`Installed` toggle, search + category filter, Skill `instructions` detail, Consent `allow`/`ask`/`block`. Now includes all 5 tabs: `Skills`, `Tools`, `Connectors`, `Plugins`, `Agent templates`. |
| Knowledge (`new-knowledge-*.png`) | `loamz-data@1716971c^` `Knowledge.tsx` | Matches `Page`, `PageEmpty`, `DataTable`, `WithRail`, `DetailBlock`/`DetailRow`, `Tabs`. |
| Connections (`new-connections-*.png`) | `loamz-data@1716971c^` `Agents.tsx` Tools | Matches `Page`, `PageEmpty`, `Section`, `DataTable` for MCP servers & callable tools. |
| Workflows (`new-workflows-*-*.png`) | `loamz-data@1716971c^` `Workflows.tsx` + `WorkflowGraph.tsx` + `StepPanel.tsx` | Matches `Page`, `ObjectHeader`, `Tabs` (`Steps`, `Runs`, `Triggers`, `Versions`), SVG+card DAG with `Mark` status, and `StepPanel`. Historical version definitions & schedule/webhook triggers omitted (no Rust API). |
| Approvals (`new-approvals-*.png`) | `loamz-data@1716971c^` `Workflows.tsx` Approvals | Matches `Page`, `PageEmpty`, comment input, `Refuse` / `Approve`. |
| Runs (`new-runs-*.png`) | `loamz-data@1716971c^` `Agents.tsx` Runs | Matches `Page`, `PageEmpty`, `DataTable`. |
| Skills (`new-skills-*.png`) | `loamz-data@1716971c^` + `SkillForm.tsx` | Matches `Page`, `PageEmpty`, `DataTable`, `ObjectHeader`, `WithRail`. |
| Settings (`new-settings-*.png`) | `loamz-agents-console` `SettingsPanel.tsx` | Matches `Page`, `Tabs` (`Budget`, `Audit`, `Erase`), `SettingGroup`/`SettingRow`, `Meter` (5h/7d/30d). Unsupported tabs (`Personalization`, `Models`, `Storage`, `Connectors`, `Archived`) omitted. |

## Verification
- `pnpm gen:api && pnpm exec tsc --noEmit && pnpm test && pnpm build`:
  - `tsc --noEmit`: 0 errors
  - `vitest run`: 9 test files, 39/39 tests passed
  - `next build`: static export succeeded (19/19 routes prerendered into `out/`)
- Browser check:
  - Verified against `loamz-agents` (`8001`): signed in, created workspace, sent chat message (verified Mic button & Speak button on assistant Markdown reply), walked all 5 Marketplace tabs (`Skills`, `Tools` (11), `Connectors`, `Plugins`, `Agent templates` (8)), installed a skill, opened detail, and captured light/dark screenshots in `notes/ag-parity/` (`FAILED_REQUESTS: NONE`).
  - Verified standalone stack login at `http://localhost:8011` as `admin` (`standalone-8011-chat.png`).
- **Not verified**: live browser microphone capture (`MediaRecorder`) and audio speech playback (`POST .../audio/transcriptions`, `POST .../audio/speech`) were not exercised end-to-end in headless Chromium; old `loamz-chat` (`5174`) required Keycloak login on its own origin so old-look comparison used the `loamz-chat`/`loamz-data` source files directly.
