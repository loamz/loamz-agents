"""Chat through the person's workspace in Loamz Data."""

from __future__ import annotations

import re
from collections.abc import AsyncIterator

import httpx

from loamz.runtime.auth.types import CredentialBroker
from loamz.runtime.kernel.models import GenerationOptions
from loamz.runtime.kernel.models.registry import resolve_capabilities
from loamz.runtime.kernel.types.auth import AsPrincipalToken, AsUser
from loamz.runtime.kernel.types.content import ChatMessage, TextBlock
from loamz.runtime.kernel.types.run import RunMeta
from loamz.runtime.providers.llm.openai_compatible import OpenAICompatibleClient

_WORKSPACE = re.compile(r"^[0-9a-f-]{8,64}$")


class _GatewayClient(OpenAICompatibleClient):
    @staticmethod
    def _format_error(exc: Exception) -> str:
        return "The Data gateway could not complete the model request."

    @staticmethod
    def _try_recover_tool_calls(exc: Exception):
        return None


class DataChatModel:
    """A model name and a broker, with no stored user token or workspace."""

    def __init__(self, model: str, url: str, broker: CredentialBroker, audience: str) -> None:
        self.model = model
        self.capabilities = resolve_capabilities(model)
        self._url, self._broker, self._audience = url.rstrip("/"), broker, audience

    async def _client(self, ctx: RunMeta | None) -> _GatewayClient:
        if (
            ctx is None
            or ctx.scope.user is None
            or not isinstance(ctx.auth, (AsUser, AsPrincipalToken))
        ):
            raise RuntimeError("Data models need a signed-in person and a Data workspace.")
        workspace = ctx.scope.user.attribute("loamz.data/workspace")
        if not workspace or not _WORKSPACE.fullmatch(workspace):
            raise RuntimeError("Data models need a signed-in person and a Data workspace.")
        ctx.check()
        try:
            token = await self._broker.credential(
                ctx.scope.user, ctx.auth, audience=self._audience, scopes=frozenset(), ttl_s=120
            )
        except Exception:
            raise RuntimeError("Could not obtain a Data credential.") from None
        client = _GatewayClient(
            model=self.model,
            api_key=token,
            base_url=f"{self._url}/api/v1/workspaces/{workspace}/gateway/v1",
            http_client=httpx.AsyncClient(follow_redirects=False),
        )
        client.provider = "loamz-data"
        return client

    async def generate(
        self,
        messages: list[ChatMessage],
        *,
        options: GenerationOptions = GenerationOptions(),
        ctx: RunMeta | None = None,
    ):
        client = await self._client(ctx)
        try:
            return await client.generate(messages, options=options, ctx=ctx)
        except Exception:
            raise RuntimeError("The Data gateway could not complete the model request.") from None
        finally:
            await client.client.close()

    async def generate_stream(
        self,
        messages: list[ChatMessage],
        *,
        options: GenerationOptions = GenerationOptions(),
        ctx: RunMeta | None = None,
    ) -> AsyncIterator:
        client = await self._client(ctx)
        try:
            async for event in client.generate_stream(messages, options=options, ctx=ctx):
                if ctx is not None:
                    ctx.check()
                yield event
        except Exception:
            raise RuntimeError("The Data gateway could not complete the model request.") from None
        finally:
            await client.client.close()

    async def count_tokens(self, messages: list[ChatMessage]) -> int:
        return (
            sum(len(b.text) for m in messages for b in m.content if isinstance(b, TextBlock)) // 4
        )
