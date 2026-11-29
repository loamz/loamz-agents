"""What an agent step of a workflow does: one chat turn of the named agent, as the run's own authority (never more than the person or principal that started it)."""

from __future__ import annotations

import json
import re
from typing import TYPE_CHECKING, Any

import httpx

from loamz.engine.errors import InvalidRequestError
from loamz.runtime.auth.types import CredentialBroker
from loamz.runtime.kernel.caller import Caller
from loamz.runtime.kernel.runtime.context import RunContext
from loamz.runtime.kernel.types.auth import AsPrincipalToken, AsUser
from loamz.runtime.kernel.types.content import JsonObject, Role
from loamz.runtime.kernel.types.user import UserCtx

if TYPE_CHECKING:
    from loamz.server.agents.bootstrap.container import Container

STEP_TIMEOUT_S = 15 * 60


def step_executor(container: Container):  # noqa: ANN201
    """The `StepExecutor` the interpreter calls for `kind: agent` steps: `(ctx, agent id, prompt, context) -> {"text": ...}`."""

    async def run(
        ctx: RunContext, agent_id: str, prompt: str, context: dict[str, Any]
    ) -> dict[str, Any]:
        from loamz.server.agents.features.conversations.chat.model import ChatRequest
        from loamz.server.agents.features.conversations.chat.service import chat
        from loamz.server.agents.features.conversations.threads.service import (
            SCHEDULED_TAG,
            threads,
        )

        tenant, user = str(context.get("tenant", "")), str(context.get("user", ""))
        auth = getattr(ctx, "auth", None)
        if not tenant or not user or auth is None:
            raise InvalidRequestError(
                "This step has no one to act as: the run was started without an identity."
            )
        caller = Caller(tenant_id=tenant, user_id=user, auth=auth)
        container.require_model()
        made = await container.get(threads).create_for(
            tenant,
            user,
            name=f"Workflow step · {agent_id}"[:80],
            tags=(SCHEDULED_TAG,),
            agent_id=agent_id,
        )
        request = ChatRequest(thread_id=made.id, prompt=prompt, agent_id=agent_id)
        chat_service = container.get(chat)
        await chat_service.admit(caller, request)
        async for line in chat_service.chat(caller, request):
            if '"type": "run.failed"' in line:
                try:
                    why = json.loads(line.split("data: ", 1)[1]).get("error", "the run failed")
                except IndexError, ValueError:
                    why = "the run failed"
                raise RuntimeError(why)
        for node in reversed(await container.agent_store.threads.session_nodes(made.id)):
            if node.payload.role == Role.ASSISTANT and node.payload.text.strip():
                return {"text": node.payload.text.strip(), "thread_id": made.id}
        return {"text": "", "thread_id": made.id}

    return run


_WORKSPACE = re.compile(r"[0-9a-f-]{8,64}")
_PIPELINE = re.compile(r"[a-zA-Z0-9_-]{1,120}")


class DataPipelineExecutor:
    def __init__(
        self,
        url: str,
        audience: str,
        broker: CredentialBroker | None,
        transport: httpx.AsyncBaseTransport | None = None,
    ) -> None:
        self._url = url.rstrip("/")
        self._audience = audience
        self._broker = broker
        self._transport = transport

    async def _request(
        self,
        ctx: RunContext,
        pipeline: str,
        context: JsonObject,
        params: JsonObject | None = None,
    ) -> httpx.Response | None:
        workspace = str(context.get("workspace", ""))
        if (
            not self._url
            or not _WORKSPACE.fullmatch(workspace)
            or not _PIPELINE.fullmatch(pipeline)
        ):
            return None
        auth = ctx.auth
        if isinstance(auth, AsPrincipalToken) and auth.audience == self._audience:
            token = auth.token
        elif isinstance(auth, AsUser) and self._broker is not None:
            tenant, user = context.get("tenant"), context.get("user")
            if not isinstance(tenant, str) or not isinstance(user, str) or not tenant or not user:
                return None
            token = await self._broker.credential(
                UserCtx.of(user, tenant),
                auth,
                audience=self._audience,
                scopes=frozenset(),
                ttl_s=120,
            )
        else:
            return None
        url = f"{self._url}/api/v1/workspaces/{workspace}/pipelines/{pipeline}/runs"
        async with httpx.AsyncClient(
            transport=self._transport,
            follow_redirects=False,
            timeout=10,
            headers={"Authorization": f"Bearer {token}"},
        ) as client:
            return (
                await client.get(url, params={"limit": 100})
                if params is None
                else await client.post(url, json={"params": params})
            )

    async def start(
        self,
        ctx: RunContext,
        pipeline: str,
        params: JsonObject,
        context: JsonObject,
    ) -> JsonObject:
        try:
            reply = await self._request(ctx, pipeline, context, params)
        except httpx.HTTPError:
            return {"error": "Pipeline start could not be confirmed"}
        if reply is None or reply.status_code in (401, 403, 404):
            return {"error": "Pipeline not found"}
        try:
            body = reply.json()
        except ValueError:
            body = None
        if reply.status_code == 409 and isinstance(body, dict):
            detail = str(body.get("detail", ""))
            if detail.startswith("the pipeline is starting:") or detail == "starting":
                return {"state": "starting"}
        if reply.status_code == 202 and isinstance(body, dict) and isinstance(body.get("id"), str):
            return {"run_id": body["id"]}
        return {"error": "Pipeline start could not be confirmed"}

    async def poll(
        self,
        ctx: RunContext,
        pipeline: str,
        run_id: str,
        context: JsonObject,
    ) -> JsonObject:
        try:
            reply = await self._request(ctx, pipeline, context)
        except httpx.HTTPError:
            return {"state": "pending"}
        if reply is None or reply.status_code in (401, 403, 404):
            return {"error": "Pipeline not found"}
        if reply.status_code >= 500:
            return {"state": "pending"}
        if reply.status_code != 200:
            return {"error": "Pipeline status is unavailable"}
        try:
            body = reply.json()
        except ValueError:
            return {"error": "Pipeline status is unavailable"}
        rows = body.get("items") if isinstance(body, dict) else None
        if not isinstance(rows, list):
            return {"error": "Pipeline status is unavailable"}
        for row in rows:
            if isinstance(row, dict) and row.get("id") == run_id:
                return {
                    "run_id": run_id,
                    "state": row.get("state"),
                    "duration_ms": row.get("duration_ms"),
                }
        return {"state": "pending"}


def register_workflows(container: Container) -> None:
    """Teach the runtime how to build a workflow run and a step on any worker, so a run can be resumed anywhere."""
    from loamz.runtime.kernel.agents import STEP_TYPE, step_factory, workflow_factory
    from loamz.server.agents.features.automation.workflows.service import workflows

    container.runtime.set_authority_resolver(container.get(workflows).resolve_authority)
    data = container.settings.data
    pipeline = DataPipelineExecutor(data.url, data.audience, container.exchange_broker)
    container.runtime.register_factory(
        STEP_TYPE, step_factory(step_executor(container), pipeline), cache=False
    )
    container.runtime.register_factory("workflow", workflow_factory, cache=False)
