# Console: Next.js to Vite (Antigravity, branch task/console-vite)

Work in your own worktree from `main`. Read `CLAUDE.md` first. One pull request. No screen changes: the console looks and behaves exactly as now.

## Why
Owner rule (see `CLAUDE.md`, "Stack"): the web is React built by Vite into static files, with no Next.js. Data and Chat are already Vite; this makes the Agents console the same, so there is one web stack to maintain.

## Today
- `web/` is Next.js 16.5 with the App Router, exported to static files (`output: "export"` in `next.config.ts`). Pages are in `web/app/**/page.tsx` (home, agents, agents/new, approvals, auth/callback, chat, connections, knowledge, marketplace, members, runs, settings, skills, workflows, workflows/new, workflows/run). No dynamic segments: ids travel in the query string.
- Next is used for: `next/link` (6 imports), `next/navigation` (`useRouter` 28, `useSearchParams` 15, `usePathname` 2), `next/font/google` (Geist) and `metadata` in `web/app/layout.tsx`. Development proxies `/api/v1` to `127.0.0.1:8001` (`next.config.ts`).
- The Rust server serves the export (`rs/crates/server/src/console.rs`): `pages()` maps every `<page>.html` to its path, and missing files get `404.html`.

## Do
1. **Vite app.** `web/index.html`, `web/src/main.tsx`, `web/vite.config.ts` with `@vitejs/plugin-react` (already a dev dependency), Tailwind through `@tailwindcss/vite`, the `/api/v1` dev proxy to `127.0.0.1:8001`, `base: "/"`. Scripts: `dev` (port 3001, same as now), `build` (`tsc --noEmit && vite build`, output `web/out` so deployment does not change), `preview`, and keep `lint`, `typecheck`, `test`, `gen:api`. Remove `next`, `eslint-config-next`, `next.config.ts`, `next-env.d.ts`, and `app/` once its pages have moved.
2. **Routing without a library.** Move each `app/**/page.tsx` to `src/pages/`. Write `src/lib/router.ts` (under 150 lines) with `useRouter()` (`push`, `replace`, `back`), `usePathname()`, `useSearchParams()` and a `Link` component, on `history.pushState` and `popstate` with `useSyncExternalStore`. Copy the idea from `loamz-data/web/src/route.ts` and `loamz-chat/web/src/agents/console/shims/next-navigation.ts`; keep the same function names so screens change only their import lines. A route table maps a path to a lazily loaded page (`React.lazy`), and an unknown path shows the existing not-found screen.
3. **Shell.** `web/app/layout.tsx` becomes `src/App.tsx` (`AuthProvider`, `ConsoleShell`). The title goes in `index.html`. Fonts: `@fontsource-variable/geist` and `@fontsource-variable/geist-mono` (the same packages loamz-data uses), so no request leaves for Google.
4. **The server serves one page.** In `console.rs`, any path that is not a file in the folder and has no file extension gets `index.html`; files that do not exist (a missing `.js`, say) stay 404. Replace `pages()` with that rule and update its tests. Keep the security headers and the `/config.json` response as they are.
5. **CI and docs.** `.github/workflows/web.yml` runs the same steps. Update `web/README.md` and the console lines in `README.md` and `CLAUDE.md` (remove the "still uses Next.js" line).

## Done when
- `cd web && pnpm gen:api && pnpm exec tsc --noEmit && pnpm lint && pnpm test && pnpm build` passes; the same unit tests as before still pass.
- `cd rs && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` passes.
- Start the server with `LOAMZ_AGENTS_CONSOLE_DIR=web/out`. Open every page by typing its address (deep links, with and without a trailing slash), sign in, and use back and forward. Take light and dark screenshots of chat, agents, workflows and Marketplace before and after into `notes/console-vite/`, and say whether anything differs.
- Write in the pull request: the size of the first JS download (gzip) before and after, and what you could not check.

## Out of scope
Speed settings (React Compiler, budgets): `tasks/ag-web-speed.md`, after this is merged. The copy of the console inside loamz-chat.
