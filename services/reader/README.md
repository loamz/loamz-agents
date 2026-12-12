# loamz-reader

The document reader of Loamz: reads an upload (PDF, Office, OpenDocument, HTML, text, images) into an `ExtractionResult`
(`loamz.server.reader.documents`) over HTTP: `POST /v1/extract`, `POST /v1/render` (one PDF page as a PNG, for a model to
look at) and `GET /v1/health`. The default image reads scans and pictures with **Tesseract** (English). The optional engine for
complex pages is
**PaddleOCR-VL-1.6** (official GGUF from `PaddlePaddle/PaddleOCR-VL-1.6-GGUF`, served by llama.cpp's `llama-server`) with Paddle's
layout models; PDFs with a text layer and Office files are read by the built-in reader without it. Paddle publishes no Rust way to run
the pipeline, so this stays a Python service.

There is no pre-parse malware scan (the one there was, `doc-firewall`, did not meet the dependency rule). Parsing is contained by
isolated worker processes with memory and time limits; run the service without outbound network once its models are downloaded.

It runs on Python 3.13 (PaddlePaddle publishes no 3.14 wheel yet), so it is outside the uv workspace with its own lock:

```bash
cd services/reader
uv sync --extra test            # add --extra paddle (CPU) or --extra paddle-gpu for the OCR engines
uv run pytest -n 4
uv run uvicorn loamz.server.reader.app:app --port 8080
```

Configuration is `LOAMZ_READER_*` (`config.py`). The agents server reaches it through
`LOAMZ_AGENTS_READER_URL`.
