# The Loamz Agents server (Rust): one binary on Debian, PostgreSQL only (no SQLite code in it).
# Build from the repository root:  docker build -f rs/Dockerfile -t loamz-agents:rs .
# Official images only (rust, debian).
FROM rust:1.95-slim-bookworm AS build
WORKDIR /src
# The server holds its API description to the committed one at compile time.
COPY specs/agents/next specs/agents/next
COPY rs rs
WORKDIR /src/rs
RUN cargo build --locked --release -p loamz-agents-server --no-default-features --features postgres

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --no-create-home loamz
COPY --from=build /src/rs/target/release/loamz-agents /usr/local/bin/loamz-agents
USER 10001
ENV LOAMZ_AGENTS_LISTEN=0.0.0.0:8001
EXPOSE 8001
HEALTHCHECK --interval=30s --timeout=3s --start-period=10s CMD curl -fsS http://127.0.0.1:8001/healthz || exit 1
ENTRYPOINT ["loamz-agents"]
CMD ["serve"]
