# Handoff: Agents console in Next.js (`task/ag-console`)

## What was built
Rebuilt `web/` as a Next.js App Router application (TypeScript, Tailwind v4, static export via `output: "export"` in production) on branch `task/ag-console` (branched from `task/agents-rust`):

- **Generated API contract** (`web/src/lib/api-types.ts`, `web/src/lib/api.ts`):
  - Generated with `openapi-typescript` from `specs/agents/next/openapi.yaml` and consumed via `openapi-fetch`.
  - Data catalog picker calls Loamz Data `GET /api/v1/workspaces/{ws}/securables?parent_id=`.
- **Chat** (`web/app/chat/page.tsx`, `web/src/components/chat/ChatWorkspace.tsx`, `web/src/components/chat/ToolStep.tsx`, `web/src/lib/sse.ts`):
  - Lists workspace threads (`GET .../threads`), creates new conversations with the plain assistant or a published agent (`POST .../threads`).
  - Streams responses via `fetch` + `eventsource-parser` (`POST .../threads/{id}/messages`) handling `run.started`, `message.delta`, `tool.started`, `tool.finished`, `run.completed`, `run.failed`.
  - Collapsible tool call steps, Stop button (`POST .../threads/{id}/stop`), and automatic stream resume via `GET .../runs/{run}/events?after=<lastId>` with `Last-Event-ID`.
- **Agents** (`web/app/agents/page.tsx`, `web/app/agents/new/page.tsx`, `web/src/components/agents/AgentsWorkspace.tsx`, `web/src/components/agents/AgentForm.tsx`):
  - Lists `All`, `Mine`, and `Published` agents (`GET .../agents`).
  - Create agent (`POST .../agents`), save new version (`PUT .../agents/{id}`), view version history, publish/unpublish (`POST .../agents/{id}/publish`), and delete (`DELETE .../agents/{id}`).
  - Tools picker from `GET .../tools` and Data access catalog picker (explicitly noting when none are ticked that the agent reads no data).
- **Shell, Framing & Standalone Sign-in** (`web/src/components/ConsoleShell.tsx`, `web/src/lib/auth.tsx`, `web/src/lib/hosts.ts`, `web/src/lib/oidc.ts`, `web/src/design/`):
  - Shared design system (`web/src/design`), 48px header, 32px rows, 18px icons, 48px collapsed rail, light/dark themes.
  - Framed protocol (`agents-ready` / `agents-token` / `agents-sign-out`, `allowedHost` allow-list, host surface CSS vars `--loamz-side2`, `--loamz-background`, `--loamz-card-hover`).
  - Standalone Keycloak PKCE sign-in (`oidc.ts`) with `/auth/callback` Strict-Mode-safe deduplication.
  - Knowledge and Connections navigation placeholders (`Soon`).

## Dependencies added
- `openapi-fetch` (MIT) + `openapi-typescript` (MIT): typed client and schema generation directly from `specs/agents/next/openapi.yaml` instead of hand-written API types.
- `eventsource-parser` (MIT): standard SSE parsing for `fetch` `ReadableStream` without a custom parser.
- `lucide-react`, `@radix-ui/react-*`, `clsx`, `tailwind-merge`, `class-variance-authority`: required by the shared `src/design` system.
- `vitest`, `@vitejs/plugin-react`, `jsdom`: unit testing.

## Verification
- `pnpm exec tsc --noEmit` — 0 errors
- `pnpm test` — 2 test files, 5/5 tests passed (`hosts.test.ts`, `sse.test.ts` including drop/resume with `after=<lastId>`)
- `pnpm build` — static export succeeded (`8/8` routes prerendered into `web/out`)
- Browser check (Playwright on `http://localhost:5173` against Rust agents `8001`, Data `8020`, Keycloak `8082`):
  - Keycloak PKCE login and `/auth/callback` redirect to `/chat` succeeded.
  - Light & dark, open & collapsed screenshots captured for Chat, Agents, and Create Agent.
  - Note on dev stack auth: standalone `loamz-chat` OIDC tokens carry `aud: loamz-chat`, whereas `loamz-agents` defaults to `aud: loamz-agents` (overridable via `LOAMZ_AGENTS_OIDC_AUDIENCE=loamz-chat`) and exchanges tokens with Keycloak for `loamz-data` (which returned 403 in dev when `loamz-chat` token exchange is not enabled for `loamz-agents`). Framed mode inside `loamz-data` or a `loamz-agents` Keycloak client with token exchange enabled resolves this.

## Next
- Wire Knowledge and Connections screens once their Rust APIs land in `specs/agents/next/openapi.yaml` and regenerate `src/lib/api-types.ts`.
- Move `web/src/design` into a shared workspace package when migrating `loamz-data/web` to Next.js.
