#!/bin/sh
# Checks the code interpreter of a running stack: Python runs, numpy loads, the network is off, and a file written in the shared
# folder belongs to the agents server's user. It leaves its small folder (check/) in the files volume. Run from
# deploy/compose/standalone after:  docker compose -f compose.yml -f compose.code.yml up -d --build
set -eu
cd "$(dirname "$0")/.."
compose="docker compose -f compose.yml -f compose.code.yml"
$compose exec -T sandbox sh -eu <<'IN'
api=http://127.0.0.1:8091/v1/sessions
auth="Authorization: Bearer $(cat /run/secrets/sandbox_token)"
call() { curl -fsS -H "$auth" -H 'content-type: application/json' "$@"; }
mkdir -p /data/files/check/folder
chown -R 10001:10001 /data/files/check
call -X DELETE "$api/check" >/dev/null 2>&1 || true
call -d '{"id":"check","mounts":[{"target":"/workspace","source":"check/folder","read_only":false}]}' "$api" >/dev/null
code='import socket, numpy, pandas\nopen(\"out.txt\",\"w\").write(str(6*7))\ntry:\n    socket.create_connection((\"192.0.2.1\",80),timeout=0.3)\n    print(\"NETWORK OPEN\")\nexcept OSError:\n    print(\"no network\")\nprint(\"numpy\", numpy.__version__)'
reply=$(call -d "{\"code\":\"$code\",\"timeout_ms\":60000}" "$api/check/exec")
echo "$reply"
call -X DELETE "$api/check" >/dev/null
echo "$reply" | grep -q '"ok":true' || { echo "FAIL: the code did not run"; exit 1; }
echo "$reply" | grep -q 'no network' || { echo "FAIL: the network was reachable"; exit 1; }
[ "$(stat -c %u /data/files/check/folder/out.txt)" = 10001 ] || { echo "FAIL: the file belongs to the wrong user"; exit 1; }
echo "OK: the code interpreter works"
IN
