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
