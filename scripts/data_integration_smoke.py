#!/usr/bin/env python3
"""Start private Data, MLflow and Agents processes and prove gateway, MCP and identity isolation.

Needs the Data dev containers and accounts, the Data main debug binary built at target/data/debug/loamz-data,
~/.cache/loamz/mlflow-venv, and Data's .dev/agents-client-secret. Does not use the dev application ports.
"""

from __future__ import annotations

import json
import os
import signal
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT.parent / "loamz-data"
MLFLOW = Path.home() / ".cache/loamz/mlflow-venv/bin/python"


def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def request(method, url, token=None, body=None, allowed=(200, 201, 202, 204)):
    headers = {"Authorization": f"Bearer {token}"} if token else {}
    if body is not None:
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(
        url,
        data=json.dumps(body).encode() if body is not None else None,
        method=method,
        headers=headers,
    )
    try:
        with urllib.request.urlopen(req, timeout=60) as reply:
            raw = reply.read()
            return reply.status, raw
    except urllib.error.HTTPError as error:
        if error.code in allowed:
            return error.code, error.read()
        raise RuntimeError(f"{method} {url.split('?')[0]} returned {error.code}") from None


def value(method, url, token=None, body=None, allowed=(200, 201, 202, 204)):
    status, raw = request(method, url, token, body, allowed)
    return status, json.loads(raw) if raw else None


def ready(url, process):
    for _ in range(300):
        if process.poll() is not None:
            raise RuntimeError(f"process exited before {url} was ready")
        try:
            if urllib.request.urlopen(url, timeout=1).status == 200:
                return
        except OSError, urllib.error.URLError:
            time.sleep(0.2)
    raise RuntimeError(f"{url} did not become ready")


class Provider(BaseHTTPRequestHandler):
    seen_tool_result = False

    def log_message(self, *args):
        pass

    def do_POST(self):
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        messages = payload.get("messages", [])
        done = any(m.get("role") == "tool" for m in messages)
        if done:
            Provider.seen_tool_result = True
        tools = payload.get("tools", [])
        chosen = next(
            (
                t["function"]["name"]
                for t in tools
                if t.get("function", {}).get("name", "").startswith("data__list_catalog_")
            ),
            None,
        )
        if not done and chosen:
            msg = {
                "role": "assistant",
                "content": None,
                "tool_calls": [
                    {
                        "id": "call1",
                        "type": "function",
                        "function": {"name": chosen, "arguments": "{}"},
                    }
                ],
            }
            delta = {
                "tool_calls": [
                    {
                        "index": 0,
                        "id": "call1",
                        "type": "function",
                        "function": {"name": chosen, "arguments": "{}"},
                    }
                ]
            }
            finish = "tool_calls"
        else:
            msg, delta, finish = (
                {"role": "assistant", "content": "gateway proof complete"},
                {"content": "gateway proof complete"},
                "stop",
            )
        if payload.get("stream"):
            chunks = [
                {
                    "id": "smoke",
                    "object": "chat.completion.chunk",
                    "created": 1,
                    "model": "gpt-4o-mini",
                    "choices": [{"index": 0, "delta": delta, "finish_reason": None}],
                },
                {
                    "id": "smoke",
                    "object": "chat.completion.chunk",
                    "created": 1,
                    "model": "gpt-4o-mini",
                    "choices": [{"index": 0, "delta": {}, "finish_reason": finish}],
                    "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15},
                },
            ]
            raw = (
                "".join("data: " + json.dumps(c) + "\n\n" for c in chunks) + "data: [DONE]\n\n"
            ).encode()
            ctype = "text/event-stream"
        else:
            raw = json.dumps(
                {
                    "id": "smoke",
                    "object": "chat.completion",
                    "created": 1,
                    "model": "gpt-4o-mini",
                    "choices": [{"index": 0, "finish_reason": finish, "message": msg}],
                    "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15},
                }
            ).encode()
            ctype = "application/json"
        self.send_response(200)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)


def main():
    processes = []
    server = None
    mlflow_pid = None
    vault_path = f"agents-smoke-{os.getpid()}"
    with tempfile.TemporaryDirectory(prefix="loamz-data-integration-") as directory:
        work = Path(directory)
        try:
            cert, key = work / "cert.pem", work / "key.pem"
            subprocess.run(
                [
                    "openssl",
                    "req",
                    "-x509",
                    "-newkey",
                    "rsa:2048",
                    "-nodes",
                    "-days",
                    "1",
                    "-subj",
                    "/CN=localhost",
                    "-addext",
                    "subjectAltName=DNS:localhost,IP:127.0.0.1",
                    "-keyout",
                    str(key),
                    "-out",
                    str(cert),
                ],
                check=True,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            server = HTTPServer(("127.0.0.1", 0), Provider)
            provider_port = server.server_port
            tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            tls.load_cert_chain(cert, key)
            server.socket = tls.wrap_socket(server.socket, server_side=True)
            threading.Thread(target=server.serve_forever, daemon=True).start()
            ml_port, data_port, flight_port, agents_port = port(), port(), port(), port()
            base_env = {
                **os.environ,
                "SSL_CERT_FILE": str(cert),
                "REQUESTS_CA_BUNDLE": str(cert),
                "MLFLOW_GATEWAY_API_BASE_ALLOW_PRIVATE_IPS": "true",
            }
            cmd = 'source scripts/lib-mlflow.sh; mlflow_native "$1" "$2" "$3"; echo "$MLFLOW_PID"'
            mlflow_pid = int(
                subprocess.check_output(
                    ["bash", "-c", cmd, "bash", str(work / "mlflow"), str(ml_port), str(MLFLOW)],
                    cwd=DATA,
                    env=base_env,
                    text=True,
                ).strip()
            )
            for _ in range(300):
                try:
                    with socket.create_connection(("127.0.0.1", ml_port), timeout=1):
                        break
                except OSError:
                    time.sleep(0.2)
            else:
                raise RuntimeError("MLflow did not start")
            bao_token = work / "bao-token"
            bao_token.write_text("loamz-dev-only")
            req = urllib.request.Request(
                f"http://127.0.0.1:8200/v1/secret/data/{vault_path}",
                data=json.dumps(
                    {
                        "data": {
                            "door_key": (work / "mlflow/door.key").read_text(),
                            "kek": (work / "mlflow/kek").read_text(),
                        }
                    }
                ).encode(),
                headers={"X-Vault-Token": "loamz-dev-only", "Content-Type": "application/json"},
                method="POST",
            )
            urllib.request.urlopen(req, timeout=5).close()
            data_url = f"http://127.0.0.1:{data_port}"
            denv = {
                **base_env,
                "LOAMZ_DATA_LISTEN": f"127.0.0.1:{data_port}",
                "LOAMZ_DATA_FLIGHT_LISTEN": f"127.0.0.1:{flight_port}",
                "LOAMZ_DATA_DATABASE_URL": f"sqlite:{work}/data.db?mode=rwc",
                "LOAMZ_DATA_OIDC_ISSUER": "http://127.0.0.1:8082/realms/loamz",
                "LOAMZ_DATA_AGENT_CLIENTS": "loamz-agents",
                "LOAMZ_DATA_OPENBAO_ADDR": "http://127.0.0.1:8200",
                "LOAMZ_DATA_OPENBAO_TOKEN_FILE": str(bao_token),
                "LOAMZ_DATA_BUCKET": "loamz-data",
                "LOAMZ_DATA_BUCKET_ENDPOINT": "http://127.0.0.1:9000",
                "LOAMZ_DATA_BUCKET_STS_ENDPOINT": "http://127.0.0.1:9000",
                "LOAMZ_DATA_BUCKET_KEY_ID_REF": "loamz-data/bucket#key_id",
                "LOAMZ_DATA_BUCKET_SECRET_REF": "loamz-data/bucket#secret",
                "LOAMZ_DATA_STORAGE_ALLOW_PRIVATE": "true",
                "LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV": "true",
                "LOAMZ_DATA_MLFLOW_URL": f"http://127.0.0.1:{ml_port}/mlflow-ui",
                "LOAMZ_DATA_MLFLOW_DOOR_KEY_REF": f"{vault_path}#door_key",
                "LOAMZ_DATA_GATEWAY_KEK_REF": f"{vault_path}#kek",
                "LOAMZ_DATA_GATEWAY_SYNC_SECONDS": "2",
            }
            processes.append(
                subprocess.Popen(
                    [str(ROOT / "target/data/debug/loamz-data"), "serve"],
                    env=denv,
                    stdout=open(work / "data.log", "w"),
                    stderr=subprocess.STDOUT,
                    start_new_session=True,
                )
            )
            ready(data_url + "/readyz", processes[-1])

            def token(who):
                return subprocess.check_output(
                    [sys.executable, str(DATA / "deploy/dev/token.py"), who], text=True
                ).strip()

            ana, bob = token("ana"), token("bob")
            _, me = value("GET", data_url + "/api/v1/me", ana)
            org = next(o["id"] for o in me["orgs"] if o["alias"] == "acme")
            value("POST", f"{data_url}/api/v1/orgs/{org}/account", ana, {}, (201, 409))
            value(
                "POST",
                f"{data_url}/api/v1/orgs/{org}/workspaces",
                ana,
                {"name": "AgentsSmoke"},
                (201, 409),
            )
            _, workspaces = value("GET", f"{data_url}/api/v1/orgs/{org}/workspaces", ana)
            ws = next(w["id"] for w in workspaces["items"] if w["name"] == "AgentsSmoke")
            value(
                "PUT",
                f"{data_url}/api/v1/workspaces/{ws}/members",
                ana,
                {"principal": "sp:loamz-agents", "role": "user"},
            )
            value(
                "POST",
                f"{data_url}/api/v1/workspaces/{ws}/mlflow/api/2.0/mlflow/experiments/search",
                ana,
                {},
            )
            gateway = f"{data_url}/api/v1/workspaces/{ws}/gateway"
            value(
                "POST",
                gateway + "/secrets",
                ana,
                {
                    "name": "smoke-key",
                    "provider": "openai",
                    "api_key": "smoke-provider-key",
                    "api_base": f"https://localhost:{provider_port}/v1",
                },
            )
            _, endpoint = value(
                "POST",
                gateway + "/endpoints",
                ana,
                {
                    "name": "smoke-chat",
                    "models": [
                        {"provider": "openai", "model": "gpt-4o-mini", "secret": "smoke-key"}
                    ],
                },
            )
            value(
                "PUT",
                gateway + f"/endpoints/{endpoint['id']}/access",
                ana,
                {"principals": [{"principal": f"user:{me['subject']}", "can": "use"}]},
            )
            aenv = {
                **os.environ,
                "LOAMZ_AGENTS_OIDC__ISSUER": "http://127.0.0.1:8082/realms/loamz",
                "LOAMZ_AGENTS_OIDC__INSECURE_HTTP": "true",
                "LOAMZ_AGENTS_OIDC__PERSONAL_TENANT": "smoke",
                "LOAMZ_AGENTS_DATABASE__PATH": str(work / "agents.db"),
                "LOAMZ_AGENTS_FILES__PATH": str(work / "files"),
                "LOAMZ_AGENTS_DATA__URL": data_url,
                "LOAMZ_AGENTS_DATA__EXCHANGE_CLIENT_ID": "loamz-agents",
                "LOAMZ_AGENTS_DATA__EXCHANGE_CLIENT_SECRET_FILE": str(
                    DATA / ".dev/agents-client-secret"
                ),
            }
            agents_url = f"http://127.0.0.1:{agents_port}"
            processes.append(
                subprocess.Popen(
                    [
                        str(ROOT / ".venv/bin/loamz-agents-server"),
                        "serve",
                        "--host",
                        "127.0.0.1",
                        "--port",
                        str(agents_port),
                    ],
                    env=aenv,
                    stdout=open(work / "agents.log", "w"),
                    stderr=subprocess.STDOUT,
                    start_new_session=True,
                )
            )
            ready(agents_url + "/health", processes[-1])
            _, models = value("GET", f"{agents_url}/api/v1/data/workspaces/{ws}/models", ana)
            assert "loamz-data/smoke-chat" in models
            _, tools = value("GET", f"{agents_url}/api/v1/data/workspaces/{ws}/tools", ana)
            tool = next(t["name"] for t in tools if t["remote_name"] == "list_catalog")
            _, agent = value(
                "POST",
                agents_url + "/api/v1/agents",
                ana,
                {
                    "name": "Data smoke",
                    "data_workspace": ws,
                    "model": "loamz-data/smoke-chat",
                    "allowed_tools": [tool],
                },
            )
            _, thread = value(
                "POST", agents_url + "/api/v1/threads", ana, {"agent_id": agent["id"]}
            )
            _, stream = request(
                "POST",
                agents_url + "/api/v1/chat",
                ana,
                {"thread_id": thread["id"], "agent_id": agent["id"], "prompt": "List my catalogs."},
            )
            if (
                b"run.failed" in stream
                or b"gateway proof complete" not in stream
                or not Provider.seen_tool_result
            ):
                raise RuntimeError("agent chat did not complete a Data MCP tool call")
            print("agent chat: gateway answered and Data MCP list_catalog returned to the model")
            for _ in range(45):
                _, usage = value("GET", gateway + "/usage?by=person", ana)
                if usage["total"]["requests"] >= 1:
                    break
                time.sleep(1)
            else:
                raise RuntimeError("Data gateway usage did not record the chat")
            print(f"gateway usage: {usage['total']['requests']} requests")
            status, _ = request(
                "GET", f"{agents_url}/api/v1/data/workspaces/{ws}/models", bob, allowed=(200, 404)
            )
            if status != 404:
                raise RuntimeError(f"another person could see the workspace: {status}")
            status, _ = request(
                "GET", agents_url + f"/api/v1/agents/{agent['id']}", bob, allowed=(200, 404)
            )
            if status != 404:
                raise RuntimeError(f"another person could see the agent: {status}")
            print("another person: Data workspace and agent both 404")
            print("SMOKE PASS")
        finally:
            if server:
                server.shutdown()
                server.server_close()
            for process in processes:
                try:
                    os.killpg(process.pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
            if mlflow_pid:
                try:
                    os.killpg(mlflow_pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
            req = urllib.request.Request(
                f"http://127.0.0.1:8200/v1/secret/metadata/{vault_path}",
                headers={"X-Vault-Token": "loamz-dev-only"},
                method="DELETE",
            )
            try:
                urllib.request.urlopen(req, timeout=5).close()
            except OSError:
                pass


if __name__ == "__main__":

    def stop(_signal, _frame):
        raise SystemExit("smoke interrupted")

    signal.signal(signal.SIGTERM, stop)
    main()
