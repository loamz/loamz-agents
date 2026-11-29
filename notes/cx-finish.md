# Pipeline steps and open approvals

A workflow can run a Data pipeline with parameters rendered from workflow inputs and earlier steps. The host uses the run's authority to call Data. The interpreter records the start result before reading status and uses durable timers between polls. A confirmed pipeline failure can use the step's retry policy. A lost or uncertain POST is treated as an unconfirmed outcome, because Data has no idempotency key for this route. It may leave a Data run that the workflow cannot identify.

The approval inbox uses a tenant and approver index. The journal and the open approval rows are written in one transaction. Accepting a decision removes the open rows and submits the wake signal in one transaction. Cancellation, completion and erasure remove open rows. User erasure also removes that person's approval eligibility from other owners' runs.

The pipeline fixtures cover success, terminal failure, a starting conflict, and a hidden pipeline. Polling resumes across a durable suspension without another POST. Systemd and real Data were not exercised. Agents keeps run authority in process memory. A different process cannot continue an existing authorized Data call until the host supplies the same authority. The tests exercise runtime replay across suspension within a process, not a cold start with recovered authority. A pipeline that outlives the step timeout continues on Data.

## Verification output

```text
wrote specs/agents/v1/openapi.json
4 passed in 3.34s
All checks passed!
938 files already formatted
Contracts: 5 kept, 0 broken.
1643 passed, 39 skipped, 7 warnings in 106.32s (0:01:46)
446 passed, 1 skipped, 96 warnings in 22.20s
```

The completed `make check` exited 0. It used the existing local dependency environment with the worktree sources. The first sandboxed run stalled, and a later 120-second combined timeout expired after the runtime suite passed. The completed run allowed both suites to finish. The approval migration does not backfill historical pending approvals already in journals.
