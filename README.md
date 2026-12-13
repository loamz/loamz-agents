<p align="center">
  <img src="docs/assets/logo.svg" alt="Loamz" width="72">
</p>

<h1 align="center">Loamz Agents</h1>

<p align="center">
  <b>Agents that act for a person on governed data.</b><br>
  Self-hosted in Rust — with knowledge search, MCP tools, sandboxed code, and approval workflows.
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#getting-started">Getting started</a> ·
  <a href="#use-it-over-rest">API</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="deploy/compose/standalone/README.md">Deploy</a>
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust&logoColor=white">
  <img alt="React + Vite" src="https://img.shields.io/badge/React%20%2B%20Vite-646CFF?style=flat-square&logo=vite&logoColor=white">
  <img alt="PostgreSQL" src="https://img.shields.io/badge/PostgreSQL-4169E1?style=flat-square&logo=postgresql&logoColor=white">
  <img alt="SQLite" src="https://img.shields.io/badge/SQLite-003B57?style=flat-square&logo=sqlite&logoColor=white">
  <img alt="Keycloak" src="https://img.shields.io/badge/Keycloak-4D4D4D?style=flat-square&logo=keycloak&logoColor=white">
  <img alt="gVisor" src="https://img.shields.io/badge/gVisor-4285F4?style=flat-square">
  <img alt="PaddleOCR" src="https://img.shields.io/badge/PaddleOCR-2932E1?style=flat-square">
  <img alt="OpenAPI" src="https://img.shields.io/badge/OpenAPI-6BA539?style=flat-square&logo=openapiinitiative&logoColor=white">
  <img alt="Apache 2.0" src="https://img.shields.io/badge/License-Apache%202.0-5C2FD8?style=flat-square">
</p>

**Loamz Agents** is an open-source, self-hosted platform for building, governing, and running AI agents with a small memory and CPU footprint.

## Features

- **Agents & skills**
  - Custom assistants with instructions, model choice, and scoped tools
  - Versioned skills shared across a workspace marketplace
  - Streaming chat and voice conversations
- **Knowledge & OCR**
  - Hybrid keyword and semantic search over team collections
  - Built-in parsing for PDF, Office, OpenDocument, and HTML
  - Isolated **PaddleOCR** reader for scans and complex layouts
- **Tools & workflows**
  - External **MCP** tool connectors and web search
  - Sandboxed Python execution via **gVisor** with no secret or network access
  - Multi-step and scheduled workflows with human approval gates
- **Governance & deployment**
  - Workspace isolation with **Keycloak** single sign-on
  - Spending budgets, data erasure, and verifiable audit logs
  - Cloud AI (OpenAI) or local embeddings and speech
  - Runs standalone or connected to [Loamz Data](https://github.com/loamz/loamz-data)

## Getting started

Requires Docker Compose and an OpenAI API key:

```sh
cd deploy/compose/standalone
./gen-secrets.sh
docker compose up -d --build
```

Open **<http://localhost:8001>** and sign in as `admin` (password is in `deploy/compose/standalone/secrets/admin_password`).

Optional Compose overlays in `deploy/compose/standalone/`:

| Option | Command | Adds |
| --- | --- | --- |
| **Code sandbox** | `docker compose -f compose.yml -f compose.code.yml up -d` | **gVisor** Python execution |
| **Local AI** | `docker compose -f compose.yml -f compose.local.yml up -d` | Local embeddings and voice |
| **Web tools** | `docker compose -f compose.yml -f compose.web.yml up -d` | Web fetch and search |
| **HTTPS** | `docker compose -f compose.yml -f compose.https.yml up -d` | Automatic TLS via Caddy |

See [`deploy/compose/standalone/README.md`](deploy/compose/standalone/README.md) for configuration details.

## Use it over REST

Every route lives under `/api/v1` and is defined in the [OpenAPI spec](specs/agents/v1/openapi.yaml). Start a conversation, open its stream, and say something:

```sh
API="http://localhost:8001/api/v1/workspaces/${WS}/sessions"
AUTH="Authorization: Bearer ${TOKEN}"
JSON="Content-Type: application/json"

ID=$(curl -sS -X POST "$API" -H "$AUTH" -H "$JSON" -d '{"agent_id":"'"${AGENT_ID}"'"}' | jq -r '.id')

# Everything that happens in the conversation, for as long as you listen.
curl -sSN "$API/$ID/live" -H "$AUTH" &

curl -sS -X POST "$API/$ID/messages" -H "$AUTH" -H "$JSON" \
  -d '{"text":"Summarize the key findings from our Q4 docs."}'
```

## How it works

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/architecture-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/architecture-light.svg">
    <img src="docs/assets/architecture-light.svg" alt="How Loamz Agents works: People and apps connect into a Workspace governed by identity, roles, budgets, approvals, and audit. Inside each workspace, Agents combine Knowledge and Actions &amp; Workflows, running Standalone or with Loamz Data." width="880">
  </picture>
</p>

| Concept | What it does |
| --- | --- |
| **Workspace** | Isolates a team's agents, knowledge, tools, budgets, and runs. |
| **Governance** | Authenticates callers via Keycloak and enforces permissions, budgets, approvals, and audit logs. |
| **Agents** | Combines instructions, models, reusable skills, and streaming chat or voice. |
| **Knowledge** | Turns documents, web pages, and scans into searchable collections. |
| **Actions & Workflows** | Connects MCP tools, runs sandboxed code, and pauses workflows for human review. |
| **Deployment & AI** | Runs standalone or with [Loamz Data](https://github.com/loamz/loamz-data), using cloud or local models. |

## Ecosystem

- **[Loamz Chat](https://github.com/loamz/loamz-chat)** — End-to-end encrypted messaging for people and AI agents.
- **[Loamz Data](https://github.com/loamz/loamz-data)** — Governed lakehouse and compute platform.

## Development

```sh
cd rs && cargo run --bin loamz-agents                                   # Rust server
cd web && pnpm install && pnpm dev                                      # Vite console (:3001)
cd services/reader && uv sync --extra test && uv run uvicorn loamz.server.reader.app:app --port 8080  # Reader (optional)
```

Run all checks or regenerate the OpenAPI spec:

```sh
make check    # Rust + console checks
make spec     # Regenerate specs/agents/v1/openapi.yaml
(cd services/reader && uv run pytest -q)
```

More in [`docs/standards.md`](docs/standards.md), [`CONTRIBUTING.md`](CONTRIBUTING.md), [`SECURITY.md`](SECURITY.md), and [`SUPPORT.md`](SUPPORT.md).

## Status

Under active development, not yet production-ready. Licensed under [Apache-2.0](LICENSE).
