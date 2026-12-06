# Loamz Agents in Rust: what to build (C0 design note)

Owner decisions (2026-11-29): rewrite Agents from Python to Rust in one cut; no backward compatibility; decide by what the product needs. The Python code (92k lines, plus 15k in `loamz-engine`, 35k of tests) is read for ideas and edge cases, not ported line by line. The REST API is designed fresh, its document is generated from the Rust code (as Data's is), and the SDKs are generated from it.

## What the product is
Agents that act for a person on governed data. A person (or an automation) in a Data workspace makes an **agent** (instructions, model, tools, knowledge, the catalogs it may read), talks to it in a **thread**, or lets it run on a trigger. Every call an agent makes to Data goes out with the person's own token plus the `X-Loamz-Catalogs` narrowing, so it can only reach what both may. Runs leave a trace in MLflow. Workflows chain agent steps with approvals. Admins set limits and read the audit.

## Fresh API (areas, clean names; every call is `/api/v1/workspaces/{ws}/...`, tenant = the Data organization)
| Area | Resources | Notes |
|---|---|---|
| agents | `Agent`, `AgentVersion` | draft, publish, roll back; model, instructions, tools, knowledge, catalog limit (`loamz.data/only`), per-agent budgets |
| threads | `Thread`, `Message`, `Run` | send a message = a run; the answer streams as server-sent events; stop, retry, branch |
| tools | `Tool`, `McpConnection` | built-in (web, data query, files), MCP servers through the official Rust SDK, tool approval policy |
| knowledge | `Collection`, `Document`, `Search` | documents read by the Python reader service; chunks and vectors in the database |
| workflows | `Workflow`, `WorkflowRun`, `Approval` | a durable journal; approvals inbox (404 for non-approvers); cancel |
| automations | `Trigger` | Data events (`GET /events` cursor) and timetables; firing lease so two workers never fire one trigger; loop and rate guards |
| governance | `Limits`, `Spend`, `AuditEntry`, `Erase` | per-run budget reserved before the model call, audit chain, GDPR erase across every store |
Not here: people, groups, direct messages, push, feed, notes (Loamz Chat's own server); a code interpreter (code runs as a Data job in the sandbox); evals (MLflow).

## Crates (one workspace, `loamz-agents/rs`)
`kernel` (agent loop, context, tool dispatch, events, limits), `providers` (a `Model` trait; OpenAI first; thin typed HTTP, streaming), `stores` (portable SQL for SQLite and PostgreSQL as in Data's `loamz-lake`; pgvector or `sqlite-vec`), `mcp`, `workflows`, `knowledge`, `auth` (OIDC check, token exchange, tenants, SSO: shared with Data through a small crate in `loamz-rs`), `server` (axum + utoipa; the only crate that knows HTTP). Layering and a purity test as in Data (`tests/layering.rs`).

## Rules carried over (security and product)
Tenant isolation first: every store query carries the tenant; a test lists every table and fails when a row crosses. 404 for what a caller may not see. Secrets only from OpenBao (`path#key`). Errors RFC 9457. Erase and delete are durable tasks. No stand-ins in the product; tests use real SQLite and PostgreSQL. Open source first (`rmcp`, pgvector, Docling for documents).

## Milestones (each ends with something that runs)
- **C1** kernel + providers + threads/runs: `POST message` streams a real OpenAI answer; stored; stop works. Budget reserve and settle.
- **C2** agents + versions, tools (built-in data query through Data's SDK with the narrowing; MCP), knowledge (reader service, search).
- **C3** workflows with approvals, automations from Data events, schedules.
- **C4** governance (limits, spend, audit, erase), tenants and SSO, admin.
- **C5** switch: Agents console (Next.js) and Loamz Chat call the Rust server; the Python server, `loamz-engine` and the old tests are deleted in one commit.
Gate for C5: a real chat with tools and a table read inside its catalog limit, tenant tests, memory and startup budgets like Data's (`scripts/budget.sh`).

## Capabilities are contracts, engines are adapters
Text search is one capability whatever the engine: `PassageIndex` (`by_words`, `by_meaning`) in the pure `knowledge` crate, with `hybrid` (words and meaning fused by reciprocal rank fusion) written once above it. Engines are adapters: in memory today, PostgreSQL (`tsvector`, pgvector) and SQLite (FTS5) when a collection outgrows memory. The same shape holds for models (`Model`, `Embedder`), secrets (`SecretStore`) and storage. Callers and tests know only the trait.

Tabular compute follows the same shape: `TableCompute` in `crates/compute` (tables and SQL in, a table out), one adapter per engine, each behind its own cargo feature and off by default. The first is open-source Polars (`--features polars`), in process. The hosted Polars Nanook service is not built: its catalog and R2 support was never confirmed, and the 2026-12-06 evaluation decided it can only ever be one more optional adapter, never core (its test needs a Nanook account). With the feature on, `cargo deny` fails on Polars' own dependencies (chrono and chrono-tz unmaintained, xxhash-rust under BSL-1.0), so the feature is not part of a shipped build. `cargo audit` reads the whole lockfile, so two quick-xml advisories (an optional dependency Polars does not compile here) are named in `rs/.cargo/audit.toml`.

## Dependencies (security first)
Official or popular-community-backed libraries only; everything else is our own small code. Model access is our own thin clients over `reqwest` (the code that sees every key and prompt is code we read), not a multi-vendor crate; keys never appear in an error. The list is `rs/DEPENDENCIES.toml`; the gates are `scripts/check-deps.py`, `cargo deny check`, `cargo audit`. A production build is PostgreSQL only (`--no-default-features --features postgres`) and contains no SQLite C code.

## Where knowledge and memory live (decided 2026-11-29)
Human-written files are the source of truth; the database holds state and what is derived from files. Vectors: the same database (pgvector on PostgreSQL, `sqlite-vec` on SQLite) behind one `VectorIndex` trait, so a chunk, its embedding, its owner and its audit entry are one transaction; a dedicated vector database can sit behind the trait if scale ever needs it. Graph: node and edge tables with recursive queries (Apache AGE later if needed). Full text: `tsvector` and FTS5, combined with vectors for hybrid search. Markdown knowledge base: files in a Data volume (governed, permissioned, audited by Data; people edit them with their own tools); the database keeps only the index, rebuilt when files change. Agent memory: database rows scoped to agent, person or workspace with an embedding, exportable as markdown into a volume.

## Open questions for the owner (none block C1)
1. Provider crate or own thin client for OpenAI (leaning own: the surface is small and streaming and tool calls are the whole job).
2. Where the shared server crate lives (`loamz-rs/crates/loamz-kernel`) and how Data adopts it without breaking its rule of no Agents code.

## Addresses, topics and triggers (added 2026-11-29)

The Python runtime had `Actor{type,key}` and `Topic` as pure addresses, with an actor's state in its event log and a topic's listeners in a follow graph. The Rust server keeps that idea and drops the rest of that runtime (workers, supervision, actor classes):

- `kernel::address`: `Actor{kind,key}` and `Topic`, values only, validated, no state.
- `stores::bus`: `subscriptions` (who listens to which topic) and `mailbox` (a message is a row). Publishing writes one message per listener in one transaction with its audit entry; handling is by claim with a lease (a message is handled once, a lost one comes back, one given up on after three tries is `dead` and stays on record).
- First consumer: the `workflow` actor kind. A workflow lists the topics it listens to (`PUT .../workflows/{id}/triggers`); a message on one starts a run of the published version with the message as `input`. The workflow engine claims these each tick, so any server can do it.
- Data events (built): where a workspace has a workflow identity and something listens to a `data.` topic, `server::events` reads Data's feed as that identity and publishes to `data.<kind>`; the cursor and the messages are written together, so each event is published once. Only the server publishes to `data.` topics. A run an event starts is the workflow owner's.
- Next consumers (not built): approval notifications to the person, agent-to-agent messages (`agent` kind).

## Workflows reading data (added 2026-11-29)

A workflow run outlives the person who started it, so it cannot act for them.

- An admin gives the workspace a **workflow identity**: the token of a Data service principal (`lsp_…`). It is checked against Data, then kept only in the vault.
- The identity alone gives nothing. An admin also **approves a workflow version**, which pins the versions of its agents. Only then do its agent steps get tools, reading as the identity inside each agent's catalogs. A new workflow version starts unapproved; a later agent change does not reach an approved one.
- What approval means: whoever can start that workflow (a person, or a message on a topic it listens to) can make its agents read what the identity was granted, within the agents' catalogs, including by what they put in the input. Grant the principal little.

## One change at a time per workspace (added 2026-11-29)

Every audited transaction first writes the workspace's row in `workspace_locks` and holds that lock until it commits (`stores::db::Change`; only a `Change` can write to the audit trail, so the compiler enforces it). Without it, PostgreSQL lets two changes read the same "last audit number" and one fails, and a check made inside a change (is a run going, is the budget spent, is the name free) can be stale by the commit. Different workspaces do not wait for each other. SQLite has one writer, so **only PostgreSQL shows these races**: concurrency tests (`stores/tests/concurrent.rs`) must run there, as CI does.

## Erasing a person (added 2026-11-29)

`POST /workspaces/{ws}/erasures` (the person, or an admin): their messages, run events, titles, workflow inputs and outputs, and unpublished agents and workflows go, in one transaction; published things stay, owned by `erased`. Run rows keep token counts. The audit trail is not rewritten.

## Documents (decided 2026-11-29)

Agents reads general files itself; Loamz Data may offer a more accurate way of its own. One contract (`knowledge::read::DocumentReader`) with an adapter per engine:

- plain text and Markdown: read in the server;
- everything else: the **document reader service** (`reader/`, Python 3.13), `POST /v1/extract`. Its main engine for scans and complex pages is **PaddleOCR-VL-1.6** (official GGUF, llama.cpp), with Paddle's layout models; text PDFs, Office, OpenDocument and HTML are read by the built-in reader. Paddle publishes no Rust way, so it stays Python.

Settings: `LOAMZ_AGENTS_READER_URL`, `LOAMZ_AGENTS_READER_TOKEN(_FILE)`. Without it, imports read only text and Markdown and say which files they left out.

Limits now: an import is synchronous (32 files, 20 MiB each), and search loads a collection into memory. Large collections need an import job and search in the database.

## Running without Loamz Data (built 2026-11-29)

Each thing Data provides is a contract with a built-in answer, chosen at start: no `LOAMZ_AGENTS_DATA_URL` means standalone.

| Contract | Standalone | With Data |
|---|---|---|
| `member::Membership` | own `workspaces`/`members` tables; `LOAMZ_AGENTS_ADMINS` create workspaces | ask Data |
| `files::Files` | folders under `LOAMZ_AGENTS_FILES_DIR` (`cap-std`: no path or link leaves a volume), with an upload API | volume files |
| Tables and SQL tools, workflow identity, Data events | not offered | Data |

The code interpreter's sandbox is its own service (`tasks/cx-sandbox.md`), mounting folders under the same files root.
