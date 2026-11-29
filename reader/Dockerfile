# syntax=docker/dockerfile:1.7
# loamz-reader: the document reader (PaddleOCR-VL and the built-in PDF/Office reading) over HTTP.
#
# Build from the repository root (the reader depends on server/engine):
#   docker build -f reader/Dockerfile -t loamz-reader .
#
# Default image is the raw-text engine (no Paddle, no models): small, CPU-only, and enough for text-layer
# PDFs and Office files. The PaddleOCR-VL engine is a separate, large build that is not made here.
FROM ghcr.io/astral-sh/uv:python3.13-bookworm-slim AS build
ENV UV_LINK_MODE=copy UV_COMPILE_BYTECODE=1 UV_PYTHON_DOWNLOADS=never
WORKDIR /app

# The reader is outside the uv workspace and depends on the engine by path (`../server/engine` from /app).
# The engine is an editable path dependency, so its source must be present before the first resolve.
COPY reader/pyproject.toml reader/uv.lock reader/README.md ./
COPY server/engine /server/engine

# Resolve and install the locked dependencies (no Paddle extras: raw_text only).
RUN --mount=type=cache,target=/root/.cache/uv \
    uv sync --frozen --no-dev --no-install-project

COPY reader/src ./src
RUN --mount=type=cache,target=/root/.cache/uv \
    uv sync --frozen --no-dev --no-editable

FROM python:3.13-slim-bookworm AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home reader

COPY --from=build --chown=reader:reader /app/.venv /app/.venv
ENV PATH="/app/.venv/bin:$PATH" \
    PYTHONUNBUFFERED=1 \
    PYTHONDONTWRITEBYTECODE=1 \
    LOAMZ_READER_HOST=0.0.0.0 \
    LOAMZ_READER_PORT=8080 \
    LOAMZ_READER_MODE=raw_text

USER reader
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${LOAMZ_READER_PORT}/v1/health" || exit 1
CMD ["sh", "-c", "exec uvicorn loamz.server.reader.app:app --host \"$LOAMZ_READER_HOST\" --port \"$LOAMZ_READER_PORT\""]
