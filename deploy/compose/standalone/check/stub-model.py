"""A tiny OpenAI-compatible model, so the standalone stack answers without a key.

It speaks exactly the two endpoints the agents server calls:

  POST /v1/chat/completions   streamed server-sent events (``stream: true``)
  POST /v1/embeddings         a deterministic vector per input text

The answer is canned: it echoes the last thing the person said. That is enough
to prove the whole path (sign-in -> workspace -> thread -> message -> answer)
end to end with no vendor account. Point ``LOAMZ_AGENTS_OPENAI_BASE_URL`` at
this service and set any non-empty ``LOAMZ_AGENTS_OPENAI_API_KEY``.

Standard library only: it runs on a bare ``python:3.13-slim`` with no install.
"""

from __future__ import annotations

import hashlib
import json
import os
import struct
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = int(os.environ.get("STUB_PORT", "8080"))
# The embedding width the knowledge store expects; small and fixed is fine.
DIMENSIONS = int(os.environ.get("STUB_EMBED_DIMENSIONS", "256"))


def _last_user_text(messages: list[dict]) -> str:
    for message in reversed(messages):
        if message.get("role") == "user":
            content = message.get("content")
            if isinstance(content, str):
                return content
            if isinstance(content, list):  # content parts
                return " ".join(
                    part.get("text", "")
                    for part in content
                    if isinstance(part, dict)
                )
    return ""


def _embedding(text: str) -> list[float]:
    """A stable pseudo-embedding: hash the text into a fixed-width vector."""
    digest = hashlib.sha256(text.encode("utf-8")).digest()
    raw = (digest * ((DIMENSIONS * 4 // len(digest)) + 1))[: DIMENSIONS * 4]
    values = struct.unpack(f"<{DIMENSIONS}f", raw)
    # Normalise so cosine similarity behaves.
    norm = sum(v * v for v in values) ** 0.5 or 1.0
    return [v / norm for v in values]


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt: str, *args) -> None:  # quieter logs
        print("stub-model:", fmt % args, flush=True)

    def _read_json(self) -> dict:
        length = int(self.headers.get("content-length", "0") or "0")
        body = self.rfile.read(length) if length else b"{}"
        try:
            return json.loads(body or b"{}")
        except json.JSONDecodeError:
            return {}

    def _send_json(self, status: int, payload: dict) -> None:
        data = json.dumps(payload).encode("utf-8")
        self.send_response(status)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self) -> None:  # health
        if self.path in ("/health", "/healthz", "/v1/health"):
            self._send_json(200, {"status": "ok"})
        else:
            self._send_json(404, {"error": {"message": "not found"}})

    def do_POST(self) -> None:
        if self.path == "/v1/chat/completions":
            self._chat()
        elif self.path == "/v1/embeddings":
            self._embeddings()
        else:
            self._send_json(404, {"error": {"message": "not found"}})

    def _chat(self) -> None:
        body = self._read_json()
        model = body.get("model", "stub")
        said = _last_user_text(body.get("messages", []))
        answer = (
            "This is the standalone stub model. You said: "
            f"{said.strip() or '(nothing)'}"
        )
        prompt_tokens = sum(
            len(str(m.get("content", ""))) for m in body.get("messages", [])
        ) // 4
        completion_tokens = len(answer) // 4

        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.send_header("cache-control", "no-cache")
        self.send_header("connection", "keep-alive")
        self.end_headers()

        def emit(obj: dict) -> None:
            self.wfile.write(f"data: {json.dumps(obj)}\n\n".encode("utf-8"))
            self.wfile.flush()

        # A few content deltas, then usage, then the terminator.
        words = answer.split(" ")
        for i, word in enumerate(words):
            piece = word if i == 0 else " " + word
            emit(
                {
                    "id": "chatcmpl-stub",
                    "object": "chat.completion.chunk",
                    "model": model,
                    "choices": [
                        {"index": 0, "delta": {"content": piece}, "finish_reason": None}
                    ],
                }
            )
        emit(
            {
                "id": "chatcmpl-stub",
                "object": "chat.completion.chunk",
                "model": model,
                "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
                "usage": {
                    "prompt_tokens": prompt_tokens,
                    "completion_tokens": completion_tokens,
                    "total_tokens": prompt_tokens + completion_tokens,
                },
            }
        )
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def _embeddings(self) -> None:
        body = self._read_json()
        model = body.get("model", "stub-embed")
        inputs = body.get("input", [])
        if isinstance(inputs, str):
            inputs = [inputs]
        data = [
            {"object": "embedding", "index": i, "embedding": _embedding(str(text))}
            for i, text in enumerate(inputs)
        ]
        self._send_json(
            200,
            {
                "object": "list",
                "model": model,
                "data": data,
                "usage": {"prompt_tokens": 0, "total_tokens": 0},
            },
        )


if __name__ == "__main__":
    print(f"stub-model listening on 0.0.0.0:{PORT}", flush=True)
    ThreadingHTTPServer(("0.0.0.0", PORT), Handler).serve_forever()
