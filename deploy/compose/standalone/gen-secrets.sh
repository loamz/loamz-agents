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

port=${PORT_AGENTS:-8001}
sign_in_port=${PORT_KEYCLOAK:-8082}
http_port=${PORT_HTTP:-80}
https_port=${PORT_HTTPS:-443}
console_host=${CONSOLE_HOST:-}
keycloak_host=${KEYCLOAK_HOST:-}

valid_host() {
  case "$1" in
    ''|.*|*.) return 1 ;;
    *[!A-Za-z0-9.-]*|*..*) return 1 ;;
  esac
}

if [ -n "$console_host" ] || [ -n "$keycloak_host" ]; then
  [ -n "$console_host" ] && [ -n "$keycloak_host" ] || {
    echo "set both CONSOLE_HOST and KEYCLOAK_HOST to enable HTTPS" >&2
    exit 1
  }
  valid_host "$console_host" && valid_host "$keycloak_host" || {
    echo "CONSOLE_HOST and KEYCLOAK_HOST must be hostnames without a scheme, port, or path" >&2
    exit 1
  }
  if [ "$https_port" = 443 ]; then
    console_url="https://$console_host"
    keycloak_url="https://$keycloak_host"
  else
    console_url="https://$console_host:$https_port"
    keycloak_url="https://$keycloak_host:$https_port"
  fi
else
  console_url="http://localhost:$port"
  keycloak_url="http://localhost:$sign_in_port"
fi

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

cat > .env <<ENV
ADMIN_SUBJECT=$(cat /proc/sys/kernel/random/uuid)
PORT_AGENTS=$port
PORT_KEYCLOAK=$sign_in_port
PORT_HTTP=$http_port
PORT_HTTPS=$https_port
CONSOLE_HOST=$console_host
KEYCLOAK_HOST=$keycloak_host
CONSOLE_URL=$console_url
KEYCLOAK_URL=$keycloak_url
SIGN_IN_NAME="${SIGN_IN_NAME:-Loamz}"
ENV

echo "Done. Start with: docker compose up -d --build"
echo "Sign in at $console_url as 'admin'; the password is in $(pwd)/secrets/admin_password"
