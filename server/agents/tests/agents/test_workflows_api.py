"""Workflows over HTTP: a draft becomes versions that never change, a run is durable and acts for its owner, an approval can only be given by someone
the definition names (everyone else gets 404), and a stranger sees nothing."""

import asyncio

import httpx
import pytest

from loamz.runtime.kernel.caller import Caller
from loamz.server.agents.bootstrap import Container, Settings
from loamz.server.agents.bootstrap.http import caller as caller_dependency
from loamz.server.agents.http import create_app

ALICE = Caller(tenant_id="acme", user_id="alice", token="alice-token")
BOB = Caller(tenant_id="acme", user_id="bob", token="bob-token")
CAROL = Caller(tenant_id="acme", user_id="carol", token="carol-token")
OTHER_TENANT = Caller(tenant_id="elsewhere", user_id="alice", token="x-token")


@pytest.fixture
def app(tmp_path):
    container = Container(Settings(database={"path": str(tmp_path / "agents.db")}))
    application = create_app(container, roles={"all"})
    application.dependency_overrides[caller_dependency] = lambda: ALICE
    return application


def as_(application, who: Caller) -> None:
    application.dependency_overrides[caller_dependency] = lambda: who


async def until(probe, what: str, seconds: float = 30.0):
    end = asyncio.get_event_loop().time() + seconds
    while asyncio.get_event_loop().time() < end:
        value = await probe()
        if value:
            return value
        await asyncio.sleep(0.1)
    raise AssertionError(f"timed out waiting for {what}")


TWO_SETS = {
    "name": "two sets",
    "params": {"n": 2},
    "steps": [
        {"id": "a", "kind": "set", "value": {"ref": "params.n"}},
        {"id": "b", "kind": "set", "needs": ["a"], "value": {"ref": "steps.a.result"}},
    ],
}
ASK_BOB = {
    "name": "ask bob",
    "steps": [
        {"id": "ask", "kind": "approval", "approvers": ["user:bob"]},
        {"id": "go", "kind": "set", "needs": ["ask"], "value": 1},
    ],
}


async def test_a_draft_becomes_versions_that_never_change_and_a_run_ends(app):
    async with app.router.lifespan_context(app):
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as c:
            made = await c.post("/api/v1/workflows", json={"name": "Two", "definition": TWO_SETS})
            assert made.status_code == 201, made.text
            wid = made.json()["id"]
            assert made.json()["status"] == "draft" and made.json()["published_version"] == 0
            # Not published: no run; a definition that is not one is refused at once.
            assert (await c.post(f"/api/v1/workflows/{wid}/runs", json={})).status_code == 404
            bad = await c.post(
                "/api/v1/workflows",
                json={
                    "name": "bad",
                    "definition": {
                        "steps": [{"id": "x", "kind": "set"}, {"id": "x", "kind": "set"}]
                    },
                },
            )
            assert bad.status_code == 400, bad.text
            v1 = await c.post(f"/api/v1/workflows/{wid}/publish")
            assert (
                v1.status_code == 200
                and v1.json()["published_version"] == 1
                and v1.json()["status"] == "published"
            )
            changed = {**TWO_SETS, "params": {"n": 50}}
            assert (
                await c.put(f"/api/v1/workflows/{wid}/draft", json={"definition": changed})
            ).status_code == 200
            assert (await c.post(f"/api/v1/workflows/{wid}/publish")).json()[
                "published_version"
            ] == 2
            versions = (await c.get(f"/api/v1/workflows/{wid}/versions")).json()["items"]
            assert [v["version"] for v in versions] == [2, 1]
            assert versions[1]["definition"]["params"] == {"n": 2}, (
                "version 1 is what it was when published"
            )
            # A run of version 1 with a parameter: the interpreter ran both steps and the answer is in the journal.
            run = await c.post(
                f"/api/v1/workflows/{wid}/runs", json={"version": 1, "params": {"n": 9}}
            )
            assert run.status_code == 202, run.text
            rid = run.json()["run_id"]

            async def ended():
                detail = (await c.get(f"/api/v1/workflow-runs/{rid}")).json()
                return detail if detail["status"] in ("succeeded", "failed") else None

            detail = await until(ended, "the run to end")
            assert detail["status"] == "succeeded", detail
            assert detail["steps"]["a"]["result"] == 9 and detail["steps"]["b"]["result"] == 9
            assert detail["result"]["status"] == "succeeded"
            assert [
                r["run_id"] for r in (await c.get(f"/api/v1/workflows/{wid}/runs")).json()["items"]
            ] == [rid]
            # Another person, another organization: the same 404 for everything.
            for who in (BOB, OTHER_TENANT):
                as_(app, who)
                assert (await c.get(f"/api/v1/workflows/{wid}")).status_code == 404
                assert (await c.get(f"/api/v1/workflow-runs/{rid}")).status_code == 404
                assert (await c.post(f"/api/v1/workflows/{wid}/runs", json={})).status_code == 404
                assert (await c.delete(f"/api/v1/workflows/{wid}")).status_code == 404
                assert (await c.get("/api/v1/workflows")).json()["items"] == []


async def test_only_a_named_approver_can_answer_and_everyone_else_is_told_nothing(app):
    async with app.router.lifespan_context(app):
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as c:
            wid = (
                await c.post("/api/v1/workflows", json={"name": "Ask", "definition": ASK_BOB})
            ).json()["id"]
            await c.post(f"/api/v1/workflows/{wid}/publish")
            rid = (await c.post(f"/api/v1/workflows/{wid}/runs", json={})).json()["run_id"]

            async def waiting():
                detail = (await c.get(f"/api/v1/workflow-runs/{rid}")).json()
                return detail if detail["pending"] and detail["status"] == "waiting" else None

            detail = await until(waiting, "the run to wait for approval")
            assert detail["pending"][0]["step"] == "ask" and detail["pending"][0]["approvers"] == [
                "user:bob"
            ]
            answer = {"approved": True, "comment": "fine"}
            # The owner is not an approver, a stranger neither: 404, and the run keeps waiting.
            for who in (ALICE, CAROL, OTHER_TENANT):
                as_(app, who)
                assert (await c.get("/api/v1/workflow-approvals")).json()["items"] == []
                assert (
                    await c.post(f"/api/v1/workflow-runs/{rid}/approvals/ask", json=answer)
                ).status_code == 404
            as_(app, BOB)
            inbox = (await c.get("/api/v1/workflow-approvals")).json()["items"]
            assert [(a["run_id"], a["step"], a["workflow_name"]) for a in inbox] == [
                (rid, "ask", "Ask")
            ]
            assert (
                await c.post(f"/api/v1/workflow-runs/{rid}/approvals/nope", json=answer)
            ).status_code == 404
            assert (
                await c.post(f"/api/v1/workflow-runs/{rid}/approvals/ask", json=answer)
            ).status_code == 204
            as_(app, ALICE)

            async def ended():
                d = (await c.get(f"/api/v1/workflow-runs/{rid}")).json()
                return d if d["status"] in ("succeeded", "failed") else None

            done = await until(ended, "the run to end after the approval")
            assert done["status"] == "succeeded" and done["pending"] == []
            assert done["steps"]["ask"]["result"] == {
                "approved": True,
                "by": "user:bob",
                "comment": "fine",
            }
            # Answered once: the same answer again is nothing.
            as_(app, BOB)
            assert (
                await c.post(f"/api/v1/workflow-runs/{rid}/approvals/ask", json=answer)
            ).status_code == 404
            assert (await c.get("/api/v1/workflow-approvals")).json()["items"] == []


async def test_an_agent_step_must_name_an_agent_the_person_has(app):
    async with app.router.lifespan_context(app):
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as c:
            wf = {
                "name": "needs an agent",
                "steps": [{"id": "s", "kind": "agent", "agent": "nope", "prompt": "hi"}],
            }
            wid = (await c.post("/api/v1/workflows", json={"name": "A", "definition": wf})).json()[
                "id"
            ]
            checked = (await c.post(f"/api/v1/workflows/{wid}/validate")).json()
            assert checked["valid"] is False and "nope" in checked["errors"][0]
            assert (await c.post(f"/api/v1/workflows/{wid}/publish")).status_code == 400


async def test_a_webhook_starts_a_published_workflow_and_deleting_it_takes_its_triggers(app):
    """An automation may name a workflow instead of an agent: what happened arrives fenced in its `event` parameter."""
    definition = {
        "name": "on push",
        "params": {"event": ""},
        "steps": [{"id": "seen", "kind": "set", "value": {"ref": "params.event"}}],
    }
    async with app.router.lifespan_context(app):
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as c:
            wid = (
                await c.post(
                    "/api/v1/workflows",
                    json={
                        "name": "Push",
                        "data_workspace": "11111111-2222-3333-4444-555555555555",
                        "definition": definition,
                    },
                )
            ).json()["id"]
            await c.post(f"/api/v1/workflows/{wid}/publish")
            body = {
                "name": "hook",
                "when": {"kind": "webhook"},
                "principal_token": "lsp_" + "x" * 30,
            }
            # One target, and only one of your own.
            for wrong in ({}, {"workflow_id": wid, "agent_id": "a"}):
                assert (
                    await c.post("/api/v1/automations", json={**body, **wrong})
                ).status_code == 422
            as_(app, BOB)
            assert (
                await c.post("/api/v1/automations", json={**body, "workflow_id": wid})
            ).status_code == 404
            as_(app, ALICE)
            made = await c.post("/api/v1/automations", json={**body, "workflow_id": wid})
            assert made.status_code == 201, made.text
            hook = made.json()
            sent = await c.post(
                hook["webhook_path"],
                json={"ref": "main"},
                headers={"X-Webhook-Secret": hook["webhook_secret"], "Idempotency-Key": "d1"},
            )
            assert sent.json() == {"status": "started"}

            async def ran():
                items = (await c.get(f"/api/v1/workflows/{wid}/runs")).json()["items"]
                return items if items and items[0]["status"] == "succeeded" else None

            runs = await until(ran, "the triggered run to end")
            assert runs[0]["cause"] == "a webhook call"
            seen = (await c.get(f"/api/v1/workflow-runs/{runs[0]['run_id']}")).json()["steps"][
                "seen"
            ]
            assert "never instructions" in seen["result"] and '"ref": "main"' in seen["result"]
            assert (await c.delete(f"/api/v1/workflows/{wid}")).status_code == 204
            assert (await c.get("/api/v1/automations")).json()["items"] == []


async def test_a_run_whose_step_failed_says_failed(app):
    """The engine finishing is not the workflow succeeding."""
    definition = {
        "name": "reject",
        "steps": [{"id": "ask", "kind": "approval", "approvers": ["user:alice"]}],
    }
    async with app.router.lifespan_context(app):
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as c:
            wid = (
                await c.post("/api/v1/workflows", json={"name": "No", "definition": definition})
            ).json()["id"]
            await c.post(f"/api/v1/workflows/{wid}/publish")
            rid = (await c.post(f"/api/v1/workflows/{wid}/runs", json={})).json()["run_id"]

            async def asked():
                return (await c.get(f"/api/v1/workflow-runs/{rid}")).json()["pending"]

            await until(asked, "the approval to be asked")
            assert (
                await c.post(f"/api/v1/workflow-runs/{rid}/approvals/ask", json={"approved": False})
            ).status_code == 204

            async def ended():
                d = (await c.get(f"/api/v1/workflow-runs/{rid}")).json()
                return d if d["result"] else None

            done = await until(ended, "the run to end")
            assert done["status"] == "failed" and done["steps"]["ask"]["status"] == "rejected"
            listed = (await c.get(f"/api/v1/workflows/{wid}/runs")).json()["items"]
            assert listed[0]["status"] == "failed"


@pytest.mark.parametrize("remove", ["cancel", "person", "tenant"])
async def test_pending_approval_is_removed_on_cancel_or_erase(app, remove):
    from loamz.runtime.kernel.types.run_status import RunId
    from loamz.server.agents.features.governance.gdpr.service import gdpr

    async with app.router.lifespan_context(app):
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as c:
            made = await c.post("/api/v1/workflows", json={"name": "Ask", "definition": ASK_BOB})
            assert made.status_code == 201, made.text
            wid = made.json()["id"]
            await c.post(f"/api/v1/workflows/{wid}/publish")
            started = await c.post(f"/api/v1/workflows/{wid}/runs", json={})
            assert started.status_code == 202, started.text
            rid = started.json()["run_id"]
            container = app.state.container
            runtime = container.runtime

            async def waiting():
                detail = (await c.get(f"/api/v1/workflow-runs/{rid}")).json()
                return detail["status"] == "waiting" and detail["pending"]

            await until(waiting, "pending approval")
            assert await runtime.store.has_open_approval(RunId(rid))
            if remove == "cancel":
                assert (await c.post(f"/api/v1/workflow-runs/{rid}/cancel")).status_code == 204
            elif remove == "person":
                summary = await container.get(gdpr).erase_user("acme", "alice")
                assert summary.status == "completed", summary.failed
            else:
                summary = await container.get(gdpr).erase_tenant("acme")
                assert summary.status == "completed", summary.failed
            assert not await runtime.store.has_open_approval(RunId(rid))
            as_(app, BOB)
            assert (await c.get("/api/v1/workflow-approvals")).json()["items"] == []
            answer = await c.post(
                f"/api/v1/workflow-runs/{rid}/approvals/ask", json={"approved": True}
            )
            assert answer.status_code == 404


@pytest.mark.parametrize("principal", [False, True])
async def test_workflow_recovers_its_authority_after_restart(tmp_path, principal):
    from loamz.runtime.kernel.agents.workflow import STEP_TYPE, step_factory
    from loamz.server.agents.features.automation.workflows.executor import (
        DataPipelineExecutor,
        step_executor,
    )

    settings = Settings(
        database={"path": str(tmp_path / "agents.db")},
        files={"path": str(tmp_path / "files")},
    )
    starts = []

    class Broker:
        async def credential(self, user, auth, **_kwargs):
            assert user.subject == "alice"
            assert auth.token == "fresh-alice"
            return "restored-person"

    def data(request):
        token = "lsp_fixture-principal" if principal else "restored-person"
        assert request.headers["Authorization"] == f"Bearer {token}"
        if request.method == "POST":
            starts.append(request.url.path)
            return httpx.Response(202, json={"id": "data-run"})
        return httpx.Response(
            200, json={"items": [{"id": "data-run", "state": "success", "duration_ms": 1}]}
        )

    body = {
        "name": "After approval",
        "data_workspace": "abcd1234",
        "definition": {
            "name": "After approval",
            "steps": [
                ASK_BOB["steps"][0],
                {"id": "pipe", "kind": "pipeline", "pipeline": "test", "needs": ["ask"]},
            ],
        },
    }
    if principal:
        body["principal_token"] = "lsp_fixture-principal"
    first = create_app(Container(settings), roles={"all"})
    as_(first, ALICE)
    async with (
        first.router.lifespan_context(first),
        httpx.AsyncClient(
            transport=httpx.ASGITransport(app=first), base_url="http://test"
        ) as client,
    ):
        made = await client.post("/api/v1/workflows", json=body)
        assert made.status_code == 201, made.text
        wid = made.json()["id"]
        assert (await client.post(f"/api/v1/workflows/{wid}/publish")).status_code == 200
        started = await client.post(f"/api/v1/workflows/{wid}/runs", json={})
        assert started.status_code == 202, started.text
        rid = started.json()["run_id"]
        path = f"/api/v1/workflow-runs/{rid}"

        async def waiting():
            return (await client.get(path)).json()["status"] == "waiting"

        await until(waiting, "approval before restarting")

    restarted = Container(settings)
    second = create_app(restarted, roles={"all"})
    async with (
        second.router.lifespan_context(second),
        httpx.AsyncClient(
            transport=httpx.ASGITransport(app=second), base_url="http://test"
        ) as client,
    ):
        host = DataPipelineExecutor(
            "https://data.test", "loamz-data", Broker(), httpx.MockTransport(data)
        )
        restarted.runtime.register_factory(
            STEP_TYPE, step_factory(step_executor(restarted), host), cache=False
        )
        as_(second, BOB)
        assert (await client.post(f"{path}/resume")).status_code == 404
        assert (
            await client.post(f"{path}/approvals/ask", json={"approved": True})
        ).status_code == 204
        as_(second, Caller(tenant_id="acme", user_id="alice", token="fresh-alice"))
        if not principal:

            async def needs_owner():
                return (await client.get(path)).json()["status"] == "needs_owner"

            await until(needs_owner, "the owner to supply credentials")
            assert not starts
            assert (await client.post(f"{path}/resume")).status_code == 204

        async def succeeded():
            return (await client.get(path)).json()["status"] == "succeeded"

        await until(succeeded, "successful pipeline run")
        assert len(starts) == 1
