# syntax=docker/dockerfile:1.7
# The code interpreter service with everything it runs: gVisor's runsc (the official release, pinned by checksum) and the Python
# root filesystem the guests see. Build from the repository root:  docker build -f rs/crates/sandbox/Dockerfile -t loamz-sandbox .
# It has to run privileged (it makes namespaces, mounts and cgroups); see deploy/compose/standalone/README.md.
FROM rust:1.95-slim-bookworm@sha256:d7482085ff5b415f84dba5647ae71606650bdef00db7aeb69f4b3d170c3e4082 AS build
WORKDIR /src
COPY specs/sandbox specs/sandbox
COPY rs rs
WORKDIR /src/rs
RUN cargo build --locked --release -p loamz-sandbox

# The same steps as rootfs/Dockerfile: the guests' Python, with packages checked against their hashes.
FROM python:3.12-slim@sha256:5b5fe805d367f8f5a359ded6ab2652b7f9a206453ee6ee789c0045ba6ec15016 AS rootfs
RUN --mount=from=ghcr.io/astral-sh/uv:0.10.11,source=/uv,target=/usr/local/bin/uv \
    --mount=type=bind,source=rs/crates/sandbox/rootfs/requirements.txt,target=/tmp/requirements.txt \
    uv pip install --system --no-cache --only-binary=:all: --require-hashes -r /tmp/requirements.txt \
    && mkdir -p /workspace /inputs

FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && mkdir -p -m 0700 /var/lib/loamz-sandbox
ARG GVISOR=20260126.0
ARG RUNSC_SHA512=cce974fa832c50d26c6ccc08ce50b4972921cd0818ebe8007587211d360cbc828ceea4ec8296703200afa208b679437d24f27a6dca31887b3c0fc6ee8be5eb05
RUN curl -fsSL -o /usr/local/bin/runsc "https://storage.googleapis.com/gvisor/releases/release/${GVISOR}/x86_64/runsc" \
    && echo "${RUNSC_SHA512}  /usr/local/bin/runsc" | sha512sum -c - \
    && chmod 0755 /usr/local/bin/runsc
COPY --from=build /src/rs/target/release/loamz-sandbox /usr/local/bin/loamz-sandbox
COPY --from=rootfs / /rootfs
COPY rs/crates/sandbox/entrypoint.sh /usr/local/bin/entrypoint.sh
ENV LOAMZ_RUNSC=/usr/local/bin/runsc LOAMZ_ROOTFS=/rootfs LOAMZ_SANDBOX_STATE=/var/lib/loamz-sandbox/state \
    LOAMZ_SANDBOX_LISTEN=0.0.0.0:8091
EXPOSE 8091
ENTRYPOINT ["/bin/sh", "/usr/local/bin/entrypoint.sh"]
