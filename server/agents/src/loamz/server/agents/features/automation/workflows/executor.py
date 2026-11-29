"""What an agent step of a workflow does: one chat turn of the named agent, as the run's own authority (never more than the person or principal that started it)."""

from __future__ import annotations

import json
from typing import TYPE_CHECKING, Any

from loamz.engine.errors import InvalidRequestError
from loamz.runtime.kernel.caller import Caller
from loamz.runtime.kernel.runtime.context import RunContext
from loamz.runtime.kernel.types.content import Role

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


def register_workflows(container: Container) -> None:
    """Teach the runtime how to build a workflow run and a step on any worker, so a run can be resumed anywhere."""
    from loamz.runtime.kernel.agents import STEP_TYPE, step_factory, workflow_factory

    container.runtime.register_factory(
        STEP_TYPE, step_factory(step_executor(container)), cache=False
    )
    container.runtime.register_factory("workflow", workflow_factory, cache=False)
