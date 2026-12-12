# Console speed settings (Antigravity, branch task/web-speed). Start after `tasks/ag-console-vite.md` is merged.

Work in your own worktree from `main`. Read `CLAUDE.md` first. One pull request. No screen changes.

## Why
The owner wants low memory and CPU use and a fast UI. The same three settings go into every Loamz web app (Agents, Data, Chat), so they behave alike.

## Do
1. **React Compiler.** Add `babel-plugin-react-compiler` (official, from the React team) through `@vitejs/plugin-react`, following react.dev's guide for Vite. Fix what its ESLint rule reports at the cause; do not switch rules off.
2. **Load each page when it is opened.** Every page in the route table is `React.lazy`. Large libraries used on one page only (Markdown, code view) load with that page.
3. **Long lists.** Find lists that can grow past about 200 rows (runs, members, Marketplace). Render them with `@tanstack/react-virtual` (popular, MIT). Name each list you changed in the pull request; leave short lists alone.
4. **A size budget in CI.** `web/scripts/check-size.mjs` (Node built-ins only) reads `out/index.html`, adds up the gzip size of the scripts and `modulepreload` links it loads first, and fails above a budget. Set the budget to the measured size after this change plus 10%, and run it in `.github/workflows/web.yml` after the build.

## Done when
- `cd web && pnpm exec tsc --noEmit && pnpm lint && pnpm test && pnpm build && node scripts/check-size.mjs` passes.
- In the pull request: the first-download size before and after, and the slowest screen's render time in the React profiler before and after.
