# Make the Rust CI real (Copilot)

Repo `loamz-agents`, from `task/agents-rust` (pushed). You cannot push; the owner does. Paste real output for every claim; a claim without output will be treated as not done.

State: `.github/workflows/rust.yml` and `web.yml` exist; `ci.yml` and `security.yml` are the Python era. Branch `task/agents-rust` now has Marketplace, voice, installs, a new migration (`0018_installs.sql`) and a spec file `specs/agents/next/openapi.yaml` that a test holds equal to the code.

Do:
1. Read `rust.yml`: does it run the whole gate that we run by hand: `cargo fmt --all --check`, `clippy --workspace --all-targets -D warnings`, `cargo test --workspace` on SQLite **and** on PostgreSQL 19 (service container `postgres:19-alpine`, `LOAMZ_TEST_POSTGRES=postgres://postgres:<pw>@127.0.0.1:<port>/agents_test`, wait until it is ready), `cargo deny check`, `cargo audit`, `python3 scripts/check-deps.py`? Fix what is missing. Pin actions by full SHA and say how you checked each SHA is the tag you name.
2. Add a check that `./target/debug/loamz-agents openapi` equals `specs/agents/next/openapi.yaml` and that `pnpm gen:api` leaves `web/src/lib/api-types.ts` unchanged (the web workflow does the second).
3. `ci.yml` and `security.yml` still test Python: mark which jobs die when Python is deleted (list them; do not delete yet).
4. Rerun the privileged sandbox job that you could not run, or say exactly why not.
5. Once the owner pushes `task/agents-rust`, read the runs for that branch and report each failure with its log lines. Fix only CI files.

The `loamz-python` Release failure needs the **loamz org** to allow "Allow GitHub Actions to create and approve pull requests" (greyed out at repo level): the owner's. If it stays locked, change `release.yml` to push the release branch and open the PR with a documented manual step.
