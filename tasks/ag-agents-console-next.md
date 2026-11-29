# Brief for Antigravity: the Agents console, rebuilt in Next.js on the new API

Read `tasks/lanes.md`, `loamz-data/tasks/ag-nextjs.md` (the shell rules), and `specs/agents/next/openapi.yaml` (the API; it is generated from the Rust server and is the contract; it will grow with knowledge and MCP, regenerate your types when it does).

The Agents console is **rebuilt** for the Rust server, not ported: the old one talks to the Python API, which goes away. The code in the `task/agents-console` branch (Vite) is a source of the look and of the framed protocol, nothing more.

## What it is
A Next.js app (App Router, TypeScript, Tailwind, static export) in `loamz-agents/web`, framed inside the Data console and also usable alone:
- **Chat**: threads of the workspace (`/api/v1/workspaces/{ws}/threads`), a new conversation with the plain assistant or an agent, a message streams back (`POST .../messages` is a server-sent-event stream: `run.started`, `message.delta`, `tool.started`, `tool.finished`, `run.completed`, `run.failed`); show tool calls as collapsible steps; a Stop button (`POST .../stop`); **resume**: if the connection drops, carry on with `GET .../runs/{run}/events?after=<last id>`; each event's `id` is its number.
- **Agents**: list (mine and published), create (name, instructions, tools, data access), save a new version, see versions, publish or take back, delete. The tools list comes from `GET .../tools`. **Data access** is a picker of catalogs: the ids come from Loamz Data (`GET /api/v1/workspaces/{ws}/securables` through the host's token); an agent with none ticked reads no data, say so in the UI.
- Knowledge and Connections screens come when their APIs land (Codex lanes); leave room in the navigation, build nothing for them yet.

## Rules
- **Generate, do not hand-write, the API layer**: `openapi-typescript` and `openapi-fetch` (MIT) from the spec. SSE with the platform's `fetch` and a stream reader (or `eventsource-parser`); no own parser.
- Keep the framed protocol (`agents-ready` / `agents-token` with the host's colours: `--loamz-side2`, `--loamz-background`, `--loamz-card-hover`; `hosts.ts` allow-list) and standalone Keycloak sign-in (`oidc.ts`), and the shell rules measured this session: 48px header, 32px rows, 18px icons, strip 48px, one hover colour, the host's three surface colours, open and collapsed states.
- Use the shared design system (`web/src/design`) and open-source UI parts; no new UI library without a reason in the handoff.
- Gate: `tsc`, unit tests (the SSE parser/resume logic must have tests), and a browser check against the dev stack (Rust agents server on 8001, `scripts/dev.sh` Data on 8020, a real sign-in); screenshots light and dark of Chat and Agents, open and collapsed.
- Write `notes/ag-agents-console-next.md`.
