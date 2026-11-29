"""Interface for a local OCR engine."""

from __future__ import annotations

from collections.abc import Sequence
from typing import Protocol, runtime_checkable

from loamz.server.reader.documents.types import OcrResult


@runtime_checkable
class Ocr(Protocol):
    """Contract for an OCR engine: one page image in, its text out.

    ``recognize`` is synchronous (it runs in a worker, off the event loop) and must not raise on an unreadable image — return an
    empty result. Instances are rebuilt in the worker from their constructor arguments, so they must be cheap to construct.
    """

    name: str

    def recognize(self, png: bytes, *, languages: Sequence[str] = ("eng",)) -> OcrResult: ...
