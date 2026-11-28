"""Automations: an agent that wakes by a webhook or a Data event, as its own service principal. The principal's token is never shown, a call is
run once, and a wrong secret is the same as no automation."""

import asyncio

import httpx
import pytest

from loamz.runtime.kernel.caller import Caller
from loamz.server.agents.bootstrap import Container, Settings
from loamz.server.agents.bootstrap.http import caller as caller_dependency
from loamz.server.agents.features.automation.automations.events import DataEvent, DataEvents
from loamz.server.agents.features.automation.automations.runner import tick
from loamz.server.agents.features.automation.automations.service import automations
from loamz.server.agents.http import create_app

WORKSPACE = "11111111-2222-3333-4444-555555555555"
TOKEN = "lsp_" + "x" * 30
ALICE = Caller(tenant_id="acme", user_id="alice")


class FakeEvents(DataEvents):
    """Data's feed, with what the test puts in it, remembering which token asked."""

    def __init__(self) -> None:
        super().__init__("http://data.test")
        self.batches: list[tuple[list[DataEvent], str]] = []
        self.tokens: list[str] = []

    async def latest(self, workspace: str, token: str) -> str:
        self.tokens.append(token)
        return "1:start"

    async def after(self, workspace, token, cursor, kinds):  # type: ignore[no-untyped-def]
        self.tokens.append(token)
        return self.batches.pop(0) if self.batches else ([], cursor)


@pytest.fixture
def app(tmp_path):
    container = Container(Settings(database={"path": str(tmp_path / "agents.db")}))
    application = create_app(container, roles={"all"})
    application.dependency_overrides[caller_dependency] = lambda: ALICE
    return application, container


async def test_a_webhook_runs_once_and_never_shows_its_secret_or_principal(app):
    application, container = app
    async with application.router.lifespan_context(application):
        container.get(automations).events = FakeEvents()
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=application), base_url="http://test"
        ) as client:
            agent = (
                await client.post(
                    "/api/v1/agents", json={"name": "Watcher", "data_workspace": WORKSPACE}
                )
            ).json()
            body = {
                "name": "On push",
                "agent_id": agent["id"],
                "prompt": "Look at what changed",
                "when": {"kind": "webhook"},
                "principal_token": TOKEN,
            }

            # A principal that Data did not issue is refused; the one that is, is kept and never shown again.
            assert (
                await client.post(
                    "/api/v1/automations", json={**body, "principal_token": "not-a-principal-token"}
                )
            ).status_code == 400
            made = await client.post("/api/v1/automations", json=body)
            assert made.status_code == 201, made.text
            created = made.json()
            secret, path = created["webhook_secret"], created["webhook_path"]
            assert (
                secret
                and path == f"/api/v1/automations/{created['id']}/incoming"
                and TOKEN not in made.text
            )
            listed = await client.get("/api/v1/automations")
            assert [a["id"] for a in listed.json()["items"]] == [created["id"]]
            assert (
                TOKEN not in listed.text
                and secret not in listed.text
                and listed.json()["items"][0]["webhook_secret"] is None
            )

            # No sign-in on the webhook, only the secret: a wrong one and a missing automation are the same answer.
            assert (
                await client.post(path, json={}, headers={"X-Webhook-Secret": "wrong"})
            ).status_code == 404
            assert (
                await client.post(
                    "/api/v1/automations/nothing/incoming",
                    json={},
                    headers={"X-Webhook-Secret": secret},
                )
            ).status_code == 404
            first = await client.post(
                path,
                json={"ref": "main"},
                headers={"X-Webhook-Secret": secret, "Idempotency-Key": "delivery-1"},
            )
            assert first.status_code == 202 and first.json()["status"] == "started"
            again = await client.post(
                path,
                json={"ref": "main"},
                headers={"X-Webhook-Secret": secret, "Idempotency-Key": "delivery-1"},
            )
            assert again.json()["status"] == "ignored"
            await asyncio.gather(
                *container.__dict__.get("_automation_tasks", ()), return_exceptions=True
            )
            runs = (await client.get(f"/api/v1/automations/{created['id']}/runs")).json()["items"]
            assert len(runs) == 1 and runs[0]["cause"] == "a webhook call"

            assert (await client.delete(f"/api/v1/automations/{created['id']}")).status_code == 204
            assert (await client.get(f"/api/v1/automations/{created['id']}")).status_code == 404


async def test_a_data_event_wakes_it_once_as_the_principal_and_only_the_principal(app):
    application, container = app
    async with application.router.lifespan_context(application):
        feed = FakeEvents()
        container.get(automations).events = feed
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=application), base_url="http://test"
        ) as client:
            agent = (
                await client.post(
                    "/api/v1/agents", json={"name": "Watcher", "data_workspace": WORKSPACE}
                )
            ).json()
            made = await client.post(
                "/api/v1/automations",
                json={
                    "name": "When it fails", "agent_id": agent["id"], "prompt": "Find out why",
                    "when": {"kind": "data_event", "events": ["run.failed"], "subject": ""}, "principal_token": TOKEN,
                },
            )  # fmt: skip
            assert made.status_code == 201, made.text
            automation_id = made.json()["id"]

            feed.batches.append(
                ([DataEvent("e1", "run.failed", "run", "nightly", "job run")], "2:e1")
            )
            started = await tick(container)
            await asyncio.gather(*started, return_exceptions=True)
            # The same feed asked again has nothing new: the cursor moved on, so the event is not run twice.
            await asyncio.gather(*await tick(container), return_exceptions=True)
            runs = (await client.get(f"/api/v1/automations/{automation_id}/runs")).json()["items"]
            assert len(runs) == 1 and runs[0]["cause"].startswith("run.failed on nightly")
            # Everything asked of Data was asked with the automation's own token, never anything of a person's.
            assert feed.tokens and set(feed.tokens) == {TOKEN}
