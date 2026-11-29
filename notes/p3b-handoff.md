# P3b handoff

- A priced model call holds its worst-case token cost in SQL before dispatch. The input bound is the provider's full input window at the highest applicable input rate. The reservation is replaced with reported spend in the transaction that records the completed call. An interrupted call with unknown billing retains its reservation and cannot dispatch again under the same effect ID.
- The conversation run details expose `limits.max_cost_usd`. A null value means there is no reported dollar ceiling, including when the model has no usable pricing or token bounds. Token and turn limits still apply.
- Agent deletion retires the agent first and removes its private sessions, their files and journal rows, automation definitions, pinned references, version history and agent-specific audit rows. The deletion audit keeps the acting person, workspace and time for accountability, with no erased agent or run ID. Person erasure removes audit entries attributed to that person. Tenant erasure deletes tenant audit rows and now also calls the runtime journal eraser.
- Trigger IDs are claimed durably before dispatch. The claim transaction serializes admissions per tenant and workspace. It allows up to four leases in each workspace and one per automation, plus hourly, daily and event-specific ceilings. An expired claim frees capacity without making its trigger eligible for re-execution.
- The product-tools test still uses the MCP SDK and verifies the credential at the receiving ASGI endpoint. It no longer starts Uvicorn, polls for a bound port or waits for a server thread.
- Data currently omits origin and depth from the event contract and filters events caused by the polling principal itself. The new event-specific window is a conservative burst guard. Causal depth across principals and retrying events skipped while a workspace is full are outstanding.
- Cross-store erase still needs broader proof, especially shared group data, artifacts in Data, signal claims created before their run IDs were recorded and in-flight writes. The database scan detects seeded identifiers in live tables and cannot establish that unseeded tables or opaque objects are clean.
- The spending bound covers metered model tokens under the model's declared rates and limits. Provider fees and adapters that can raise the output limit require separate controls before relying on this as a hard billing ceiling.

## Verification

- Both requested suites were run once with a 120-second limit, using the existing local environment without syncing and importing the P3b sources. Both exited 124. The Agents run showed setup errors before it stalled, and neither run emitted a pytest traceback or summary. PostgreSQL execution was not confirmed.
- A standalone startup check with a 5-second timeout reproduced a database stall and gave this diagnostic stack:

```text
Container.start → Runtime.start → RuntimeStore.start → migrate → version
  await database.script(_MIGRATIONS_TABLE)
SqliteDatabase.script
  await db.call(lambda: db.conn.executescript(ddl))
asyncio.exceptions.CancelledError
...
TimeoutError
```

  That stack is from startup, not a traceback from pytest. The statement creates the existing migration bookkeeping table and runs before the P3b migration.
- Ruff check and format check passed for the 18 touched Python files. The spec was regenerated. The explicit reservation cleanup added after the test timeout has static checks only.
