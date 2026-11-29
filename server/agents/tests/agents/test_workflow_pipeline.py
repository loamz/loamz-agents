import asyncio
import json

import httpx
import pytest

from loamz.runtime.kernel.agents.workflow import STEP_TYPE, step_factory, workflow_factory
from loamz.runtime.kernel.runtime import DataPayload, Message
from loamz.runtime.kernel.types.auth import AsPrincipalToken
from loamz.runtime.kernel.types.identity import Actor
from loamz.runtime.kernel.types.run_status import RunStatus
from loamz.runtime.testing.runtime import ephemeral_runtime
from loamz.server.agents.features.automation.workflows.executor import DataPipelineExecutor


@pytest.mark.parametrize(
    ("mode", "expected", "posts"),
    [
        ("success", "succeeded", 1),
        ("failed", "failed", 1),
        ("starting", "succeeded", 2),
        ("hidden", "failed", 1),
    ],
)
async def test_pipeline_step_replays_without_triggering_again(
    mode: str, expected: str, posts: int, monkeypatch
):
    from loamz.runtime.kernel.agents import workflow

    monkeypatch.setattr(workflow, "POLL_S", 0.05)
    starts = 0
    reads = 0

    def data(request: httpx.Request) -> httpx.Response:
        nonlocal starts, reads
        assert request.url.path == "/api/v1/workspaces/abcd1234/pipelines/daily/runs"
        assert request.headers["Authorization"] == "Bearer fixture-principal"
        if request.method == "POST":
            starts += 1
            assert json.loads(request.content) == {"params": {"day": "2026-11-29", "n": 5}}
            if mode == "hidden":
                return httpx.Response(404, json={"detail": "private provider message"})
            if mode == "starting" and starts == 1:
                return httpx.Response(409, json={"detail": "starting"})
            return httpx.Response(202, json={"id": "data-run"})
        reads += 1
        state = "running" if reads == 1 else "failed" if mode == "failed" else "success"
        return httpx.Response(
            200,
            json={
                "items": [
                    {"id": "unrelated", "state": "success"},
                    {"id": "data-run", "state": state, "duration_ms": 5},
                ]
            },
        )

    async def no_agent(*_args: object) -> dict[str, object]:
        raise AssertionError("pipeline used the model executor")

    pipeline = DataPipelineExecutor(
        "https://data.test", "loamz-data", None, httpx.MockTransport(data)
    )
    definition = {
        "name": "Daily",
        "params": {"day": "2026-11-29"},
        "steps": [
            {
                "id": "daily",
                "kind": "pipeline",
                "pipeline": "daily",
                "params": {"day": "{{params.day}}", "n": 5},
            }
        ],
    }
    async with ephemeral_runtime() as rt:
        rt.register_factory(STEP_TYPE, step_factory(no_agent, pipeline), cache=False)
        rt.register_factory("workflow", workflow_factory, cache=False)
        actor = Actor("workflow", "fixture")
        run = await rt.submit(
            actor,
            Message(
                target=actor,
                sender=Actor.user(),
                payload=DataPayload(
                    data={"definition": definition, "context": {"workspace": "abcd1234"}}
                ),
            ),
            auth=AsPrincipalToken("fixture-principal", "loamz-data"),
        )
        async with asyncio.timeout(10):
            while True:
                record = await rt.store.get_run(run)
                if record and record.status in (RunStatus.COMPLETED, RunStatus.FAILED):
                    break
                await asyncio.sleep(0.02)
        result = next(e.payload for e in await rt.read(run) if e.kind == "workflow.result")
        assert result["status"] == expected
        step = result["steps"]["daily"]
        if mode == "hidden":
            assert step["error"] == "Pipeline not found"
        elif mode == "failed":
            assert step["error"] == "Pipeline failed"
        else:
            assert step["result"] == {"run_id": "data-run", "state": "success", "duration_ms": 5}
        assert starts == posts
        assert reads == (0 if mode == "hidden" else 2)
