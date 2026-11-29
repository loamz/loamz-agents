from __future__ import annotations

import hashlib
import hmac
import json
import secrets
import time
from typing import Annotated

from loamz.engine.errors import InvalidRequestError, NotFoundError
from loamz.runtime.kernel.caller import Caller
from loamz.runtime.kernel.types.auth import AsPrincipalToken
from loamz.runtime.kernel.types.ids import new_id
from loamz.server.agents.bootstrap.container import Container
from loamz.server.agents.features.automation.automations.events import DataEvents
from loamz.server.agents.features.automation.automations.model import (
    AutomationIn,
    AutomationList,
    AutomationOut,
    AutomationPatch,
    FiringList,
    FiringOut,
)
from loamz.server.agents.features.automation.automations.store import Automation, AutomationsStore
from loamz.server.agents.features.automation.schedules.cron import next_run

PRINCIPAL_PREFIX = "lsp_"
MAX_AUTOMATIONS_PER_USER = 50


def _digest(secret: str) -> str:
    return hashlib.sha256(secret.encode()).hexdigest()


class AutomationsService:
    def __init__(self, container: Container) -> None:
        self._c = container
        self.store = AutomationsStore(container.database)
        self.events = DataEvents(container.settings.data.url)

    # ── the sealed principal ────────────────────────────────────────────────
    def _seal(self, tenant: str, automation_id: str, token: str) -> str:
        return self._c.sealer.seal(f"automation:{tenant}:{automation_id}", "principal", token)

    def principal(self, a: Automation) -> AsPrincipalToken:
        token = self._c.sealer.open(f"automation:{a.tenant_id}:{a.id}", "principal", a.sealed_token)
        return AsPrincipalToken(token, self._c.settings.data.audience)

    def acting_caller(self, a: Automation) -> Caller:
        """The identity of a background run: the owner for what is Agents' own (threads, limits), the Data principal for everything in Data."""
        return Caller(tenant_id=a.tenant_id, user_id=a.user_id, auth=self.principal(a))

    # ── views ───────────────────────────────────────────────────────────────
    @staticmethod
    def view(a: Automation, *, secret: str | None = None) -> AutomationOut:
        return AutomationOut(
            id=a.id, name=a.name, agent_id=a.agent_id, prompt=a.prompt, workflow_id=a.workflow_id, when=a.when, status=a.status,  # type: ignore[arg-type]
            max_runs_per_day=a.max_runs_per_day, failures=a.failures, last_error=a.last_error, thread_id=a.thread_id,
            next_run_at=a.next_run_at, last_fired_at=a.last_fired_at, created_at=a.created_at, webhook_secret=secret,
            webhook_path=f"/api/v1/automations/{a.id}/incoming" if a.when.get("kind") == "webhook" else None,
        )  # fmt: skip

    async def workspace_of(self, caller: Caller, agent_id: str, workflow_id: str) -> str:
        """The Data workspace the target acts in; 404 when the person does not own it."""
        if workflow_id:
            from loamz.server.agents.features.automation.workflows.service import workflows

            return (await self._c.get(workflows).get(caller, workflow_id)).data_workspace or ""
        return (await self.agent(caller, agent_id)).data_workspace or ""

    # ── use cases ───────────────────────────────────────────────────────────
    async def _owned(self, caller: Caller, automation_id: str) -> Automation:
        found = await self.store.get(caller.tenant_id, caller.user_id, automation_id)
        if found is None:
            raise NotFoundError("Automation not found")
        return found

    async def agent(self, caller: Caller, agent_id: str):  # noqa: ANN202
        from loamz.server.agents.features.directory.agents.service import agents

        return await self._c.get(agents).get_owned(caller, agent_id)

    async def list(self, caller: Caller) -> AutomationList:
        return AutomationList(
            items=[self.view(a) for a in await self.store.list(caller.tenant_id, caller.user_id)]
        )

    async def get(self, caller: Caller, automation_id: str) -> AutomationOut:
        return self.view(await self._owned(caller, automation_id))

    async def create(self, caller: Caller, body: AutomationIn) -> AutomationOut:
        if not body.principal_token.startswith(PRINCIPAL_PREFIX):
            raise InvalidRequestError(
                "The principal is a Loamz Data service principal token (it starts with lsp_)."
            )
        workspace = await self.workspace_of(caller, body.agent_id, body.workflow_id)
        if not workspace:
            raise InvalidRequestError(
                "Pick an agent or workflow that belongs to a Data workspace: an automation acts in that workspace."
            )
        if len(await self.store.list(caller.tenant_id, caller.user_id)) >= MAX_AUTOMATIONS_PER_USER:
            raise InvalidRequestError(f"At most {MAX_AUTOMATIONS_PER_USER} automations each.")
        now = time.time()
        when = body.when.model_dump()
        next_at: float | None = None
        cursor = ""
        secret: str | None = None
        webhook_sha = ""
        match when["kind"]:
            case "schedule":
                kind = "recurring" if when["cron"].strip() else "interval"
                next_at = next_run(
                    kind,
                    cron=when["cron"].strip(),
                    interval_seconds=when["interval_seconds"],
                    tz=when["timezone"],
                    after=now,
                )
            case "webhook":
                secret = secrets.token_hex(24)
                webhook_sha = _digest(secret)
            case "data_event":
                # Proves the principal and its workspace, and starts the feed from now (no backlog).
                cursor = await self.events.latest(workspace, body.principal_token)
        automation_id = secrets.token_hex(16)
        a = Automation(
            tenant_id=caller.tenant_id, id=automation_id, user_id=caller.user_id, name=body.name.strip(), agent_id=body.agent_id,
            prompt=body.prompt.strip(), when=when, status="active", max_runs_per_day=body.max_runs_per_day, failures=0, last_error="",
            sealed_token=self._seal(caller.tenant_id, automation_id, body.principal_token), webhook_sha=webhook_sha, cursor=cursor,
            thread_id=None, next_run_at=next_at, last_fired_at=None, created_at=now, updated_at=now, workflow_id=body.workflow_id,
        )  # fmt: skip
        await self.store.insert(a)
        return self.view(a, secret=secret)

    async def patch(
        self, caller: Caller, automation_id: str, body: AutomationPatch
    ) -> AutomationOut:
        a = await self._owned(caller, automation_id)
        changes: dict[str, object] = {}
        if body.name is not None:
            changes["name"] = body.name.strip()
        if body.prompt is not None and not a.workflow_id:
            changes["prompt"] = body.prompt.strip()
        if body.max_runs_per_day is not None:
            changes["max_runs_per_day"] = body.max_runs_per_day
        if body.principal_token is not None:
            if not body.principal_token.startswith(PRINCIPAL_PREFIX):
                raise InvalidRequestError(
                    "The principal is a Loamz Data service principal token (it starts with lsp_)."
                )
            changes["sealed_token"] = self._seal(a.tenant_id, a.id, body.principal_token)
        if body.status is not None:
            changes["status"] = body.status
            if body.status == "active":
                changes |= {"failures": 0, "last_error": ""}
                if a.when.get("kind") == "schedule":
                    w = a.when
                    kind = "recurring" if str(w.get("cron", "")).strip() else "interval"
                    changes["next_run_at"] = next_run(
                        kind, cron=str(w.get("cron", "")).strip(), interval_seconds=int(w.get("interval_seconds", 0)),  # type: ignore[call-overload]
                        tz=str(w.get("timezone", "UTC")), after=time.time(),
                    )  # fmt: skip
        if changes:
            await self.store.change(a.tenant_id, a.id, **changes)
        return self.view(await self._owned(caller, automation_id))

    async def delete(self, caller: Caller, automation_id: str) -> None:
        if not await self.store.delete(caller.tenant_id, caller.user_id, automation_id):
            raise NotFoundError("Automation not found")

    async def firings(self, caller: Caller, automation_id: str) -> FiringList:
        await self._owned(caller, automation_id)
        return FiringList(
            items=[
                FiringOut(**vars(f))
                for f in await self.store.firings(caller.tenant_id, automation_id)
            ]
        )

    async def run_now(self, caller: Caller, automation_id: str) -> FiringOut:
        from loamz.server.agents.features.automation.automations.runner import fire

        a = await self._owned(caller, automation_id)
        key = f"manual:{new_id()}"
        done = await fire(self._c, a, key=key, cause=f"{caller.user_id} ran it by hand", context="")
        if done is None:
            raise InvalidRequestError(
                "It did not start (paused, over its limit, or what it starts is gone)."
            )
        return done

    async def incoming(
        self, automation_id: str, secret: str, payload: object, idempotency_key: str
    ) -> dict[str, str]:
        """A webhook call. A wrong or missing secret, or no such automation, is the same answer: nothing there."""
        from loamz.server.agents.features.automation.automations.runner import fire

        a = await self.store.by_id_only(automation_id)
        if (
            a is None
            or a.when.get("kind") != "webhook"
            or not hmac.compare_digest(_digest(secret), a.webhook_sha)
        ):
            raise NotFoundError("Not found")
        body = json.dumps(payload, default=str)[:4000]
        key = idempotency_key.strip()[:200] or hashlib.sha256(body.encode()).hexdigest()
        done = await fire(self._c, a, key=f"webhook:{key}", cause="a webhook call", context=body)
        return {"status": "started" if done else "ignored"}

    async def erase(self, tenant_id: str, user_id: str | None = None) -> int:
        return await self.store.erase(tenant_id, user_id)


def automations(c: Container) -> AutomationsService:
    from loamz.server.agents.features.directory.agents.model import AgentProfile
    from loamz.server.agents.features.directory.agents.service import agent_hooks

    service = AutomationsService(c)

    async def gone(profile: AgentProfile) -> None:
        await service.store.erase(profile.tenant_id, profile.user_id, agent=profile.id)

    c.get(agent_hooks).deleted.append(gone)
    return service


AutomationsServiceDep = Annotated[AutomationsService, None]
