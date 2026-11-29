#!/bin/sh
# Makes ./secrets and .env, once. The one thing you bring is the model's key: OPENAI_API_KEY in the environment, or typed when asked.
set -eu
cd "$(dirname "$0")"
[ ! -e secrets ] && [ ! -e .env ] || { echo "secrets/ or .env is already there; delete both to start over (and the volumes: docker compose down -v)" >&2; exit 1; }

key=${OPENAI_API_KEY:-}
if [ -z "$key" ]; then
  printf 'OpenAI API key (not shown): ' >&2
  stty -echo 2>/dev/null || true
  read -r key
  stty echo 2>/dev/null || true
  printf '\n' >&2
fi
[ -n "$key" ] || { echo "no key given" >&2; exit 1; }

# The folder is yours alone; each file is readable so that a container's own user can read the one mounted into it.
umask 077
mkdir secrets
put() { printf '%s' "$2" > "secrets/$1"; chmod 444 "secrets/$1"; }
random() { openssl rand -hex 24; }

database=$(random)
put postgres_password "$database"
put database_url "postgres://loamz:$database@postgres:5432/agentdb"
put keycloak_admin_password "$(random)"
put admin_password "$(random)"
put reader_token "$(random)"
put sandbox_token "$(random)$(random)"
put openai_api_key "$key"

port=${PORT_AGENTS:-8001}
sign_in_port=${PORT_KEYCLOAK:-8082}
cat > .env <<ENV
ADMIN_SUBJECT=$(cat /proc/sys/kernel/random/uuid)
PORT_AGENTS=$port
PORT_KEYCLOAK=$sign_in_port
CONSOLE_URL=http://localhost:$port
KEYCLOAK_URL=http://localhost:$sign_in_port
ENV

echo "Done. Start with: docker compose up -d --build"
echo "Sign in at http://localhost:$port as 'admin'; the password is in $(pwd)/secrets/admin_password"
