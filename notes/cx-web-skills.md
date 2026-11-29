# Web tools and skills handoff

## Enable web tools

Set `LOAMZ_AGENTS_WEB=on` to offer `web_fetch` to agent builders. Also set `LOAMZ_AGENTS_SEARCH_API_KEY` or `LOAMZ_AGENTS_SEARCH_API_KEY_FILE` to offer `web_search`. The Python search tried Exa first, so the Rust adapter uses Exa over its JSON search endpoint. Search sends the query to Exa. Keep workspace secrets and private data out of queries. [Exa search API](https://exa.ai/docs/reference/search)

Fetch accepts HTML, XHTML, plain text and Markdown, capped at 512 KiB and 16,000 characters of returned text. It allows three redirects within one ten-second deadline. Each hop resolves and pins its own vetted DNS result. The shared outbound policy refuses a mixed public/private answer, disables proxies and automatic redirects, and keeps TLS verification on. Fetch uses HTTPS on port 443. `LOAMZ_AGENTS_WEB_ALLOW_HTTP=on` adds HTTP on port 80 while still refusing HTTPS downgrades. Fetch sends no workspace or provider credential. It parses static HTML and skips common hidden content.

Select either tool by name when saving an agent version. Turning web off also removes the tools from runs that already selected them. Workflows retain their existing tool approval and identity rules.

## Use skills

`GET /api/v1/workspaces/{ws}/skills` lists built-in and visible workspace skills. Builders submit `{"markdown":"..."}` to create a draft or save another numbered version. A skill's Markdown starts with a YAML header containing `name` and `description`. The name is a stable lowercase slug. The owner publishes a version with `PUT /skills/{name}/published`, using `{"version":0}` to take it down. Workspace members can read the published version. Owners can read their drafts. Create, save, publish, unpublish and delete use the workspace transaction and audit trail. Audit entries omit Markdown.

Set `skills` to a list of published skill names when saving an agent version. The server pins the exact versions. It puts their names and descriptions into the prompt and gives the agent `read_skill` when at least one attached skill is still available. The tool returns the original Markdown as text. Unpublishing or deleting hides the skill on the next lookup. Recreating a name never grants an old agent the replacement. An already returned skill body may remain in the run's history. A built-in is identified by its content digest, so changing it in a later build requires saving a new agent version to use the new content.

Six built-ins carry over API testing, code review, data analysis, debugging, project planning and web research. Data analysis describes the current governed SQL tools. Reporting and Spotify content depended on capabilities outside this task. Skill attachments and authoring are exposed through the API. The console change is its generated API types.

## Dependencies

`scraper` uses Servo's HTML5 parser and provides the tree API used for text extraction. I considered `html2text` and direct `html5ever`. The former adds a rendering engine and the latter requires maintaining a tree sink here. The outbound crate reuses the same `reqwest` version as MCP. [Scraper documentation](https://docs.rs/scraper/latest/scraper/)

## Verification

- The Rust workspace passed 92 tests on SQLite and 92 on a disposable PostgreSQL 19 database. Each run skipped the three existing live OpenAI and reader tests.
- The focused checks covered private and mixed DNS results, metadata addresses, redirect policy, oversized streamed bodies, HTML text extraction, Exa request and response handling, and operator tool gating. The skill checks covered workspace and draft visibility, concurrent saves, pinned versions, revocation, name reuse and audit entries.
- Formatting, workspace Clippy with `-D warnings`, the PostgreSQL-only build, `scripts/check-deps.py`, `cargo deny check` and `cargo audit` passed. OpenAPI matched the generated document. The web typecheck and all five web tests passed after regenerating API types.
- The Exa wire test used a local HTTP fixture. Live Exa and public internet fetches remain unverified.
