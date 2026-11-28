"""Container: builds each dependency once, on first use, from `Settings`; closes them in reverse order.

It is the only composition root, and it knows no feature. A feature declares how its service is built (a provider:
a function of the container) next to the service, and anything that needs it asks `container.get(provider)`. So
infrastructure lives here, features stay self-contained, and dependencies only point downward.
"""

from __future__ import annotations

import asyncio
import contextlib
import logging
from collections.abc import Awaitable, Callable
from functools import cached_property
from typing import TYPE_CHECKING

from loamz.engine.sql import Database, postgres, sqlite
from loamz.runtime.kernel.events import EventBus, InMemoryEventBus
from loamz.runtime.kernel.models import ChatModel
from loamz.runtime.kernel.ports.counters import Counters
from loamz.runtime.kernel.ports.files import FileStore
from loamz.runtime.kernel.runtime import Runtime
from loamz.runtime.kernel.runtime.sealing import Sealer
from loamz.runtime.kernel.telemetry import set_capture_content
from loamz.runtime.stores import AgentStore
from loamz.server.agents.bootstrap.settings import Settings

if TYPE_CHECKING:
    from loamz.runtime.toolkit.mcp.servers import McpToolServers
    from loamz.server.agents.bootstrap.products import ProductTools

type Provider[T] = Callable[["Container"], T]


logger = logging.getLogger(__name__)


class Container:
    def __init__(self, settings: Settings) -> None:
        self.settings = settings
        set_capture_content(settings.telemetry.capture_content)
        self._built: dict[Callable[..., object], object] = {}
        self._closers: list[Callable[[], Awaitable[None]]] = []

    def get[T](self, provider: Provider[T]) -> T:
        """The one instance `provider` builds for this container."""
        if provider not in self._built:
            self._built[provider] = provider(self)
        return self._built[provider]

    def on_close(self, closer: Callable[[], Awaitable[None]]) -> None:
        self._closers.append(closer)

    # ── infrastructure ──────────────────────────────────────────────────────
    @cached_property
    def directory(self):
        """Only a configured service account may resolve or invite organization members."""
        from loamz.engine.errors import ServiceUnavailableError
        from loamz.server.agents.auth.directory import Directory

        settings = self.settings.directory
        if not settings.url or not settings.client_secret:
            raise ServiceUnavailableError("The people directory is not configured")
        directory = Directory(
            settings.url, settings.realm, settings.client_id, settings.client_secret
        )

        async def close() -> None:
            await asyncio.to_thread(directory.close)

        self.on_close(close)
        return directory

    @cached_property
    def database(self) -> Database:
        db = self.settings.database
        database = (
            postgres(
                db.url, schema=db.schema_name, pool_min_size=db.pool_min, pool_max_size=db.pool_max
            )
            if db.url
            else sqlite(db.path)
        )
        self.on_close(database.aclose)
        return database

    @cached_property
    def exchange_broker(self) -> object | None:
        """Turns a person's token into a credential for another product (OIDC token exchange, RFC 8693): Loamz Data, or any
        product in the registry. None when this server's own exchange client is not configured."""
        from pathlib import Path

        data, oidc = self.settings.data, self.settings.oidc
        if not (oidc.issuer and data.exchange_client_id and data.exchange_client_secret_file):
            return None
        from loamz.runtime.auth import OidcTokenExchange

        return OidcTokenExchange(
            issuer=oidc.issuer,
            client_id=data.exchange_client_id,
            client_secret=Path(data.exchange_client_secret_file).read_text().strip(),
        )

    @cached_property
    def data_tool_set(self) -> dict[str, object]:
        """The data tools (tables, describe, SQL) by name; empty without a data service and a broker."""
        broker, data = self.exchange_broker, self.settings.data
        if broker is None or not data.url:
            return {}
        from loamz.runtime.data import DataConnection, data_tools

        connection = DataConnection(
            data.url,
            broker,  # type: ignore[arg-type]
            audience=data.audience,
            workspace=data.workspace or None,
            code_backend=self.settings.code_interpreter.backend,
            schema=self.settings.code_interpreter.schema,
        )
        return {tool.name: tool for tool in data_tools(connection)}

    @cached_property
    def products(self) -> ProductTools:
        """The registry products whose tools agents may use; empty unless `products.file` is set."""
        from loamz.server.agents.bootstrap.products import ProductTools

        return ProductTools(self.settings.products, self.exchange_broker)

    @cached_property
    def code_tool(self) -> object | None:
        """The code interpreter, with governed data for each run; None when sandboxing is unavailable here (it never falls back
        to running code without isolation) or there is no data service for it to reach."""
        import logging
        from pathlib import Path
        from urllib.parse import urlsplit

        log = logging.getLogger(__name__)
        ci = self.settings.code_interpreter
        if ci.backend == "loamz-data":
            from loamz.runtime.toolkit.code import CodeInterpreterTool
            from loamz.runtime.toolkit.code.runtimes.loamz_data import LoamzDataRuntime

            url = ci.url or self.settings.data.url
            broker = self.exchange_broker
            runtime = LoamzDataRuntime(
                url,
                broker,  # type: ignore[arg-type]
                schema=ci.schema,
                workspace=self.settings.data.workspace or None,
                audience=self.settings.data.audience,
                timeout_seconds=ci.timeout_seconds,
                memory_mb=ci.memory_mb,
                cpu_millis=ci.cpu_millis,
            )
            tool = CodeInterpreterTool(
                runtime,
                default_timeout_s=ci.timeout_seconds,
                memory_bytes=ci.memory_mb * 1024 * 1024,
                model_client=self.chat_model(),
                data=None,
            )
            self.on_close(tool.stop)
            return tool

        sandbox = self.settings.sandbox
        try:
            from loamz.runtime.data import DataGateway, LoamzData
            from loamz.runtime.toolkit.code import CodeInterpreterTool
            from loamz.runtime.toolkit.code.runtimes.factory import (
                build_runtime,
                network_policy,
            )

            scratch = sandbox.scratch_root or str(Path(self.settings.files.path).parent / "sandbox")
            runtime = build_runtime(
                sandbox.runtime,
                workspace_root=scratch,
                runtime_class_name=sandbox.runtime_class,
                workspace_pvc_claim=sandbox.workspace_pvc_claim or None,
                python_bin=sandbox.python,
            )
        except Exception as error:  # noqa: BLE001 - reported once; agents simply do not get the tool
            log.warning("code interpreter unavailable: %s", error)
            return None
        jail_uid = getattr(runtime, "jail_uid", None)
        if sandbox.runtime != "k8s":
            # A run works on a local copy of the workspace: checked out before, committed as a snapshot after, so what the code
            # makes is saved and shows in the chat (k8s keeps files in the pod's own volume instead).
            from loamz.runtime.toolkit.code.runtimes.staged import StagedSandboxRuntime

            runtime = StagedSandboxRuntime(
                runtime,
                object_store=self.file_store,
                workspace_store=self.agent_store.workspaces,
                scratch_root=scratch,
            )
        data = None
        broker, url = self.exchange_broker, self.settings.data.url
        if broker is not None and url:
            from loamz.runtime.toolkit.code.runtimes.base import Capability

            if Capability.DATA_SOCKET not in runtime.capabilities:
                log.warning(
                    "the %s sandbox cannot reach governed data; agents will run code without it",
                    sandbox.runtime,
                )
            else:
                gateway = DataGateway(url, insecure_hosts=(urlsplit(url).hostname or "",))
                data = LoamzData(
                    gateway,
                    broker,  # type: ignore[arg-type]
                    Path(sandbox.scratch_root or "/data/sandbox").parent / "sandbox-data",
                    audience=self.settings.data.audience,
                    workspace=self.settings.data.workspace or None,
                    socket_owner=jail_uid,
                )
        tool = CodeInterpreterTool(
            runtime,
            network=network_policy(sandbox.network_policy),
            default_timeout_s=sandbox.timeout_seconds,
            memory_bytes=sandbox.memory_bytes,
            model_client=self.chat_model(),
            data=data,
        )
        self.on_close(tool.stop)
        return tool

    @cached_property
    def file_store(self) -> FileStore:
        """File bytes: a local folder. (Governed files in Loamz Data volumes arrive with a volume-backed store.)"""
        from loamz.runtime.providers.files import LocalFileStore

        return LocalFileStore(self.settings.files.path)

    @cached_property
    def agent_store(self) -> AgentStore:
        """The agent's own state (threads and their headers, tasks, session state, graph, runs) in `database`."""
        return AgentStore(self.database, files=self.file_store)

    @cached_property
    def counters(self) -> Counters:
        """Rate-limit windows and daily quotas: shared through Redis when configured, otherwise this process's."""
        if not self.settings.redis.url:
            from loamz.runtime.providers.limits.memory import MemoryCounters

            return MemoryCounters()
        import redis.asyncio as aioredis

        from loamz.runtime.providers.limits.redis import RedisCounters

        client = aioredis.from_url(self.settings.redis.url, decode_responses=True)
        self.on_close(client.aclose)
        return RedisCounters(client)

    @cached_property
    def event_bus(self) -> EventBus:
        """Redis when `redis.url` is set (role-split deployments), otherwise one process's in-memory bus."""
        if not self.settings.redis.url:
            return InMemoryEventBus()
        from loamz.runtime.providers.redis.bus import RedisEventBus

        bus = RedisEventBus(self.settings.redis.url)
        self.on_close(bus.disconnect)
        return bus

    def chat_model(self, model: str | None = None) -> ChatModel:
        """A client for `model` (the configured default when omitted), with the configured provider keys."""
        from loamz.runtime.providers.llm import create_model_client

        llm = self.settings.llm
        selected = model or llm.model
        if selected.startswith("loamz-data/"):
            from loamz.runtime.providers.llm.loamz_data import DataChatModel

            if not self.settings.data.url or self.exchange_broker is None:
                raise ValueError("Data models require a Data URL and token exchange.")
            return DataChatModel(
                selected.removeprefix("loamz-data/"),
                self.settings.data.url,
                self.exchange_broker,
                self.settings.data.audience,
            )  # type: ignore[arg-type]
        return create_model_client(
            model or llm.model,
            api_keys=llm.api_keys(),
            openai_base_url=llm.openai_base_url or None,
        )

    model_client = chat_model

    def conversation_memory(
        self, history: object, session_id: str, model: str | None = None
    ) -> tuple[object, object]:
        """The tool that searches and reads this conversation's original messages, and the summarizer that keeps it inside the budget."""
        from loamz.runtime.kernel.context.compaction.checkpointing import SummaryCheckpointer
        from loamz.runtime.kernel.models.registry import get_context_length
        from loamz.runtime.toolkit.conversation_history import ConversationHistoryTool

        cfg = self.settings.context
        name = model or self.settings.llm.model
        budget = min(get_context_length(name), cfg.max_tokens) - cfg.output_reserve
        writer = cfg.summary_model or name
        return (
            ConversationHistoryTool(history, session_id),  # type: ignore[arg-type]
            SummaryCheckpointer(
                history,  # type: ignore[arg-type]
                self.chat_model(writer),
                budget_tokens=budget,
                trigger_ratio=cfg.trigger_ratio,
                tail_ratio=cfg.tail_ratio,
                min_tail_turns=cfg.min_tail_turns,
                rebuild_every=cfg.rebuild_every,
                model_name=writer,
            ),
        )

    def require_model(self, model: str | None = None) -> None:
        """Says plainly that no AI model is connected, instead of letting a message fail later with the provider's refusal."""
        from loamz.engine.errors import InvalidRequestError, ServiceUnavailableError
        from loamz.runtime.providers.llm.factory import detect_provider, has_provider_api_key

        llm = self.settings.llm
        name = model or llm.model
        if name.startswith("loamz-data/"):
            if (
                name.removeprefix("loamz-data/")
                and self.settings.data.url
                and self.exchange_broker is not None
            ):
                return
            raise ServiceUnavailableError("Data models require a Data URL and token exchange.")
        try:
            provider = detect_provider(name)
        except ValueError as why:
            raise InvalidRequestError(str(why)) from why
        if has_provider_api_key(provider, llm.api_keys()) or (
            provider == "openai" and llm.openai_base_url
        ):
            return
        raise ServiceUnavailableError(
            "No AI model is connected to this server yet, so agents cannot answer. The person who runs the server needs to add a model key."
        )

    @cached_property
    def runtime(self) -> Runtime:
        """The durable engine over `agent_store`. Its worker runs only in processes that serve runs (see `start`)."""
        return Runtime(
            self.agent_store,
            max_concurrency=self.settings.chat.max_concurrent_runs,
            sealer=self.sealer,
        )

    @cached_property
    def sealer(self) -> Sealer:
        """Seals chat content and stored tokens (see bootstrap/sealing.py); readable plain text when no keys are configured."""
        from loamz.server.agents.bootstrap.sealing import sealer_from

        cfg = self.settings.sealing
        if not any(cfg.keys.values()):
            if cfg.require_keys:
                raise ValueError(
                    "No sealing key is configured (sealing.require_keys is on): chat content and connector tokens would be stored readable."
                )
            logger.warning(
                "No sealing key is configured: chat content and connector tokens are stored readable (development only)."
            )
        return sealer_from(cfg.keys, cfg.primary)

    @cached_property
    def tool_servers(self) -> McpToolServers:
        """The operator's tool servers (MCP). Empty unless `tools.servers` is configured."""
        from loamz.runtime.toolkit.mcp.servers import McpServerSpec, McpToolServers

        servers = McpToolServers(
            [
                McpServerSpec(
                    s.name,
                    s.url,
                    token=s.token,
                    safe_tools=frozenset(s.safe_tools),
                    timeout=s.timeout,
                    call_timeout=s.call_timeout,
                )
                for s in self.settings.tools.servers
            ]
        )
        self.on_close(servers.close)
        return servers

    # ── lifecycle ───────────────────────────────────────────────────────────
    WORKER_ROLES = frozenset({"all", "runtime", "jobs"})

    async def start(self, roles: set[str] | frozenset[str] | None = None) -> None:
        """Open the database and bus. The runtime's worker starts only in a process whose roles execute runs; any other
        process still reads and signals runs through the shared store."""
        await self.database.start()
        await self.event_bus.connect()
        wanted = set(roles) if roles else set(self.settings.roles)
        if wanted & self.WORKER_ROLES:
            await self.runtime.start()
        else:
            await self.runtime.store.start()
        if self.settings.products.file:
            # Also best effort: a product that is down just has no tools until the next refresh.
            await self.products.refresh()
            self.on_close(self.products.stop)
            self.products.start()
        if self.settings.tools.servers:
            # Best effort: a tool server that is down must not keep the platform from starting. The background loop retries.
            with contextlib.suppress(TimeoutError):
                await asyncio.wait_for(self.tool_servers.refresh(), 15)
            self.tool_servers.start(self.settings.tools.refresh_seconds)

    async def delete_loamz_data_thread(self, caller: object, thread_id: str) -> None:
        """Call DELETE /api/v1/workspaces/{ws}/volumes/{id}/threads/{thread} when a thread is deleted."""
        url = self.settings.code_interpreter.url or self.settings.data.url
        broker = self.exchange_broker
        if not url or broker is None or not getattr(caller, "token", None):
            return
        from loamz.runtime.auth.types import AsUser
        from loamz.runtime.kernel.types.user import UserCtx
        from loamz.runtime.toolkit.code.runtimes.loamz_data import delete_agent_volume_thread

        user = UserCtx(tenant=caller.tenant_id, subject=caller.user_id)
        auth = AsUser(caller.token)
        try:
            token = await broker.credential(  # type: ignore[union-attr]
                user, auth, audience=self.settings.data.audience, scopes=frozenset(), ttl_s=60
            )
            ws = self.settings.data.workspace
            await delete_agent_volume_thread(
                url,
                ws,
                caller.user_id,
                token,
                thread_id,
                schema_spec=self.settings.code_interpreter.schema,
            )
        except Exception as exc:  # noqa: BLE001
            import logging

            logging.getLogger(__name__).warning(
                "Failed to delete Loamz Data thread %s: %s", thread_id, exc
            )

    async def aclose(self) -> None:
        if "runtime" in self.__dict__:
            await self.runtime.stop()
        while self._closers:
            await self._closers.pop()()
