# Console clean-up (Antigravity)

Work in a worktree from `main` (it has the Rust server, the console and the Python deletion once PR #8 is merged; until then use `task/agents-rust`). Only `web/`, `tasks/` and `notes/`. Do not push; no new dependencies. No screen changes: the look stays exactly as it is.

Why: the console works but carries lint errors, dead code and old notes. We want a small tree before more features.

Do, in this order, one commit each:

1. **Lint to zero.** `cd web && pnpm exec eslint .` reports 28 problems (26 errors, 2 warnings): React rules such as `setState` called inside an effect, a variable used before it is declared, and `window.location.assign` for an internal page. Fix each at the cause (derive the value, move it into the event handler, `useRouter`). Do not switch rules off and do not add `eslint-disable`. Then add `pnpm lint` to the steps in `.github/workflows/web.yml`, after `tsc`.
2. **Friendly empty and stale states.** Some people see a "not found" toast on open. Find where the console picks its workspace (stored id, first workspace, create). If the stored workspace id no longer exists (404), forget it and pick the first one; if the person has none, show a calm "No workspace yet" screen with the one create button, in the existing style. No toast for that case. Add a unit test for the stale-id case.
3. **Dead code.** Run `pnpm exec tsc --noEmit --noUnusedLocals --noUnusedParameters`, then find files, exports, CSS classes and `public/` assets nothing imports (grep before deleting). Delete them. Keep everything in `web/src/design`.
4. **Old notes and briefs.** In `tasks/` and `notes/`, delete briefs and notes for work that is merged (git keeps them). Keep `tasks/lanes.md`, `notes/read-me-first.md`, `notes/agents-rust-design.md` and anything still open. Put the list of what you removed in the commit message.

Gate after each step: `cd web && pnpm gen:api && pnpm exec tsc --noEmit && pnpm test && pnpm build` (39 tests pass today). Take before/after screenshots (light and dark) of chat, agents and Marketplace into `notes/ag-cleanup/` and say if anything differs by a pixel. Say what you could not verify.
