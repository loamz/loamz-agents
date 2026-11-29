# syntax=docker/dockerfile:1.7
# Adapted from Loamz Data's runner/rootfs.
FROM python:3.12-slim
RUN --mount=from=ghcr.io/astral-sh/uv:0.10.11,source=/uv,target=/usr/local/bin/uv \
    --mount=type=bind,source=requirements.txt,target=/tmp/requirements.txt \
    uv pip install --system --no-cache --only-binary=:all: --require-hashes -r /tmp/requirements.txt \
    && mkdir -p /workspace /inputs
