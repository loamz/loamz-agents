# Loamz Agents

Standalone agents server, PostgreSQL, Keycloak and document reader. Docker Compose and an OpenAI API key are required.

## HTTP on this machine

```sh
cd deploy/compose/standalone
./gen-secrets.sh
docker compose up -d --build
```

Models: chat `gpt-5.4-mini`, embeddings `text-embedding-3-small`; change them with `MODEL=` and `EMBEDDING_MODEL=` in `.env`. The OpenAI key is read from `OPENAI_API_KEY=` in `.env` when set, otherwise from `secrets/openai_api_key`. After editing either, `docker compose up -d`.

Open <http://localhost:8001> and sign in as `admin`. The password is in `secrets/admin_password`.

## The sign-in page

It is at the console's own address, `/login`. People sign in there with a password, and with any of these you add:

- **Google or your organization:** in Keycloak, open the `loamz` realm and then **Identity providers**. Each one gets a button, "Sign in with" and its **Display name**.
- **Your name at the top:** set it before the first start: `SIGN_IN_NAME="Acme" ./gen-secrets.sh`. Later, change **Display name** in **Realm settings**.
- **Your mark:** replace `deploy/sign-in-theme/loamz/login/resources/img/mark.svg`. The colours are at the top of `css/loamz.css` beside it.

Keycloak's admin page is <http://localhost:8082/admin>, on this machine only: user `admin`, password in `secrets/keycloak_admin_password`.

## Connectors

A connector may only reach hosts you allow. List them in `.env`, then run `docker compose up -d`:

```sh
LOAMZ_AGENTS_MCP_HOSTS=mcp.exa.ai,mcp.notion.com
```

## Local embeddings and speech

```sh
docker compose -f compose.yml -f compose.local.yml up -d --build
```

Embeddings run on Hugging Face text-embeddings-inference (`BAAI/bge-small-en-v1.5`) and transcription and speech on speaches (faster-whisper small, Kokoro voice `af_heart`), both on this machine and both speaking the OpenAI routes. The first start downloads about 1.5 GB; after that no call leaves the machine for them. Chat still uses the OpenAI key. Documents indexed before are indexed again, because vectors of different models are never compared. Live voice (the realtime key) is OpenAI's only. Use another local server with `LOAMZ_AGENTS_EMBEDDING_BASE_URL` and `LOAMZ_AGENTS_VOICE_BASE_URL` (and `_API_KEY` if it wants one).

## HTTPS

Set the hostname before generating secrets. For local testing, `.localhost` resolves to `127.0.0.1`:

```sh
CONSOLE_HOST=agents.localhost ./gen-secrets.sh
docker compose -f compose.yml -f compose.https.yml up -d --build
```

Open <https://agents.localhost>. Caddy obtains certificates automatically. If ports 80 or 443 are busy, set `PORT_HTTP` and `PORT_HTTPS` before generating secrets and include the HTTPS port in the browser URL. For a public hostname, point DNS to this machine and allow inbound ports 80 and 443 before starting.

To trust Caddy's local CA when using curl:

```sh
docker cp "$(docker compose -f compose.yml -f compose.https.yml ps -q caddy)":/data/caddy/pki/authorities/local/root.crt /tmp/loamz-caddy-root.crt
curl --cacert /tmp/loamz-caddy-root.crt https://agents.localhost/healthz
```

Keycloak imports its realm once. Choose the hostname before the first start; changing it later means changing the realm's **Frontend URL** and the `loamz-console` client's addresses in Keycloak.

`docker compose down` keeps data. Add `-v` to delete volumes; remove `secrets/` and `.env` to start over.
