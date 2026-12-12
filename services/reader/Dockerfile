# syntax=docker/dockerfile:1.7
# loamz-reader: the document reader (PaddleOCR-VL and the built-in PDF/Office reading) over HTTP.
#
# Build from the repository root:
#   docker build -f services/reader/Dockerfile -t loamz-reader .
#
# Default image is the raw-text engine (no Paddle, no models): small and CPU-only. It reads text-layer PDFs and Office files
# itself, and scans and pictures with Tesseract (English). The PaddleOCR-VL engine is a separate, large build that is not made here.
FROM ghcr.io/astral-sh/uv:python3.13-bookworm-slim@sha256:531f855bda2c73cd6ef67d56b733b357cea384185b3022bd09f05e002cd144ca AS build
ENV UV_LINK_MODE=copy UV_COMPILE_BYTECODE=1 UV_PYTHON_DOWNLOADS=never
WORKDIR /app

COPY services/reader/pyproject.toml services/reader/uv.lock services/reader/README.md ./

# Resolve and install the locked dependencies (no Paddle extras: raw_text only).
RUN --mount=type=cache,target=/root/.cache/uv \
    uv sync --frozen --no-dev --no-install-project

COPY services/reader/src ./src
RUN --mount=type=cache,target=/root/.cache/uv \
    uv sync --frozen --no-dev --no-editable

# Tesseract reads the pages that are only pictures (scans). Built from its own release, pinned to the commit of the tag.
# The `sed` is for ARM: Debian's GCC 12 only takes the dot-product intrinsics in a function that names the architecture level too.
# The function still runs only on a CPU that has the instruction.
FROM python:3.13-slim-bookworm@sha256:f0fa218d5b06f9b9235024fa061cde2cb141f726de52134471053d2d9b5324a3 AS tesseract
ARG TESSERACT_VERSION=5.5.5
ARG TESSERACT_COMMIT=4292f6890aa86ef64eba32090358f40f69dd6d28
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates git cmake g++ make pkg-config libleptonica-dev \
    && git clone --depth 1 --branch "$TESSERACT_VERSION" https://github.com/tesseract-ocr/tesseract.git /src \
    && test "$(git -C /src rev-parse HEAD)" = "$TESSERACT_COMMIT" \
    && sed -i 's/target("+dotprod")/target("arch=armv8.2-a+dotprod")/' /src/src/arch/intsimdmatrixneon.cpp \
    && cmake -S /src -B /build -DCMAKE_BUILD_TYPE=Release -DBUILD_TRAINING_TOOLS=OFF -DDISABLE_CURL=ON -DDISABLE_ARCHIVE=ON \
        -DOPENMP_BUILD=OFF -DBUILD_SHARED_LIBS=OFF \
    && cmake --build /build -j "$(nproc)" \
    && cp /build/bin/tesseract /usr/local/bin/tesseract

FROM python:3.13-slim-bookworm@sha256:f0fa218d5b06f9b9235024fa061cde2cb141f726de52134471053d2d9b5324a3 AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends curl liblept5 tesseract-ocr-eng \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home reader

COPY --from=tesseract /usr/local/bin/tesseract /usr/local/bin/tesseract
# Licences: ours and Tesseract's here; each Python package keeps its own inside /app/.venv.
COPY LICENSE NOTICE /usr/share/doc/loamz-reader/
COPY --from=tesseract /src/LICENSE /usr/share/doc/tesseract/LICENSE
COPY --from=build --chown=reader:reader /app/.venv /app/.venv
# The output formats (`tsv`, which the reader asks for) are small files of the release, not part of the language package.
COPY --from=tesseract /src/tessdata/configs /usr/share/tesseract-ocr/5/tessdata/configs
ENV PATH="/app/.venv/bin:$PATH" \
    TESSDATA_PREFIX=/usr/share/tesseract-ocr/5/tessdata \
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
