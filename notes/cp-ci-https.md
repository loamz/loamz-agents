# CI and HTTPS handoff

No changes were pushed. `gh` was not installed (`Command 'gh' not found`); GitHub's public Actions API was reachable. The run-log download endpoint returned HTTP 403, but run and check annotations were available.

## Worktrees and commits

- `loamz-python-cp-ci-https`, branch `task/cp-python-release-ci`: no code commit; the required repair is a repository Actions setting.
- `loamz-agents-cp-security`, branch `task/cp-agents-security`: `8e7a156d fix(deps): update vulnerable locked packages`.
- `loamz-data-cp-ci`, branch `task/cp-data-ci`:
  - `2ad212a4 style(worker): apply rustfmt`
  - `a6256a78 test(web): update workspace history smoke`
  - `2ab2ae85 ci: repair Data workflow setup`
  - `e57a6d12 ci: scan changed history with gitleaks`
- `loamz-agents-cp-https`, branch `task/cp-ci-https`: `7be0c4f1 deploy: add Caddy HTTPS overlay`.

## CI findings and fixes

### loamz-python

Run `46312187820` (`Release`, main, `596b81825f0440c0d1223fc1b3b3674842f575cc`) failed in `release-please`. The check annotation was:

```text
release-please failed: GitHub Actions is not permitted to create or approve pull requests.
```

This is repository configuration, not a workflow-code defect. The repository must enable “Allow GitHub Actions to create and approve pull requests” under Settings > Actions > General > Workflow permissions (or provide an appropriately authorized token). I could not change that setting with the available access, so this is not fixed.

The Security run `46431025857` on the same commit was `success`.

### loamz-agents

Security run `46429893054` failed at `Known vulnerabilities in locked dependencies` / `pip-audit against uv.lock`. Running the workflow's exact export and audit command found:

```text
Found 7 known vulnerabilities in 4 packages
Name              Version ID              Fix Versions
... oauthlib       4.0.0   CVE-2026-49272  4.0.1
... opentelemetry-api 1.45.1 CVE-2026-126360 1.45.2
... pyasn1         0.6.4   CVE-2026-119196, CVE-2026-119194,
                              CVE-2026-119197, CVE-2026-119195 0.6.5
... soupsieve      3.0.4   CVE-2026-126190 4.0.0
```

The lockfile updates these packages to `oauthlib 4.0.1`, `opentelemetry-api 1.46.1`, `pyasn1 0.6.5`, and `soupsieve 4.1.4`. Rerunning the audit printed:

```text
No known vulnerabilities found
```

The exact local check was `uv export --frozen --all-packages --all-extras --no-hashes --no-emit-workspace --no-emit-package loamz-core --no-emit-package loamz-identity --no-emit-package loamz-data --no-emit-package loamz-agents -o /tmp/agents-cp-requirements.txt && uvx pip-audit --requirement /tmp/agents-cp-requirements.txt --disable-pip --no-deps --strict --ignore-vuln PYSEC-2026-3740`.

### loamz-data

Data CI run `46263569036` on main failed at several independent steps. GitHub annotations reported:

```text
rust: Exit code 125 ... docker create ... -c max_connections=400 ... postgres:17-alpine
secrets: missing gitleaks license ... store it as a GitHub Secret named GITLEAKS_LICENSE
web: Run history browser smoke (fixture API) — Process completed with exit code 1.
worker: Run cd server/worker && cargo fmt --check — Process completed with exit code 1.
docs/e2e/sdk: Unable to resolve action actions/setup-python@0a5c61591373683505ea898e09a6ea81b3051ad4
supply: Unable to resolve action embarkstudios/cargo-deny-action@e9b251cfcf0d7f4be812d46e31b6e6c1e56b3e8c
sandbox: The job has exceeded the maximum execution time of 20m0s; the operation was canceled.
```

The fixes are:

- Removed the invalid Docker `-c` option and set `POSTGRES_INITDB_ARGS: "-c max_connections=400"`. A local PostgreSQL 17 `initdb` check printed `max_connections = 400`.
- Replaced the organization-licensed Gitleaks Action with the official CLI image pinned by digest. It scans the push/PR commit range, not all history: a full-history local scan found 73 existing fixture/example matches. The event-range scans printed `no leaks found` (`4 commits scanned` for both push and PR ranges).
- Replaced the nonexistent setup-python and cargo-deny SHAs with verified upstream refs: setup-python v6.3.0 `ece7cb06caefa5fff74198d8649806c4678c61a1`; cargo-deny-action v2.0.12 `30f817c6f72275c6d54dc744fbca09ebc958599f`.
- Applied `cargo fmt` to `server/worker`; `cd server/worker && cargo fmt --check` then exited 0 with no output.
- Updated the browser smoke to the current workspace routes and fixture endpoints, including workspace files, members and people. The local CI command `pnpm test:browser` now prints `Workspace screens, filtering and restricted output browser smoke passed (fixture API).`
- Raised the gVisor job timeout from 20 to 30 minutes after the same serial verification step timed out on three recent main runs. The privileged, full GitHub sandbox run was not rerun locally; this timeout change is not verified on GitHub.

The workflow YAML parsed successfully (`workflow YAML parsed`), and `git diff --check` passed. No post-fix GitHub run was triggered because the task forbids pushing.

## HTTPS verification

The HTTPS overlay is in `deploy/compose/standalone/compose.https.yml`; `Caddyfile` proxies `CONSOLE_HOST` to `agents:8001` and `KEYCLOAK_HOST` to `keycloak:8080`. `ports: !reset []` removes direct agent and Keycloak host ports. The secret generator accepts both hostnames before first startup, writes HTTPS `CONSOLE_URL`/`KEYCLOAK_URL`, and keeps HTTP defaults when neither hostname is set. Keycloak trusts the Caddy forwarded scheme via `--proxy-headers=xforwarded`.

Local setup used a disposable key and alternate ports because another service owns host 80/443:

```sh
OPENAI_API_KEY=not-a-real-key CONSOLE_HOST=agents.localhost KEYCLOAK_HOST=keycloak.localhost PORT_HTTP=18080 PORT_HTTPS=18443 ./gen-secrets.sh
docker compose -p loamz-cp-ci-https -f compose.yml -f compose.https.yml up -d --build
```

Observed output included:

```text
CONSOLE_URL=https://agents.localhost:18443
KEYCLOAK_URL=https://keycloak.localhost:18443
agents: healthy
keycloak: healthy
reader: healthy
postgres: healthy
caddy: started
```

Caddy's logs said `certificate obtained successfully` for both `agents.localhost` and `keycloak.localhost`, with `issuer: local`. The root certificate was copied from `/data/caddy/pki/authorities/local/root.crt`; curl used `--cacert /tmp/loamz-caddy-root.crt` (no certificate bypass). Checks returned:

```text
agents health: HTTP 200
HTTP redirect: 301 https://agents.localhost:18443/healthz
HTTPS health: HTTP 200
```

Public Keycloak discovery returned:

```json
{
  "issuer": "https://keycloak.localhost:18443/realms/loamz",
  "jwks_uri": "https://keycloak.localhost:18443/realms/loamz/protocol/openid-connect/certs",
  "token_endpoint": "https://keycloak.localhost:18443/realms/loamz/protocol/openid-connect/token"
}
```

The agents container's internal discovery returned `jwks_uri` and `token_endpoint` at `http://keycloak:8080`, as intended. The console `/config.json` returned authority `https://keycloak.localhost:18443/realms/loamz` and client `loamz-console`.

Curl completed the authorization-code PKCE login, exchanged the code, and called the API using the Caddy CA:

```text
browser authorization-code login: callback received
token exchange: HTTP 200
{
  "subject": "19af03b7-b059-4277-862b-0e709fa2e108",
  "name": "Installation Admin"
}
```

The stack was stopped with `docker compose down -v`; its generated dummy-key `secrets/`, `.env`, Caddy CA and cookies were removed. The public-DNS/ACME path and GitHub workflow reruns are not verified. No real model key was used or written down.
