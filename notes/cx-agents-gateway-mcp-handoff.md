# Agents gateway and MCP handoff

- **Changed:** Agents can select the caller's Data gateway chat endpoints and the Data MCP tools discovered in their workspace. Each model request and tool call exchanges the person's credential. The model sees stable safe names; calls use the original MCP names. `run_pipeline` and functions require approval. Discovery routes expose the caller's available chat models and tools.
- **Setup:** Set `LOAMZ_AGENTS_OIDC__ISSUER`, `LOAMZ_AGENTS_OIDC__AUDIENCE=loamz-agents`, `LOAMZ_AGENTS_DATA__URL`, `LOAMZ_AGENTS_DATA__AUDIENCE=loamz-data`, `LOAMZ_AGENTS_DATA__EXCHANGE_CLIENT_ID=loamz-agents`, and `LOAMZ_AGENTS_DATA__EXCHANGE_CLIENT_SECRET_FILE` to the local client secret file. For the local HTTP issuer set `LOAMZ_AGENTS_OIDC__INSECURE_HTTP=true`. Assign `sp:loamz-agents` to the Data workspace and grant the person use of each endpoint. Data must be configured with `LOAMZ_DATA_AGENT_CLIENTS=loamz-agents`.
- **Limitation requiring Data follow-up:** Data main's gateway endpoint access accepts only user/group grants and `gateway_access::usable_by` checks the person's principals, not the acting service principal. Workspace membership is checked for both sides, but endpoint access cannot currently be narrowed separately for the acting agent. Data was read-only in this task. The smoke grants the person endpoint use and the actor workspace membership; it does not prove per-actor endpoint grants.
- **Background work:** A Data model requires a live person's token and workspace. Background runs and context summarization without that authority are refused. Configure a separate summary model where background summaries are needed.
- **Not tested:** External provider behavior, production identity and network deployment, and Redis cross-process feed (the test was skipped because Redis was unavailable). The real smoke uses the local dev identity, OpenBao and RustFS services, private process ports and a tiny test provider.
- **Checks:** Ruff check and format passed; `make spec` regenerated the contract; Agents suite `pytest -vv -n 4 tests` with PostgreSQL: 423 passed, 1 skipped in 16.45s. The first suite attempt exceeded 120s without reporting a failure; the timed rerun passed. Touched runtime tests: 45 passed in 35.98s; the additional error-redaction test passed with the two gateway adapter cases.

## Real-process smoke

```text
agent chat: gateway answered and Data MCP list_catalog returned to the model
gateway usage: 2 requests
another person: Data workspace and agent both 404
SMOKE PASS
```
