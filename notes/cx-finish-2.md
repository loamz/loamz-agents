# Workflow authority and MLflow traces

- Workflow runs keep a reference to the existing workflow or automation principal and a fingerprint of its sealed value. Any worker can reopen that same value after a restart. The run stores neither the token nor a copy of the sealed value. Replacing or deleting a principal does not grant an old run the new authority.
- For a person-run workflow, the owner or starter can reattach their fresh sign-in with an approval decision or with `POST /api/v1/workflow-runs/{run_id}/resume`. The OpenAPI description points the console to Resume when the run reports `needs_owner`. Other approvers can make the decision but cannot provide the run's token. The token stays in the receiving process. Resuming a person-run workflow was verified with an API and worker in the same process. An API process with no worker has no way to transfer this in-memory token to another process.
- The restart tests create a new app and runtime on the same SQLite database. They cover an approval before a pipeline using a sealed workflow principal and a person-run workflow that waits for fresh authority after another person approves. The latter tests that the stranger gets 404 on Resume and that Data receives one trigger under the owner's newly exchanged authority. The automation resolver uses the same recovery path with the automation's sealed row and checks its current workflow and owner. It has no separate cold-restart test.
- A chat turn and a workflow agent step use the same export path. It watches the turn's durable events and sends an uncompressed OTLP protobuf to the agent's Data workspace. The trace includes a turn span, completed model and tool calls, timing and token counts. Export is bounded and best effort. It can be skipped on timeout, shutdown, a failed credential exchange, an unavailable collector or a rejected request.
- Export is off by default. A workspace admin should create or choose an MLflow experiment, configure `LOAMZ_AGENTS_DATA__TRACE_EXPERIMENTS` as a JSON map from workspace ID to experiment ID, and grant **MODIFY on that experiment** to each person or service principal whose runs should export. Person runs also need the normal token exchange for the Data audience. The agent must belong to that workspace.
- `LOAMZ_AGENTS_DATA__TRACE_CONTENT` defaults to false. Enabling it adds bounded prompt and answer previews only. Data must separately enable content retention for the experiment. Tool arguments, results, attachments and reasoning are excluded. Data still applies its own trace and credential checks.
- No deployment, live MLflow, external model or production throughput verification was performed.

## Verification

The workflow API and pipeline test files reported `14 passed in 8.12s`. The OpenAPI document was regenerated.

`make check` exited 0 using the existing local dependency environment, the locked OTLP package in a temporary directory and the worktree sources. Its summaries were:

```text
All checks passed!
941 files already formatted
Contracts: 5 kept, 0 broken.
1643 passed, 39 skipped, 7 warnings in 116.65s (0:01:56)
452 passed, 1 skipped, 96 warnings in 22.59s
```
