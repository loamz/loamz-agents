"""Read PDFs, Office files, HTML and text in a bounded local worker."""

from __future__ import annotations

import asyncio
import json
import time
from collections.abc import Sequence

from loamz.server.reader.documents.protocols import Ocr
from loamz.server.reader.documents.reading.engine import read_document
from loamz.server.reader.documents.reading.ocr import resolve_ocr
from loamz.server.reader.documents.reading.pool import WorkerFailure, get_pool
from loamz.server.reader.documents.types import ExtractionResult, ReadLimits, Strategy

_STRATEGIES = ("fast", "auto", "hi_res", "ocr_only")


class Reader:
    def __init__(
        self,
        *,
        ocr: str | Ocr | None = "auto",
        languages: Sequence[str] = ("eng",),
        limits: ReadLimits | None = None,
        isolate: bool = True,
        workers: int | None = None,
    ) -> None:
        """Use an isolated worker by default. A custom OCR object runs in-process."""
        if isolate and ocr is not None and not isinstance(ocr, str):
            raise ValueError(
                "a custom Ocr instance runs in this process: pass isolate=False, or name an engine ('tesseract', 'rapidocr')"
            )
        self.limits = limits or ReadLimits()
        self.languages = tuple(languages)
        self._ocr_spec = ocr
        self._isolate = isolate
        self._workers = workers
        self._ocr_obj: Ocr | None = None
        self._ocr_resolved = False

    async def read(
        self,
        data: bytes,
        filename: str = "",
        *,
        content_type: str | None = None,
        strategy: Strategy = "auto",
    ) -> ExtractionResult:
        """Read ``data``. Never raises for a document it cannot read: the result says why (``success=False``, ``error``)."""
        if strategy not in _STRATEGIES:
            raise ValueError(f"strategy must be one of {_STRATEGIES}, got {strategy!r}")
        return await self._read_here(data, filename, content_type, strategy)

    async def render_page(self, data: bytes, page: int) -> bytes:
        """Page ``page`` (from 1) of a PDF as a PNG, drawn in an isolated process. ``ValueError`` says why not."""
        header = {"op": "render", "page": page, "limits": self.limits.model_dump()}
        try:
            payload = await asyncio.to_thread(
                get_pool(self._workers).run, header, data, timeout_s=self.limits.timeout_s
            )
        except WorkerFailure as exc:
            raise ValueError(str(exc)) from exc
        if payload.startswith(b"{"):
            raise ValueError(json.loads(payload)["error"])
        return payload

    def _timeout_for(self, data: bytes) -> float:
        limits = self.limits
        pages = min(limits.max_pages, max(1, len(data) // 50_000))
        return min(limits.max_timeout_s, limits.timeout_s + limits.per_page_s * pages)

    async def _read_here(
        self, data: bytes, filename: str, content_type: str | None, strategy: str
    ) -> ExtractionResult:
        degraded = None
        if strategy == "hi_res":
            strategy, degraded = "auto", "hi_res"
        timeout_s = self._timeout_for(data)
        if self._isolate:
            header = {
                "filename": filename,
                "content_type": content_type,
                "strategy": strategy,
                "limits": self.limits.model_dump(),
                "ocr": "none" if self._ocr_spec is None else self._ocr_spec,
                "languages": list(self.languages),
                "timeout_s": timeout_s,
            }
            try:
                payload = await asyncio.to_thread(
                    get_pool(self._workers).run, header, data, timeout_s=timeout_s
                )
                result = ExtractionResult.model_validate_json(payload)
            except WorkerFailure as exc:
                result = ExtractionResult(success=False, error=str(exc), engine="native")
            except (ValueError, json.JSONDecodeError) as exc:
                result = ExtractionResult(
                    success=False,
                    error=f"the reader process answered with something unreadable: {exc}",
                    engine="native",
                )
        else:
            if not self._ocr_resolved:
                self._ocr_obj = resolve_ocr(self._ocr_spec)  # type: ignore[arg-type]
                self._ocr_resolved = True
            result = await asyncio.to_thread(
                read_document,
                data,
                filename,
                content_type,
                strategy=strategy,
                limits=self.limits,
                ocr=self._ocr_obj,
                languages=self.languages,
                deadline=time.monotonic() + timeout_s,
            )
        if degraded:
            result = result.model_copy(
                update={
                    "degraded_from": degraded,
                    "warnings": [
                        *result.warnings,
                        "hi_res needs a layout model, which only a document server has: read with strategy 'auto'",
                    ],
                }
            )
        return result
