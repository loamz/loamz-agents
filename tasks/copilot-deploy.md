# Copilot: one command to run Loamz Agents without Loamz Data

Branch from `task/agents-rust` in your own worktree: `git worktree add ../loamz-agents-deploy -b task/copilot-deploy task/agents-rust`. Work only there. Do not push. No code changes in `rs/`, `reader/` or `web/`: if one is needed, write it down instead.

Make `deploy/compose/standalone/`: a Compose file with the agents server (`rs/Dockerfile`), PostgreSQL 19, Keycloak (a realm file with a client for the audience `loamz-agents` and a first user whose subject is the installation admin), OpenBao (only for MCP credentials) and the document reader (`reader/`, add its Dockerfile, mode `raw_text`; PaddleOCR-VL as an optional profile).
- Settings are listed in `rs/crates/server/src/main.rs` and `reader/src/loamz/server/reader/config.py`. Secrets as files (`..._FILE`), none in the compose file or the repository; a script that makes them.
- Only official images. Pin versions. Non-root where the image allows. The reader on an internal network with no way out.
- `deploy/compose/standalone/README.md`: from a clean machine to a first answer, with the exact commands, and the model key as the one thing the person brings.
- Prove it: bring it up from scratch, sign in, create a workspace, send a message (use the stub or ask for a key; never write a key down). Report what you ran and what failed.
