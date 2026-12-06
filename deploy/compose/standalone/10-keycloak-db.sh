#!/bin/sh
# Runs once, on an empty PostgreSQL data directory: create the database Keycloak uses.
# The agents server's own database (agentdb) is created by POSTGRES_DB and migrated by the server at start.
set -eu
psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" <<-EOSQL
    CREATE DATABASE keycloak;
EOSQL
