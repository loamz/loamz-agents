# Loamz Agents, on its own

The agents server with its web console, PostgreSQL 19, Keycloak and the document reader, on one machine. No Loamz Data needed.

## Start

You need Docker with Compose, `openssl`, and an OpenAI API key.

```sh
cd deploy/compose/standalone
./gen-secrets.sh                 # asks for the key; writes ./secrets and .env
docker compose up -d --build     # the first build takes several minutes
```

Open <http://localhost:8001> and sign in as `admin`; the password is in `secrets/admin_password`. Make a workspace, then add
knowledge, agents and workflows. Other ports: `PORT_AGENTS=8011 PORT_KEYCLOAK=8083 ./gen-secrets.sh`.

Single sign-on (Google, Microsoft, any OpenID Connect or SAML provider) is set up in Keycloak, under the `loamz` realm's
identity providers; the Agents server only checks the tokens Keycloak issues.

Add a person in Keycloak (<http://localhost:8082>, user `admin`, password in `secrets/keycloak_admin_password`, realm `loamz`). They
sign in to the console, copy their subject ID from the account menu, and a workspace admin adds it under Members.

## What it keeps, and starting over

Conversations and records are in the `pgdata` volume, uploaded files in `files`. `docker compose down` keeps them.
`docker compose down -v` deletes them; delete `secrets/` and `.env` too before making new ones.

## Not for a public address as it is

Everything listens on `127.0.0.1` over plain HTTP. To let others reach it, put a TLS reverse proxy in front of the server and
Keycloak, and set `CONSOLE_URL` and `KEYCLOAK_URL` in `.env` to the `https://` addresses **before the first start** (the realm is
imported once; afterwards change the client's redirect address in Keycloak).

## Not in this stack

- **Code interpreter** (`run_python`): the sandbox service needs host privileges that a plain container does not have. Run
  `loamz-sandbox` on the host (see `notes/cx-sandbox.md`) and set `LOAMZ_AGENTS_SANDBOX_URL` and
  `LOAMZ_AGENTS_SANDBOX_TOKEN_FILE`. Not yet tried with this Compose file.
- **MCP servers that need a credential**: the server keeps those in OpenBao over HTTPS; set `LOAMZ_AGENTS_OPENBAO_*` to yours.
- **Web fetch and search**: off unless `LOAMZ_AGENTS_WEB=on`.
- **Scanned pages** need the reader's PaddleOCR-VL engine; this reader reads PDFs with text and Office files.

## Check it without a key

A canned model instead of the real one:

```sh
OPENAI_API_KEY=not-a-key ./gen-secrets.sh
docker compose -f compose.yml -f check/compose.check.yml up -d --build
```
