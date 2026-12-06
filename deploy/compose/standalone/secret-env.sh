#!/bin/sh
# Load every VAR_FILE in the environment into VAR, then run the command.
#
# Keycloak and the reader read plain environment variables, not _FILE. This wrapper reads each mounted secret
# (for example KC_DB_PASSWORD_FILE) into its variable (KC_DB_PASSWORD) and execs the command. The agents server
# reads _FILE itself and does not use this.
set -eu

for var in $(env | sed -n 's/^\([A-Za-z_][A-Za-z0-9_]*\)_FILE=.*/\1/p'); do
  file_var="${var}_FILE"
  eval "file=\${$file_var}"
  if [ -n "${file:-}" ] && [ -f "$file" ]; then
    value="$(cat "$file")"
    export "$var=$value"
  fi
done

exec "$@"
