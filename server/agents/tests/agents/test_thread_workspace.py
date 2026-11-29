"""A conversation belongs to a Data workspace: listed there only, and never continued against another's data."""

import pytest

from loamz.engine.errors import ConflictError
from loamz.runtime.stores import ThreadHeader
from loamz.server.agents.features.conversations.chat.model import DataContext
from loamz.server.agents.features.conversations.chat.service import _same_workspace
from loamz.server.agents.testing.app import serving

W1 = "9cce7e59-e1c0-4f8b-ab20-ff93a79161ca"
W2 = "0b1c2d3e-0000-4000-8000-000000000000"


async def test_the_list_keeps_each_workspaces_conversations_apart(tmp_path) -> None:
    async with serving(tmp_path) as served:
        ana = served.client("acme", "ana")
        made = await ana.post("/api/v1/threads", json={"name": "in one", "data_workspace": W1})
        assert made.status_code == 201 and made.json()["data_workspace"] == W1, made.text
        await ana.post("/api/v1/threads", json={"name": "in two", "data_workspace": W2})
        listed = await ana.get("/api/v1/threads", params={"data_workspace": W1})
        assert [t["name"] for t in listed.json()["items"]] == ["in one"]
        assert len((await ana.get("/api/v1/threads")).json()["items"]) == 2


def test_a_conversation_is_not_continued_against_another_workspace() -> None:
    header = ThreadHeader(tenant_id="acme", user_id="ana", data_workspace=W1)
    _same_workspace(header, DataContext(workspace=W1))
    _same_workspace(header, None)
    with pytest.raises(ConflictError):
        _same_workspace(header, DataContext(workspace=W2))
