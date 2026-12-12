"""REST endpoints for the document reader.

All endpoints are prefixed with ``/v1/``.
Authentication is via ``Bearer <token>`` header (optional, configurable).
"""

from __future__ import annotations

import base64
import hmac
import logging
import time
from typing import Annotated

from fastapi import APIRouter, Depends, Header, HTTPException, Request, Response

from loamz.server.reader.documents import ExtractionResult

from . import dispatch
from .engines.base import ExtractionEngine
from .schemas import ExtractRequest, HealthResponse, RenderRequest

logger = logging.getLogger(__name__)

router = APIRouter(prefix="/v1", tags=["reader"])


async def _verify_token(
    request: Request,
    authorization: str | None = Header(default=None),
) -> None:
    """Validate Bearer token if LOAMZ_READER_AUTH_TOKEN is configured."""
    token = request.app.state.config.auth_token
    if not token:
        return
    if not authorization or not authorization.startswith("Bearer "):
        raise HTTPException(401, "Missing or invalid Authorization header")
    if not hmac.compare_digest(authorization.removeprefix("Bearer ").encode(), token.encode()):
        raise HTTPException(403, "Invalid token")


Authed = Annotated[None, Depends(_verify_token)]


def _json(result: ExtractionResult) -> Response:
    return Response(result.model_dump_json(), media_type="application/json")


def _content(encoded: str, request: Request) -> bytes:
    try:
        data = base64.b64decode(encoded, validate=True)
    except Exception as exc:
        raise HTTPException(400, f"Invalid base64 content: {exc}") from exc
    limit = request.app.state.config.max_upload_bytes
    if len(data) > limit:
        raise HTTPException(413, f"File exceeds maximum size of {limit} bytes")
    return data


@router.post("/render")
async def render(body: RenderRequest, request: Request, _: Authed) -> Response:
    """A page of a PDF as a PNG. A page that cannot be drawn is a ``422`` that says why."""
    data = _content(body.content_base64, request)
    try:
        png = await request.app.state.native.reader.render_page(data, body.page)
    except ValueError as exc:
        raise HTTPException(422, str(exc)) from exc
    return Response(png, media_type="image/png")


@router.post("/extract")
async def extract(body: ExtractRequest, request: Request, _: Authed) -> Response:
    """Read a document: ``ExtractionResult`` as JSON. An answer is final — a document nothing can read is a ``200``
    with ``success=false`` and the reason; only a malformed request (bad base64, too large) is an HTTP error."""
    data = _content(body.content_base64, request)

    state = request.app.state
    result = await dispatch.read(
        state.native,
        state.engine,
        data,
        body.filename,
        body.content_type,
        body.strategy,
    )
    return _json(result)


@router.get("/health", response_model=HealthResponse)
async def health(request: Request) -> HealthResponse:
    cfg = request.app.state.config
    engine: ExtractionEngine = request.app.state.engine
    resolved = request.app.state.resolved
    return HealthResponse(
        status="ok",
        pod_name=cfg.pod_name,
        uptime_seconds=time.monotonic() - request.app.state.start_time,
        engine=engine.name,
        requested_mode=cfg.mode,
        resolved_mode=resolved.mode,
        degraded_from=resolved.degraded_from,
        worker_count=resolved.worker_count,
    )
