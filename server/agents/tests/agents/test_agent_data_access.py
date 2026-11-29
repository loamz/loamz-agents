"""An agent reaches only the catalogs its creator chose: none by default, and the choice travels to Data on every call, so neither a request
nor the model can widen it."""

import httpx
import pytest

from loamz.runtime.data.source import ONLY_ATTRIBUTE, only_of
from loamz.runtime.data.tools import _Limited
from loamz.runtime.kernel.types.run import RunScope
from loamz.server.agents.features.conversations.chat.model import DataContext
from loamz.server.agents.features.conversations.chat.service import _data_context
from loamz.server.agents.features.directory.agents.model import AgentProfile

WS = "11111111-2222-3333-4444-555555555555"


def profile(*catalogs: str) -> AgentProfile:
    return AgentProfile(
        id="a", tenant_id="t", user_id="u", name="n", data_workspace=WS, data_catalogs=catalogs
    )


def only(context: DataContext) -> tuple[str, ...] | None:
    scope = RunScope.from_metadata(
        {"tenant_id": "t", "user_id": "u", "user_attributes": context.attributes()},
        thread_id="th",
        agent_id="a",
        agent_label="a",
    )
    return only_of(scope.user)


def test_an_agent_has_no_data_until_catalogs_are_chosen_and_a_request_cannot_widen_it():
    asked = DataContext(workspace=WS, only=["hr"])
    assert only(_data_context(profile(), None)) == ()
    assert only(_data_context(profile(), asked)) == ()
    assert only(_data_context(profile("sales"), asked)) == ("sales",)
    assert _data_context(profile(), None).attributes()[ONLY_ATTRIBUTE] == "none"
    # The plain assistant is the person: not limited unless they narrow it themselves.
    assert only(DataContext(workspace=WS)) is None


@pytest.mark.parametrize("chosen", [("a", "b"), ()])
async def test_the_limit_is_on_every_call_to_data(chosen):
    seen: list[str | None] = []

    def reply(request: httpx.Request) -> httpx.Response:
        seen.append(request.headers.get("x-loamz-catalogs"))
        return httpx.Response(200)

    async with httpx.AsyncClient(transport=_Limited(httpx.MockTransport(reply), chosen)) as client:
        await client.get("http://data.test/x", headers={"X-Loamz-Catalogs": "everything"})
    assert seen == [",".join(chosen)]
