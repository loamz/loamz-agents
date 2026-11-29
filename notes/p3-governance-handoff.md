# P3 governance handoff (finished by the lead after Codex's first pass)

## Built
- **Registry:** an agent has status (draft, published, retired), risk tier and immutable numbered versions (`agent_versions`); publish makes a new version, rollback is publishing an old version again (a new number); retire stops it running. Every change writes an audit row in the same transaction.
- **Running:** `AgentsService.runnable` returns the published snapshot. An agent never published runs as its owner's draft (to try it); a retired one cannot run (404).
- **Limits:** workspace defaults (`GET/PUT /api/v1/workspaces/{ws}/agent-limits`, workspace admins) and per-agent limits (steps, cost, tool risk); an agent may only lower them (`effective_limits`). The runtime enforces them (`ExecutionBudget`, `tool_risk_cap`, hosted tools above the cap refused, denial audited).
- **Audit API:** `GET /api/v1/audit?workspace=` (who, what, agent, run, since, until, paging, `format=ndjson`). Whether the caller administers the workspace is asked of Data with the caller's exchanged token; anything else (no config, not an admin, other organization, bad id) is 404.
- **Erase:** tenant erase now calls every feature eraser and reports `removed` per feature and `failed`; status `incomplete` when one failed. The agents store erases its new tables.

## Checked (one run each, after the fixes below)
- Agents server suite: 427 passed. Runtime suite: 2 failed before, 19 passed after the two fixes in this tree. `ruff` clean.

## Fixed by the lead
- A draft could not run at all (every chat failed with "Published agent not found"): now the owner's draft runs.
- The refusal of an "unpriced" model (stub and free models cannot be told from unknown) is removed: it broke every stub-model run and refused free models.
- NDJSON used a literal backslash-n; now a newline.
- Two runtime tests that were already failing on main (an invariant that did not know `ProductTool` is an `MCPTool` and takes risk at construction; the summary-failure test written before history is kept) and one agents test that needed a model stub.

## Not done, and risks
- **The spending limit is checked at model-call boundaries**, so a call already in flight can overshoot the cap. A hard ceiling needs a reservation before the call (and a known price): not built. Data's gateway budget is the real dollar limit.
- Erase of an agent or person across every store (the runtime journal of runs, Data-side objects) is not verified end to end.
- One full-suite run once took 131 s and failed `test_product_tools` (passed alone, and in the next full run at 39 s): a flaky wait to find.
