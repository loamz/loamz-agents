# Brief for Copilot: CI fixes and HTTPS for the standalone stack

Work in your own worktree, never in the main checkout. Do not push. **Everything you report must be something you ran, with its output pasted; the lead will rerun it. Anything unverified must say "not verified".**

## 1. CI that is red on GitHub
- `loamz-python`: the **Release** workflow fails on `main` (commit 596b818). Find the failing step (`gh run view`, or the Actions page), fix the cause, and say why it failed. Also look at **Security**.
- `loamz-agents`: the **Security** workflow on `main` fails. Same.
- `loamz-data`: **Data CI** failed on recent `main` runs. Say which step and why; fix it if it is small, else describe it.
Each fix is its own commit, in the repo's own worktree.

## 2. HTTPS for the standalone stack (`loamz-agents/deploy/compose/standalone`)
The README says "put a TLS reverse proxy in front". Make it a file: `compose.https.yml` adding **Caddy** (official image, automatic certificates) in front of the agents server and Keycloak, on two host names set in `.env` (`CONSOLE_HOST`, `KEYCLOAK_HOST`); the server and Keycloak stop publishing ports. Update `gen-secrets.sh` to accept the https addresses before the first start (the realm is imported once). Verify with Caddy's internal CA on `localhost` names (`*.localhost` resolves to 127.0.0.1): sign in through the browser flow with curl or Playwright and show the output. Keep the README short and plain.
Handoff: `notes/cp-ci-https.md`.
