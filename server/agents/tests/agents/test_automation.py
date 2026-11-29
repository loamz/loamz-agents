import httpx
import pytest

from loamz.runtime.kernel.caller import Caller
from loamz.server.agents.bootstrap import Container, Settings
from loamz.server.agents.bootstrap.http import caller as caller_dependency
from loamz.server.agents.http import create_app

ALICE = Caller(tenant_id="acme", user_id="alice")


@pytest.fixture
def app(tmp_path):
    container = Container(Settings(database={"path": str(tmp_path / "agents.db")}))
    application = create_app(container, roles={"all"})
    application.dependency_overrides[caller_dependency] = lambda: ALICE
    return application


async def test_schedules_crud_and_runs(app):
    async with app.router.lifespan_context(app):
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as client:
            agent = (await client.post("/api/v1/agents", json={"name": "Inbox"})).json()
            body = {
                "agent_id": agent["id"],
                "name": "Daily Summary",
                "prompt": "Check market data and summarize",
                "kind": "recurring",
                "cron_expression": "0 8 * * *",
                "timezone": "Europe/London",
            }
            created = await client.post("/api/v1/schedules", json=body)
            assert created.status_code == 201
            task = created.json()
            assert (
                task["agent_name"] == "Inbox"
                and task["timing"] == "Every day at 08:00 (Europe/London)"
            )
            task_id = task["id"]

            listed = await client.get("/api/v1/schedules", params={"agent_id": agent["id"]})
            assert [s["id"] for s in listed.json()["items"]] == [task_id]
            assert (await client.get("/api/v1/schedules", params={"agent_id": "other"})).json()[
                "items"
            ] == []

            paused = await client.patch(f"/api/v1/schedules/{task_id}", json={"status": "paused"})
            assert paused.json()["status"] == "paused"
            assert (await client.post(f"/api/v1/schedules/{task_id}/run")).status_code == 202
            runs = await client.get(f"/api/v1/schedules/{task_id}/runs")
            assert runs.status_code == 200 and runs.json()["items"][0]["status"] == "pending"

            bad = await client.post(
                "/api/v1/schedules", json={**body, "cron_expression": "every day"}
            )
            assert bad.status_code == 400
            assert (
                await client.post("/api/v1/schedules", json={**body, "agent_id": "nobody"})
            ).status_code == 404

            assert (await client.delete(f"/api/v1/schedules/{task_id}")).status_code == 204
            assert (await client.get(f"/api/v1/schedules/{task_id}")).status_code == 404


async def test_automation_claims_are_deduplicated_and_workspace_slots_are_bounded(db):
    import asyncio
    from dataclasses import replace

    from loamz.server.agents.features.automation.automations.store import (
        MAX_WORKSPACE_RUNNING,
        Automation,
        AutomationsStore,
    )

    store = AutomationsStore(db)
    first = Automation(
        tenant_id="org",
        id="a",
        user_id="owner",
        name="a",
        agent_id="agent",
        prompt="",
        when={"kind": "data_event"},
        status="active",
        max_runs_per_day=20,
        failures=0,
        last_error="",
        sealed_token="",
        webhook_sha="",
        cursor="",
        thread_id=None,
        next_run_at=None,
        last_fired_at=None,
        created_at=0,
        updated_at=0,
    )
    await store.insert(first)
    results = await asyncio.gather(
        *(store.begin_firing(first, f"f{i}", "event:1", "test", "workspace") for i in range(2))
    )
    assert results.count(True) == 1

    for i in range(1, MAX_WORKSPACE_RUNNING + 1):
        other = replace(first, id=f"a{i}")
        await store.insert(other)
        assert await store.begin_firing(other, f"other{i}", "event:1", "test", "workspace") is (
            i < MAX_WORKSPACE_RUNNING
        )
    await store.finish_firing(first, "workspace", f"f{results.index(True)}", "succeeded")
    assert not await store.begin_firing(first, "duplicate", "event:1", "test", "workspace")
    assert await store.begin_firing(first, "next", "event:2", "test", "workspace")
