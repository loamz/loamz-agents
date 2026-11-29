# P3 follow-ups

Both requested `uv run … pytest -n 4 -q` commands under `timeout 120` exited 124 before reporting results. A direct startup check timed out in SQLite during migration bookkeeping.

- [ ] Reserve model spend before dispatch and report unpriced runs.
- [ ] Erase agent, person and tenant data and verify their database footprint.
- [ ] Harden automation firing, event admission and concurrency.
- [x] Remove the network wait from the product tools test.
- [ ] Run both suites once and finish the handoff.

Agents has no `make hooks` target. The worktree was created from main at `96693493`.
