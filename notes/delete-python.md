# Deleting Python (branch `task/delete-python`, not merged)

Removed here: `server/` (runtime, engine, agents: 915 files), the uv workspace (`pyproject.toml`, `uv.lock`, `.python-version`, `.importlinter`), `deploy/docker/` (the Python image), and the Python `Makefile` targets. The document reader (`reader/`, Python 3.13) stays.

Do not merge until all of these are done:
1. Loamz Chat no longer calls the Python server (Codex brief `tasks/cx-chat-switch.md`).
2. `deploy/compose/` (the cell: `compose.yml`, `compose.dev.yml`, `init/`, `demo-user.py`, `e2e.py`, `enable-google-login.py`, `gen-env.sh`) builds the Python image and uses the Python settings tree (`LOAMZ_AGENTS_*__*`). It needs a Rust port with Data (`rs/Dockerfile`, flat `LOAMZ_AGENTS_*` settings as in `deploy/compose/standalone/compose.yml`) or deleting. Owner decision.
3. CI: `ci.yml` (`python` job, `lint` if it runs ruff, `ci-ok` needs), `security.yml` (Python audit), `release.yml` (`runtime`, `server` jobs), `release-please-config.json` and `.release-please-manifest.json` (python packages), `.github/CODEOWNERS`. Copilot lists the dying jobs (`tasks/cp-rust-ci.md`).
4. `scripts/` Python helpers that import the server (`gen_openapi.py`, `workflow_gate.py`, `data_integration_smoke.py`, `e2e_loamz_data_interpreter.py`), `specs/agents/v1` (the Python spec; `next` becomes `v1` at the switch), and docs that name the Python packages (`README.md`, `CLAUDE.md`, `SPLIT.md`, `CONTRIBUTING.md`).
5. Marketplace shipped skills and the catalog now live in `rs/crates/server/catalog/marketplace.json`; nothing else in `server/` is read by Rust.
