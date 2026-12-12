# Loamz Agents Console

Static React + TypeScript + Tailwind console built with Vite.

## Commands

```sh
pnpm dev        # Vite dev server on :3001 (proxies /api/v1 to 127.0.0.1:8001)
pnpm build      # Typecheck + production build into web/out/
pnpm preview    # Preview the built static files
pnpm lint       # ESLint
pnpm typecheck  # TypeScript check
pnpm test       # Vitest unit tests
pnpm gen:api    # Regenerate src/lib/api-types.ts from specs/agents/v1/openapi.yaml
```
