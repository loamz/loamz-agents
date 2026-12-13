# The Loamz Agents server (Rust) and its web console: one binary on Debian, PostgreSQL only (no SQLite code in it).
# Build from the repository root:  docker build -f rs/Dockerfile -t loamz-agents:rs .
# Official images only (rust, node, debian).
FROM node:22-bookworm-slim@sha256:bb1bfa8eeb0ecbb463fc52f1b689d147b73f53cc57ab6cf0d22eb27504e27070 AS console
WORKDIR /src/web
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN corepack enable && pnpm install --frozen-lockfile
COPY web ./
RUN pnpm build

FROM rust:1.95-slim-bookworm@sha256:d7482085ff5b415f84dba5647ae71606650bdef00db7aeb69f4b3d170c3e4082 AS build
WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends python3 && rm -rf /var/lib/apt/lists/*
# The server holds its API description to the committed one at compile time.
COPY specs/agents/v1 specs/agents/v1
COPY rs rs
WORKDIR /src/rs
RUN cargo build --locked --release -p loamz-agents --no-default-features --features postgres,add-ons \
    && python3 notices.py > /src/THIRD-PARTY-NOTICES.txt

FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --no-create-home loamz \
    && mkdir -p /data/files && chown 10001 /data/files
COPY --from=build /src/rs/target/release/loamz-agents /usr/local/bin/loamz-agents
COPY --from=console /src/web/out /usr/share/loamz-agents/console
COPY LICENSE NOTICE /usr/share/doc/loamz-agents/
COPY --from=build /src/THIRD-PARTY-NOTICES.txt /usr/share/doc/loamz-agents/
USER 10001
ENV LOAMZ_AGENTS_LISTEN=0.0.0.0:8001 LOAMZ_AGENTS_CONSOLE_DIR=/usr/share/loamz-agents/console
EXPOSE 8001
HEALTHCHECK --interval=30s --timeout=3s --start-period=10s CMD curl -fsS http://127.0.0.1:8001/healthz || exit 1
ENTRYPOINT ["loamz-agents"]
CMD ["serve"]
