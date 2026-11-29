"""Workflows: a person's definitions (draft, published versions that never change), the runs they start, and the approvals people give.

A run is the durable interpreter (`kernel/agents/workflow.py`) on the runtime: it waits for a person for days at no cost, survives a restart and is
resumed by any worker. What this service adds is who: the run acts as the owner's own authority, or as the Data service principal sealed with the
workflow, and an approval can only be given by someone the definition names (anyone else gets 404, never 403).
"""

from __future__ import annotations

import hashlib
import secrets
import time
from typing import Any

from pydantic import ValidationError

from loamz.engine.errors import InvalidRequestError, NotFoundError
from loamz.runtime.kernel.agents.workflow_def import Workflow as Definition
from loamz.runtime.kernel.caller import Caller
from loamz.runtime.kernel.runtime import DataPayload, Message
from loamz.runtime.kernel.runtime.store import OpenApproval, RunRecord
from loamz.runtime.kernel.types.auth import AsPrincipalToken, AsUser, Auth
from loamz.runtime.kernel.types.identity import Actor
from loamz.runtime.kernel.types.run_status import RunId, RunStatus
from loamz.server.agents.bootstrap.container import Container
from loamz.server.agents.features.automation.workflows.model import (
    MAX_VERSIONS,
    MAX_WORKFLOWS_PER_USER,
    WorkflowApprovalList,
    WorkflowApprovalOut,
    WorkflowDecisionIn,
    WorkflowIn,
    WorkflowList,
    WorkflowOut,
    WorkflowPatch,
    WorkflowRunDetail,
    WorkflowRunIn,
    WorkflowRunList,
    WorkflowRunOut,
    WorkflowValidateOut,
    WorkflowVersionList,
    WorkflowVersionOut,
)
from loamz.server.agents.features.automation.workflows.store import Run, Workflow, WorkflowsStore

PRINCIPAL_PREFIX = "lsp_"
_FINAL = {
    RunStatus.COMPLETED: "succeeded",
    RunStatus.FAILED: "failed",
    RunStatus.CANCELLED: "cancelled",
}


def _fingerprint(sealed: str) -> str:
    """Pin the existing sealed value without copying it or storing the token."""
    return hashlib.sha256(sealed.encode()).hexdigest()


def _definition(raw: dict[str, Any]) -> Definition:
    try:
        return Definition.model_validate(raw)
    except ValidationError as exc:
        first = exc.errors()[0]
        where = ".".join(str(p) for p in first["loc"])
        raise InvalidRequestError(
            f"The definition is not valid: {first['msg']}" + (f" ({where})" if where else "")
        ) from None


def _approval_subjects(caller: Caller) -> tuple[str, ...]:
    """Approvers may be named by user or group, with an optional prefix."""
    return tuple(
        sorted(
            {
                f"user:{caller.user_id}",
                caller.user_id,
                *(f"group:{g}" for g in caller.groups),
                *caller.groups,
            }
        )
    )


class WorkflowsService:
    def __init__(self, container: Container) -> None:
        self._c = container
        self.store = WorkflowsStore(container.database)

    # ── who a run acts as ───────────────────────────────────────────────────
    def _seal(self, tenant: str, workflow_id: str, token: str) -> str:
        return self._c.sealer.seal(f"workflow:{tenant}:{workflow_id}", "principal", token)

    def _auth(self, w: Workflow, caller: Caller):  # noqa: ANN202
        if w.sealed_token:
            token = self._c.sealer.open(
                f"workflow:{w.tenant_id}:{w.id}", "principal", w.sealed_token
            )
            return AsPrincipalToken(token, self._c.settings.data.audience)
        return caller.auth or (AsUser(caller.token) if caller.token else None)

    async def resolve_authority(self, root: RunRecord) -> Auth | None:
        recipe = root.recipe or {}
        workflow_id = recipe.get("workflow")
        if root.agent.type != "workflow" or not isinstance(workflow_id, str):
            return None
        workflow = await self.store.by_id(root.tenant, workflow_id)
        if workflow is None:
            return None
        reference = recipe.get("authority")
        if reference == "workflow":
            sealed = workflow.sealed_token
            key = f"workflow:{root.tenant}:{workflow.id}"
        elif reference == "automation" and isinstance(recipe.get("automation"), str):
            from loamz.server.agents.features.automation.automations.service import automations

            automation = await self._c.get(automations).store.by_id(
                root.tenant, recipe["automation"]
            )
            if (
                automation is None
                or automation.workflow_id != workflow.id
                or automation.user_id != workflow.user_id
            ):
                return None
            sealed = automation.sealed_token
            key = f"automation:{root.tenant}:{automation.id}"
        else:
            return None
        if not sealed or _fingerprint(sealed) != recipe.get("authority_version"):
            return None
        return AsPrincipalToken(
            self._c.sealer.open(key, "principal", sealed), self._c.settings.data.audience
        )

    async def _attach_owner(self, caller: Caller, run: Run, workflow: Workflow) -> bool:
        if caller.kind != "user":
            return False
        rid = RunId(run.run_id)
        runtime = self._c.runtime
        record = await runtime.store.get_run(rid)
        if record is None or record.tenant != caller.tenant_id or record.status in _FINAL:
            return False
        if (record.recipe or {}).get("authority") != "person":
            return False
        if caller.user_id not in (workflow.user_id, run.started_by):
            return False
        auth = (
            caller.auth
            if isinstance(caller.auth, AsUser)
            else AsUser(caller.token)
            if caller.token
            else None
        )
        if auth is None:
            return False
        runtime.attach_authority(rid, auth)
        return True

    async def resume(self, caller: Caller, run_id: str) -> None:
        run, workflow = await self._run_of(caller, run_id)
        if not await self._attach_owner(caller, run, workflow):
            raise NotFoundError("Run not found")
        await self._c.runtime.store.wake_authority(caller.tenant_id, RunId(run_id))

    # ── views ───────────────────────────────────────────────────────────────
    @staticmethod
    def view(w: Workflow) -> WorkflowOut:
        return WorkflowOut(
            id=w.id, name=w.name, data_workspace=w.data_workspace, status=w.status, published_version=w.published_version,
            has_principal=bool(w.sealed_token), draft=w.draft, created_at=w.created_at, updated_at=w.updated_at,
        )  # fmt: skip

    async def _owned(self, caller: Caller, workflow_id: str) -> Workflow:
        found = await self.store.get(caller.tenant_id, caller.user_id, workflow_id)
        if found is None:
            raise NotFoundError("Workflow not found")
        return found

    async def _problems(self, caller: Caller, raw: dict[str, Any]) -> list[str]:
        """What is wrong with a definition, for the person to fix: it does not parse, or an agent step names an agent they do not have."""
        try:
            definition = _definition(raw)
        except InvalidRequestError as exc:
            return [str(exc)]
        from loamz.server.agents.features.directory.agents.service import agents

        errors: list[str] = []
        for step in definition.steps:
            if step.kind == "agent":
                try:
                    await self._c.get(agents).get_owned(caller, step.agent)
                except NotFoundError:
                    errors.append(f"step {step.id}: you have no agent {step.agent!r}")
        return errors

    # ── definitions ─────────────────────────────────────────────────────────
    async def list(self, caller: Caller) -> WorkflowList:
        return WorkflowList(
            items=[self.view(w) for w in await self.store.list(caller.tenant_id, caller.user_id)]
        )

    async def get(self, caller: Caller, workflow_id: str) -> WorkflowOut:
        return self.view(await self._owned(caller, workflow_id))

    async def create(self, caller: Caller, body: WorkflowIn) -> WorkflowOut:
        if body.principal_token is not None and not body.principal_token.startswith(
            PRINCIPAL_PREFIX
        ):
            raise InvalidRequestError(
                "The principal is a Loamz Data service principal token (it starts with lsp_)."
            )
        _definition(body.definition)
        if len(await self.store.list(caller.tenant_id, caller.user_id)) >= MAX_WORKFLOWS_PER_USER:
            raise InvalidRequestError(f"At most {MAX_WORKFLOWS_PER_USER} workflows each.")
        now, workflow_id = time.time(), secrets.token_hex(16)
        w = Workflow(
            tenant_id=caller.tenant_id, id=workflow_id, user_id=caller.user_id, name=body.name.strip(), data_workspace=body.data_workspace,
            status="draft", draft=body.definition, published_version=0,
            sealed_token=self._seal(caller.tenant_id, workflow_id, body.principal_token) if body.principal_token else "",
            created_at=now, updated_at=now,
        )  # fmt: skip
        await self.store.insert(w)
        return self.view(w)

    async def patch(self, caller: Caller, workflow_id: str, body: WorkflowPatch) -> WorkflowOut:
        w = await self._owned(caller, workflow_id)
        changes: dict[str, Any] = {}
        if body.name is not None:
            changes["name"] = body.name.strip()
        if body.status is not None:
            if body.status == "published" and w.published_version == 0:
                raise InvalidRequestError("Publish it first: nothing has been published.")
            if body.status == "draft" and w.published_version > 0:
                raise InvalidRequestError(
                    "A published workflow does not go back to draft: edit the draft and publish again."
                )
            changes["status"] = body.status
        if body.principal_token is not None:
            if not body.principal_token.startswith(PRINCIPAL_PREFIX):
                raise InvalidRequestError(
                    "The principal is a Loamz Data service principal token (it starts with lsp_)."
                )
            changes["sealed_token"] = self._seal(
                caller.tenant_id, workflow_id, body.principal_token
            )
        if changes:
            await self.store.change(caller.tenant_id, workflow_id, **changes)
        return self.view(await self._owned(caller, workflow_id))

    async def delete(self, caller: Caller, workflow_id: str) -> None:
        await self._owned(caller, workflow_id)
        for run in await self.store.runs(caller.tenant_id, workflow_id):
            await self._c.runtime.cancel(run.run_id, reason="the workflow was deleted")
        from loamz.server.agents.features.automation.automations.service import automations

        await self._c.get(automations).store.delete_for_workflow(caller.tenant_id, workflow_id)
        await self.store.delete(caller.tenant_id, caller.user_id, workflow_id)

    async def put_draft(
        self, caller: Caller, workflow_id: str, definition: dict[str, Any]
    ) -> WorkflowOut:
        await self._owned(caller, workflow_id)
        _definition(definition)
        await self.store.change(caller.tenant_id, workflow_id, draft_json=definition)
        return self.view(await self._owned(caller, workflow_id))

    async def validate(self, caller: Caller, workflow_id: str) -> WorkflowValidateOut:
        w = await self._owned(caller, workflow_id)
        errors = await self._problems(caller, w.draft)
        return WorkflowValidateOut(valid=not errors, errors=errors)

    async def publish(self, caller: Caller, workflow_id: str) -> WorkflowOut:
        """Freezes the draft as the next version; runs started after this use it, runs already going keep the version they began with."""
        w = await self._owned(caller, workflow_id)
        if w.published_version >= MAX_VERSIONS:
            raise InvalidRequestError(f"At most {MAX_VERSIONS} versions.")
        errors = await self._problems(caller, w.draft)
        if errors:
            raise InvalidRequestError("; ".join(errors))
        version = w.published_version + 1
        await self.store.add_version(
            caller.tenant_id, workflow_id, version, w.draft, caller.user_id
        )
        await self.store.change(
            caller.tenant_id, workflow_id, published_version=version, status="published"
        )
        return self.view(await self._owned(caller, workflow_id))

    async def versions(self, caller: Caller, workflow_id: str) -> WorkflowVersionList:
        await self._owned(caller, workflow_id)
        return WorkflowVersionList(
            items=[
                WorkflowVersionOut(version=v, definition=d, published_by=by, published_at=at)
                for v, d, by, at in await self.store.versions(caller.tenant_id, workflow_id)
            ]
        )

    # ── runs ────────────────────────────────────────────────────────────────
    async def start(
        self,
        caller: Caller,
        workflow_id: str,
        body: WorkflowRunIn,
        *,
        cause: str = "manual",
        automation_id: str | None = None,
    ) -> WorkflowRunOut:
        w = await self._owned(caller, workflow_id)
        if w.status in ("paused", "retired"):
            raise InvalidRequestError(f"It is {w.status}.")
        if body.draft:
            raw, version = w.draft, 0
        else:
            version = body.version or w.published_version
            found = (
                await self.store.version(caller.tenant_id, workflow_id, version)
                if version
                else None
            )
            if found is None:
                raise NotFoundError("That version is not published")
            raw = found[0]
        definition = _definition(raw)
        if any(step.kind == "pipeline" for step in definition.steps) and not w.data_workspace:
            raise InvalidRequestError("Pipeline steps need a Data workspace.")
        auth = self._auth(w, caller)
        if auth is None:
            raise InvalidRequestError(
                "There is no one to run as: sign in, or give the workflow a service principal."
            )
        recipe = {"workflow": w.id, "authority": "person"}
        if w.sealed_token:
            recipe.update(authority="workflow", authority_version=_fingerprint(w.sealed_token))
        elif automation_id is not None:
            from loamz.server.agents.features.automation.automations.service import automations

            automation = await self._c.get(automations).store.by_id(caller.tenant_id, automation_id)
            if (
                automation is None
                or automation.workflow_id != w.id
                or automation.user_id != w.user_id
            ):
                raise NotFoundError("Automation not found")
            auth = self._c.get(automations).principal(automation)
            recipe.update(
                authority="automation",
                automation=automation.id,
                authority_version=_fingerprint(automation.sealed_token),
            )
        elif caller.kind != "user" or not isinstance(auth, AsUser):
            raise InvalidRequestError("The run needs a person or a configured service principal.")
        if any(step.kind == "agent" for step in definition.steps):
            self._c.require_model()  # only an agent step needs a model
        actor = Actor(
            type="workflow", key=secrets.token_hex(16)
        )  # an address is a mailbox: one per run
        message = Message(
            target=actor,
            sender=Actor.user(),
            payload=DataPayload(
                data={
                    "definition": raw,
                    "params": definition.with_params(body.params),
                    "context": {
                        "workflow_id": w.id,
                        "tenant": w.tenant_id,
                        "user": w.user_id,
                        "workspace": w.data_workspace or "",
                        "require_authority": True,
                    },
                }
            ),
        )
        run_id = await self._c.runtime.submit(
            actor, message, tenant=caller.tenant_id, auth=auth, recipe=recipe
        )
        now = time.time()
        await self.store.add_run(
            caller.tenant_id, Run(str(run_id), w.id, version, caller.user_id, cause, now)
        )
        return WorkflowRunOut(
            run_id=str(run_id),
            workflow_id=w.id,
            version=version,
            status="running",
            cause=cause,
            started_at=now,
        )

    async def _status(self, run_id: str) -> str:
        record = await self._c.runtime.store.get_run(RunId(run_id))
        if record is None:
            return "unknown"
        if record.status == RunStatus.COMPLETED:
            # The interpreter ran to its end; whether the workflow did what it should is what it wrote as its result.
            result = (await self._journal(run_id))[1]
            return "failed" if result and result.get("status") == "failed" else "succeeded"
        if record.status in _FINAL:
            return _FINAL[record.status]
        if await self._c.runtime.store.authority_waiting(record.tenant, RunId(run_id)):
            return "needs_owner"
        # Suspended is also how a run sits while an agent works or a timer runs: only an open approval needs a person.
        if record.status == RunStatus.SUSPENDED and await self._c.runtime.store.has_open_approval(
            RunId(run_id)
        ):
            return "waiting"
        return "running"

    async def runs(self, caller: Caller, workflow_id: str) -> WorkflowRunList:
        w = await self._owned(caller, workflow_id)
        return WorkflowRunList(
            items=[
                WorkflowRunOut(
                    run_id=r.run_id,
                    workflow_id=w.id,
                    version=r.version,
                    status=await self._status(r.run_id),
                    cause=r.cause,
                    started_at=r.started_at,
                )
                for r in await self.store.runs(caller.tenant_id, w.id)
            ]
        )

    async def _run_of(self, caller: Caller, run_id: str) -> tuple[Run, Workflow]:
        """A run the caller started or owns; any other answer is the same 404."""
        run = await self.store.run(caller.tenant_id, run_id)
        w = await self.store.by_id(caller.tenant_id, run.workflow_id) if run else None
        if run is None or w is None or caller.user_id not in (w.user_id, run.started_by):
            raise NotFoundError("Run not found")
        return run, w

    async def _journal(
        self, run_id: str
    ) -> tuple[dict[str, dict[str, Any]], dict[str, Any] | None]:
        """Read step outcomes and the final result for one run detail."""
        steps: dict[str, dict[str, Any]] = {}
        result: dict[str, Any] | None = None
        for entry in await self._c.runtime.store.read_events(
            RunId(run_id), from_seq=0, durable_only=True
        ):
            payload = entry.payload or {}
            match str(entry.kind):
                case "workflow.step.finished":
                    steps[str(payload.get("step"))] = {
                        k: v for k, v in payload.items() if k != "step"
                    }
                case "workflow.result":
                    result = dict(payload)
        return steps, result

    def _approval(self, w: Workflow, run: Run, pending: OpenApproval) -> WorkflowApprovalOut:
        return WorkflowApprovalOut(
            run_id=run.run_id,
            workflow_id=w.id,
            workflow_name=w.name,
            step=pending.step,
            approvers=list(pending.approvers),
            requested_at=pending.at,
        )

    async def run_detail(self, caller: Caller, run_id: str) -> WorkflowRunDetail:
        run, w = await self._run_of(caller, run_id)
        steps, result = await self._journal(run_id)
        pending = await self._c.runtime.store.open_approvals(caller.tenant_id, run_id=RunId(run_id))
        return WorkflowRunDetail(
            run_id=run.run_id, workflow_id=w.id, version=run.version, status=await self._status(run_id), cause=run.cause, started_at=run.started_at,
            steps=steps, pending=[self._approval(w, run, p) for p in pending], result=result,
        )  # fmt: skip

    async def cancel(self, caller: Caller, run_id: str) -> None:
        await self._run_of(caller, run_id)
        await self._c.runtime.cancel(run_id, reason="cancelled by the owner")

    # ── approvals ───────────────────────────────────────────────────────────
    async def approvals(self, caller: Caller) -> WorkflowApprovalList:
        """What waits for this person: every run of this tenant that asked an approver the caller is, and has no answer yet."""
        out: list[WorkflowApprovalOut] = []
        for pending in await self._c.runtime.store.open_approvals(
            caller.tenant_id, subjects=_approval_subjects(caller)
        ):
            run = await self.store.run(caller.tenant_id, str(pending.run_id))
            w = await self.store.by_id(caller.tenant_id, run.workflow_id) if run else None
            if run and w:
                out.append(self._approval(w, run, pending))
        return WorkflowApprovalList(items=sorted(out, key=lambda a: a.requested_at))

    async def decide(
        self, caller: Caller, run_id: str, step: str, body: WorkflowDecisionIn
    ) -> None:
        """Answer an approval. Someone the definition does not name, or an approval that is not waiting, is 404: they are told nothing."""
        run = await self.store.run(caller.tenant_id, run_id)
        w = await self.store.by_id(caller.tenant_id, run.workflow_id) if run else None
        if run is None or w is None:
            raise NotFoundError("Approval not found")
        attached = await self._attach_owner(caller, run, w)
        if not await self._c.runtime.store.decide_approval(
            caller.tenant_id,
            RunId(run_id),
            step,
            _approval_subjects(caller),
            {
                "approved": body.approved,
                "by": f"user:{caller.user_id}",
                "comment": body.comment,
            },
        ):
            raise NotFoundError("Approval not found")
        if attached:
            await self._c.runtime.store.wake_authority(caller.tenant_id, RunId(run_id))

    # ── erase ───────────────────────────────────────────────────────────────
    async def erase(self, tenant_id: str, user_id: str | None = None) -> int:
        if user_id is not None:
            runtime = self._c.runtime
            for rid in await self.store.owned_run_ids(tenant_id, user_id):
                await runtime.cancel(rid, reason="the workflow owner was erased")
                await runtime.store.erase(tenant=tenant_id, tree_id=RunId(rid))
            await runtime.store.erase_approval_subject(tenant_id, user_id)
        return await self.store.erase(tenant_id, user_id)


def workflows(c: Container) -> WorkflowsService:
    return WorkflowsService(c)
