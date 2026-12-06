# Old-look parity pass on the Agents console (Antigravity)

Work in a worktree from `task/agents-rust` (it has the Marketplace, voice and old-look merges). Only `web/`. Do not push; no new dependencies.

Why: the earlier "old" screenshots were taken from the plain redesign, so they prove nothing. The real references are: the old Loamz Chat bundled console (`loamz-chat`, `main`, `web/src/`) for Marketplace, voice, chat and agents; and the old Data console (`loamz-data` at commit `1716971c^`) for Knowledge, Connections, Workflows, Approvals, Runs, Skills, Settings.

Do:
1. Run both the real old consoles and the new one and take side-by-side screenshots (light and dark) of every screen: chat start, thread, agents cards, template dialog, Marketplace (skills, connectors, plugins, installed, detail, consent), knowledge, connections, workflows (list, graph, runs), approvals, runs, skills, settings. Put them in `notes/ag-parity/` with a table of differences.
2. Fix the differences that are look (spacing, colours, icon size, copy, empty states). Keep icon size and colours one set (design system in `web/src/design`). Do not add controls the old screen did not have.
3. Add the missing Marketplace tabs: Tools (11) and Agent templates (8) from `GET .../marketplace?kind=tool|agent`; a template opens the New agent form filled in.
4. Voice: screenshots of the mic and speak buttons against the old ones.

Gate: `pnpm gen:api && pnpm exec tsc --noEmit && pnpm test && pnpm build`. Check against the standalone stack (`http://localhost:8011`, sign in as `admin`, password file `loamz-agents/deploy/compose/standalone/secrets/admin_password`, never print it). Say what you could not verify, with no claim about microphone or playback unless you ran it.
