"""Loamz Data's event feed of a workspace, read as the automation's own service principal (so it sees only what that principal may see).

`GET {data}/api/v1/workspaces/{ws}/events?after=<id>&kinds=a,b&limit=50` answers `{"items": [{"id", "ts_ms", "kind", "subject": {"type", "id", "name"}, "detail"}],
"next": "<id>"}` in order, oldest first; `?latest=true` answers `{"items": [], "next": "<id>"}` for "from now on". The principal's own actions are not in its feed.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

import httpx

from loamz.engine.errors import InvalidRequestError, ServiceUnavailableError

_WORKSPACE = re.compile(r"^[0-9a-f-]{8,64}$")
MAX_BATCH = 50


@dataclass(frozen=True)
class DataEvent:
    id: str
    kind: str
    subject_type: str
    subject_name: str
    detail: str


class DataEvents:
    def __init__(self, base_url: str, transport: httpx.AsyncBaseTransport | None = None) -> None:
        self._base = base_url.rstrip("/")
        self._transport = transport

    def _url(self, workspace: str) -> str:
        if not self._base or not _WORKSPACE.fullmatch(workspace):
            raise InvalidRequestError(
                "This agent is not tied to a Data workspace, so it has no Data events."
            )
        return f"{self._base}/api/v1/workspaces/{workspace}/events"

    async def _get(self, workspace: str, token: str, params: dict[str, str]) -> dict[str, object]:
        async with httpx.AsyncClient(
            transport=self._transport, timeout=10.0, follow_redirects=False
        ) as client:
            try:
                reply = await client.get(
                    self._url(workspace),
                    params=params,
                    headers={"Authorization": f"Bearer {token}"},
                )
            except httpx.HTTPError:
                raise ServiceUnavailableError("Loamz Data did not answer") from None
        if reply.status_code == 404:
            raise InvalidRequestError(
                "Loamz Data does not know this workspace or this service principal"
            )
        if reply.status_code >= 400:
            raise ServiceUnavailableError("Loamz Data refused the request for events")
        body = reply.json()
        return body if isinstance(body, dict) else {}

    async def latest(self, workspace: str, token: str) -> str:
        """Where the feed is now: events from here on are new. Also proves the token and the workspace."""
        return str((await self._get(workspace, token, {"latest": "true"})).get("next", ""))

    async def after(
        self, workspace: str, token: str, cursor: str, kinds: list[str]
    ) -> tuple[list[DataEvent], str]:
        body = await self._get(
            workspace, token, {"after": cursor, "kinds": ",".join(kinds), "limit": str(MAX_BATCH)}
        )
        events: list[DataEvent] = []
        for item in body.get("items", []) if isinstance(body.get("items"), list) else []:
            if not isinstance(item, dict) or not isinstance(item.get("id"), str):
                continue
            subject = item.get("subject") if isinstance(item.get("subject"), dict) else {}
            events.append(
                DataEvent(
                    id=item["id"],
                    kind=str(item.get("kind", "")),
                    subject_type=str(subject.get("type", "")),
                    subject_name=str(subject.get("name", "")),
                    detail=str(item.get("detail", ""))[:1000],
                )
            )
        return events, str(body.get("next") or cursor)
