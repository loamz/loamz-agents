"""Agent profiles: a saved role, instructions, tool permissions and persistent workspace that a conversation can be
started with, plus their contacts, picture, pin and the pairs of agents that talked.

Other features use this service: conversations opens an agent's thread (`open_thread`), narrows tools and puts the
role in the prompt (`narrow_tools`, `instructions_block`), builds the delegation tool (`ask_agent_tool`) and the
channel-member agent (`build_member`); groups checks ownership (`get_owned`).
"""

from __future__ import annotations

import re
import time
from collections.abc import Awaitable, Callable, Sequence
from datetime import UTC, datetime
from functools import cache
from importlib import resources
from typing import Protocol

from loamz.engine.errors import ConflictError, InvalidRequestError, NotFoundError
from loamz.runtime.kernel.agents.react import ReActAgent
from loamz.runtime.kernel.caller import Caller
from loamz.runtime.kernel.ports.files import FileStore
from loamz.runtime.kernel.tools.protocols import Tool
from loamz.runtime.kernel.types.ids import new_id
from loamz.runtime.providers.llm.factory import (
    detect_provider,
    has_provider_api_key,
    model_supports_vision,
    resolve_model_for_available_credentials,
)
from loamz.runtime.stores import AgentStore, ThreadHeader
from loamz.runtime.stores.workspace.layout import conversation_prefix
from loamz.server.agents.bootstrap.container import Container
from loamz.server.agents.features.directory.agents.activity import (
    LastWord,
    RuntimeActivity,
    ThreadActivity,
)
from loamz.server.agents.features.directory.agents.draft import AgentDraft
from loamz.server.agents.features.directory.agents.model import (
    MAX_AGENTS_PER_USER,
    AgentIn,
    AgentLimits,
    AgentList,
    AgentOut,
    AgentPatch,
    AgentProfile,
    ContactIn,
    ContactList,
    ContactOut,
    Drive,
    ToolInfo,
    ToolList,
    ViewChat,
    ViewChats,
    ViewMessage,
    ViewMessages,
    files_instructions,
)
from loamz.server.agents.features.directory.agents.store import AgentsStore
from loamz.server.agents.features.directory.avatars.service import AvatarService, avatars
from loamz.server.agents.features.directory.delegation.service import (
    TOOL_NAME,
    AgentRef,
    AskAgentTool,
    RunDelegate,
)
from loamz.server.agents.features.directory.pairs.service import PairsService, channels, pairs
from loamz.server.agents.features.directory.pins.service import PinsService, pins

PIN_KIND = "agent"
DELEGATED = "delegated_from"
"""Header metadata that marks a conversation an agent was asked to do for someone else (not the agent's own chat)."""


class ToolCatalog(Protocol):
    def describe(self) -> dict[str, str]:
        """`{tool name: one-line description}` of every tool an agent can be given."""
        ...


class DiscoveredTools:
    """The tools the toolkit offers, found by convention (no tool is built to list them)."""

    def __init__(self) -> None:
        self._found: dict[str, str] | None = None

    def describe(self) -> dict[str, str]:
        if self._found is None:
            from loamz.runtime.toolkit.discovery import CapabilityDiscovery

            found: dict[str, str] = {}
            for package in CapabilityDiscovery().discover():
                if "tool" not in package.components:
                    continue
                cls = package.tool_class
                name = getattr(cls, "name", None)
                description = getattr(cls, "description", "")
                found[name if isinstance(name, str) and name else package.name] = (
                    description if isinstance(description, str) else ""
                )
            self._found = found
        return self._found


class CombinedTools:
    """The toolkit's tools and the tools of the operator's tool servers, as one catalog."""

    def __init__(self, *catalogs: ToolCatalog) -> None:
        self._catalogs = catalogs

    def describe(self) -> dict[str, str]:
        merged: dict[str, str] = {}
        for catalog in self._catalogs:
            merged.update(catalog.describe())
        return merged


class NamedTools:
    """Tools already built, listed by name."""

    def __init__(self, tools: dict[str, object]) -> None:
        self._tools = tools

    def describe(self) -> dict[str, str]:
        return {name: str(getattr(tool, "description", "")) for name, tool in self._tools.items()}


def tool_catalog(container: Container) -> ToolCatalog:
    """Provider: which tools an agent can be given: the toolkit's, the data tools, and those of the connected tool servers."""
    code = container.code_tool
    return CombinedTools(
        DiscoveredTools(),
        NamedTools({**container.data_tool_set, **({"code_interpreter": code} if code else {})}),
        container.tool_servers,
    )


class AgentHooks:
    """What other contexts want done when an agent goes or changes (groups drop it from their channels): they cannot be
    called from here (groups depend on directory, not the reverse), so they register themselves when they are built."""

    def __init__(self) -> None:
        self.deleted: list[Callable[[AgentProfile], Awaitable[None]]] = []
        self.changed: list[Callable[[AgentProfile], Awaitable[None]]] = []


def agent_hooks(container: Container) -> AgentHooks:
    return AgentHooks()


def narrow_tools[T](tools: list[T], profile: AgentProfile, name_of: Callable[[T], str]) -> list[T]:
    """The tools this agent may use: all of them unless it lists some."""
    if profile.allowed_tools is None:
        return tools
    allowed = set(profile.allowed_tools)
    return [t for t in tools if name_of(t) in allowed]


RICH_UI = "rich_ui"  # not a tool either: listing it teaches the agent to write rich pages in OpenUI Lang (see openui_prompt.md)


@cache
def rich_ui_prompt() -> str:
    """How to write a rich answer in a reply (OpenUI Lang and its chat library). Generated from the app's library by
    `pnpm openui:prompt` in loamz-chat/web; a test there fails when the two differ."""
    return (resources.files(__package__) / "openui_prompt.md").read_text(encoding="utf-8")


def instructions_block(profile: AgentProfile, drives: Sequence[Drive] = ()) -> str:
    """What the model is told about the role it plays and where its files are, appended to the base instructions."""
    lines = [f"\n\n---\nYou are acting as **{profile.name}**."]
    if profile.role.strip():
        lines.append(f"Your role: {profile.role.strip()}")
    if profile.instructions.strip():
        lines.append(f"Standing instructions:\n{profile.instructions.strip()}")
    lines.append(files_instructions(tuple(drives)))
    if RICH_UI in (profile.allowed_tools or ()):
        lines.append(f"\n{rich_ui_prompt()}")
    return "\n".join(lines) + "\n"


def _when(at: float | None) -> datetime | None:
    return None if at is None else datetime.fromtimestamp(at, UTC)


class AgentsService:
    def __init__(
        self,
        container: Container,
        store: AgentsStore,
        pin_service: PinsService,
        pair_service: PairsService,
        avatar_service: AvatarService,
        hooks: AgentHooks,
        catalog: ToolCatalog,
    ) -> None:
        self._c = container
        self._store = store
        self._pins = pin_service
        self.pairs = pair_service
        self._avatars = avatar_service
        self.hooks = hooks
        self._catalog = catalog

    async def draft(self, caller: Caller, request: str) -> AgentDraft:
        """A draft agent for a sentence of description: what the person could start from. Nothing is saved."""
        from loamz.server.agents.features.directory.agents.draft import draft_agent, limit_drafts
        from loamz.server.agents.features.people.connections.service import connections
        from loamz.server.agents.features.people.marketplace.service import marketplace

        catalog = self._c.get(marketplace).listings()
        from loamz.server.agents.features.people.skills.service import PREFIX
        from loamz.server.agents.features.people.skills.service import skills as skills_feature

        self._c.require_model()
        await limit_drafts(self._c.counters, self._c.settings.llm, caller)
        every_agent = {
            "documents",
            "code-interpreter",
        }  # Files and the code interpreter come with every agent anyway
        connected = {
            c["id"]
            for c in await self._c.get(connections).status(caller)
            if c["status"] == "connected"
        }
        offered = {
            i.id: f"{i.name}: {i.tagline}"
            + (f" [gives: {', '.join(i.provides)}]" if i.provides else "")
            + (
                f" (app, {'connected' if i.id in connected else 'not connected yet'})"
                if i.kind == "connector"
                else ""
            )
            for i in catalog
            if i.kind in {"skill", "tool", "connector"}
            and i.id not in every_agent
            and (i.kind != "connector" or (i.mcp_url and not i.needs))
        }
        for own in await self._c.get(skills_feature).list(caller):
            offered[f"{PREFIX}{own.id}"] = (
                f"{own.name} (the person's own skill): {own.description[:120]}"
            )
        customs = await self._c.get(connections).custom_listings(caller)
        for mine in customs:
            offered[mine.id] = (
                f"{mine.name} (app the person added, {'connected' if mine.id in connected else 'not connected yet'})"
            )
        apps = {
            i.id: i.id in connected for i in catalog if i.kind == "connector" and i.id in offered
        }
        apps.update({mine.id: mine.id in connected for mine in customs})
        return await draft_agent(self._c.chat_model(), request, offered, apps)

    # ── plumbing ────────────────────────────────────────────────────────────
    @property
    def _agent_store(self) -> AgentStore:
        return self._c.agent_store

    @property
    def _files(self) -> FileStore:
        return self._c.file_store

    def activity(self) -> ThreadActivity:
        return RuntimeActivity(self._c.get(channels))  # type: ignore[arg-type]

    def known_tools(self) -> dict[str, str]:
        return {
            **self._catalog.describe(),
            TOOL_NAME: "Ask one of your other agents to do a piece of work and get its answer.",
            RICH_UI: "Answer with rich visual pages: headers with pictures, stat tiles, charts, tables, carousels (OpenUI). Costs about 14,000 tokens of instructions.",
        }

    async def _check_model(self, caller: Caller, model: str | None, workspace: str | None) -> None:
        """Only models the caller can use may be chosen."""
        if model and model.startswith("loamz-data/"):
            if not workspace:
                raise InvalidRequestError("Choose a Data workspace for this model.")
            from loamz.server.agents.bootstrap.data_discovery import models

            if model not in await models(self._c, caller, workspace):
                raise InvalidRequestError("This Data model is not available.")
            return
        if model and not has_provider_api_key(
            detect_provider(model), self._c.settings.llm.api_keys()
        ):
            raise InvalidRequestError(f"This deployment has no credentials for {model}.")

    async def _check_abilities(self, caller: Caller, ids: list[str]) -> None:
        """Only skills, tools and connectors from the catalog, or the person's own skills: an agent is never given something
        nobody reviewed, or another person's skill."""
        from loamz.server.agents.features.people.marketplace.service import marketplace

        catalog = self._c.get(marketplace).listings()
        from loamz.server.agents.features.people.skills.service import PREFIX
        from loamz.server.agents.features.people.skills.service import skills as skills_feature

        kinds = {i.id: i.kind for i in catalog}
        from loamz.server.agents.features.people.connections.service import connections

        mine = {f"{PREFIX}{s.id}" for s in await self._c.get(skills_feature).list(caller)}
        mine |= {c.id for c in await self._c.get(connections).custom_listings(caller)}
        unknown = sorted(
            i for i in ids if kinds.get(i) not in {"skill", "tool", "connector"} and i not in mine
        )
        if unknown:
            raise InvalidRequestError(f"Unknown skill, tool or connector: {', '.join(unknown)}.")

    @staticmethod
    def _check_tool_access(
        access: dict[str, dict[str, str]], abilities: list[str] | tuple[str, ...]
    ) -> dict[str, dict[str, str]]:
        """Only connectors the agent has, at most MAX names in all, with plain tool names: what the person ticked, nothing else."""
        from loamz.server.agents.features.directory.agents.model import MAX_TOOL_ACCESS_NAMES

        have = set(abilities)
        unknown = sorted(set(access) - have)
        if unknown:
            raise InvalidRequestError(
                f"Tools were chosen for something this agent does not have: {', '.join(unknown)}."
            )
        if sum(len(tools) for tools in access.values()) > MAX_TOOL_ACCESS_NAMES:
            raise InvalidRequestError(
                "That is too many tools to choose from. Untick the ones it does not need."
            )
        for tools in access.values():
            for name in tools:
                if not name or len(name) > 120 or not name.isprintable():
                    raise InvalidRequestError("A tool name is not valid.")
        return {k: dict(v) for k, v in access.items()}

    async def _check_tools(
        self, caller: Caller, names: list[str] | None, workspace: str | None
    ) -> None:
        if names is None:
            return
        unknown = set(names) - set(self.known_tools())
        if unknown and workspace and any(name.startswith("data__") for name in unknown):
            from loamz.server.agents.bootstrap.data_discovery import tools

            unknown -= {str(tool["name"]) for tool in await tools(self._c, caller, workspace)}
        unknown = sorted(unknown)
        if unknown:
            raise InvalidRequestError(f"Unknown tool(s): {', '.join(unknown)}.")

    # ── ownership ───────────────────────────────────────────────────────────
    async def get_owned(self, caller: Caller, agent_id: str) -> AgentProfile:
        """The caller's own agent; a missing one and someone else's are the same NotFoundError."""
        profile = await self._store.get(caller.tenant_id, caller.user_id, agent_id)
        if profile is None:
            raise NotFoundError("Agent not found")
        return profile

    async def _check_limits(
        self, tenant: str, workspace: str | None, requested: AgentLimits | None
    ) -> None:
        if requested is None:
            return
        from loamz.runtime.kernel.tools import ToolRisk

        ceiling = await self._store.workspace_limits(tenant, workspace or "")
        if (
            requested.max_steps > ceiling.max_steps
            or requested.max_cost_usd > ceiling.max_cost_usd
            or ToolRisk(requested.tool_risk) > ToolRisk(ceiling.tool_risk)
        ):
            raise InvalidRequestError("An agent's limits cannot exceed its workspace limits.")

    async def effective_limits(self, profile: AgentProfile) -> AgentLimits:
        from loamz.runtime.kernel.tools import ToolRisk

        ceiling = await self._store.workspace_limits(
            profile.tenant_id, profile.data_workspace or ""
        )
        own = profile.limits or ceiling
        risk = min(ToolRisk(own.tool_risk), ToolRisk(ceiling.tool_risk))
        return AgentLimits(
            max_steps=min(own.max_steps, ceiling.max_steps),
            max_cost_usd=min(own.max_cost_usd, ceiling.max_cost_usd),
            tool_risk=risk.value,
        )

    def runtime_options(self, profile: AgentProfile) -> dict[str, object]:
        from loamz.runtime.kernel.tools import ToolRisk
        from loamz.runtime.kernel.types.supervision import ExecutionBudget

        limits = profile.limits or AgentLimits()

        async def denied(run_id: str, tool_name: str) -> None:
            await self._store.audit_denial(
                profile.tenant_id, profile.data_workspace or "", profile.user_id, profile.id, run_id
            )

        return {
            "execution_budget": ExecutionBudget(
                max_turns=limits.max_steps, max_cost_usd=limits.max_cost_usd
            ),
            "tool_risk_cap": ToolRisk(limits.tool_risk),
            "audit_denial": denied,
            "version": f"registry/{profile.id}/{profile.published_version or 'draft'}",
        }

    async def runnable(self, caller: Caller, agent_id: str) -> AgentProfile:
        """The immutable published definition runs; an agent never published runs as its owner's draft, to try it."""
        profile = await self._store.published(caller.tenant_id, caller.user_id, agent_id)
        if profile is None:
            # An agent never published is a draft: its owner can run it to try it out (a retired one cannot run at all).
            draft = await self._store.get(caller.tenant_id, caller.user_id, agent_id)
            if draft is None or draft.status != "draft":
                raise NotFoundError("Published agent not found")
            profile = draft
        return profile.model_copy(update={"limits": await self.effective_limits(profile)})

    async def publish(self, caller: Caller, agent_id: str, source: int | None = None) -> AgentOut:
        if await self._store.publish(caller.tenant_id, caller.user_id, agent_id, source) is None:
            raise NotFoundError("Agent or version not found")
        return await self.get(caller, agent_id)

    async def retire(self, caller: Caller, agent_id: str) -> AgentOut:
        if not await self._store.retire(caller.tenant_id, caller.user_id, agent_id):
            raise NotFoundError("Agent not found")
        return await self.get(caller, agent_id)

    async def versions(self, caller: Caller, agent_id: str) -> list[dict[str, object]]:
        await self.get_owned(caller, agent_id)
        return await self._store.versions(caller.tenant_id, caller.user_id, agent_id)

    async def list_profiles(self, caller: Caller) -> list[AgentProfile]:
        return await self._store.list(caller.tenant_id, caller.user_id)

    async def profiles(self, caller: Caller, ids: list[str]) -> list[AgentProfile]:
        """The caller's own agents among `ids`, oldest first (others are left out)."""
        return await self._store.many(caller.tenant_id, caller.user_id, ids)

    # ── conversations ───────────────────────────────────────────────────────
    async def _main_thread(self, caller: Caller, agent_id: str) -> ThreadHeader | None:
        """The agent's one conversation (the latest, should there ever be several): not one it was asked to do."""
        headers = self._agent_store.thread_headers
        token: str | None = None
        while True:
            page = await headers.list(
                caller.tenant_id,
                caller.user_id,
                agent_id=agent_id,
                page_size=200,
                page_token=token,
            )
            for header in page.items:
                if not header.metadata.get(DELEGATED):
                    return header
            if not page.next_page_token:
                return None
            token = page.next_page_token

    async def open_thread(self, caller: Caller, agent_id: str) -> ThreadHeader:
        """The agent's conversation, made on first use: one continuing chat, like a contact, not a pile of sessions."""
        profile = await self.get_owned(caller, agent_id)
        existing = await self._main_thread(caller, agent_id)
        headers = self._agent_store.thread_headers
        if existing is not None:
            if existing.name != profile.name:
                renamed = await headers.update(caller.tenant_id, existing.id, name=profile.name)
                return renamed or existing
            return existing
        return await headers.create(
            ThreadHeader(
                tenant_id=caller.tenant_id,
                user_id=caller.user_id,
                name=profile.name,
                agent_id=agent_id,
                data_workspace=profile.data_workspace or "",
            )
        )

    # ── views ───────────────────────────────────────────────────────────────
    def _out(
        self,
        profile: AgentProfile,
        pinned: datetime | None,
        thread_id: str | None = None,
        last: LastWord | None = None,
        working: bool = False,
    ) -> AgentOut:
        return AgentOut(
            id=profile.id,
            name=profile.name,
            role=profile.role,
            instructions=profile.instructions,
            allowed_tools=None if profile.allowed_tools is None else list(profile.allowed_tools),
            abilities=list(profile.abilities),
            tool_access=profile.tool_access,
            workspace_id=profile.workspace_id,
            created_at=_when(profile.created_at),  # type: ignore[arg-type]
            thread_id=thread_id,
            last_active=last.at if last else None,
            last_message=last.text if last else None,
            working=working,
            avatar=profile.avatar_key,
            look=profile.look,
            data_workspace=profile.data_workspace,
            data_catalogs=list(profile.data_catalogs),
            owner=profile.user_id,
            status=profile.status,
            published_version=profile.published_version,
            risk_tier=profile.risk_tier,
            limits=profile.limits,
            pinned_at=pinned,
            model=profile.model,
            sees=None if not profile.model else model_supports_vision(profile.model),
        )

    async def _one(self, caller: Caller, profile: AgentProfile) -> AgentOut:
        pinned = (await self._pins.pinned_at(caller, PIN_KIND)).get(profile.id)
        thread = await self._main_thread(caller, profile.id)
        return self._out(profile, pinned, thread.id if thread else None)

    async def list(self, caller: Caller, data_workspace: str | None = None) -> AgentList:
        """The caller's agents; of one Data workspace when it is named."""
        profiles = [
            p
            for p in await self._store.list(caller.tenant_id, caller.user_id)
            if data_workspace is None or p.data_workspace == data_workspace
        ]
        pinned = await self._pins.pinned_at(caller, PIN_KIND)
        threads = {p.id: await self._main_thread(caller, p.id) for p in profiles}
        activity = self.activity()
        ids = [t.id for t in threads.values() if t]
        busy = await activity.working(ids) if ids else set()
        items = []
        for p in profiles:
            thread = threads[p.id]
            last = await activity.last_word(thread.id) if thread else None
            items.append(
                self._out(
                    p,
                    pinned.get(p.id),
                    thread.id if thread else None,
                    last,
                    bool(thread and thread.id in busy),
                )
            )
        return AgentList(items=items)

    async def get(self, caller: Caller, agent_id: str) -> AgentOut:
        return await self._one(caller, await self.get_owned(caller, agent_id))

    async def create(self, caller: Caller, body: AgentIn) -> AgentOut:
        if len(await self._store.list(caller.tenant_id, caller.user_id)) >= MAX_AGENTS_PER_USER:
            raise ConflictError(
                f"You can have {MAX_AGENTS_PER_USER} agents. Delete one to add another."
            )
        await self._check_limits(caller.tenant_id, body.data_workspace, body.limits)
        await self._check_tools(caller, body.allowed_tools, body.data_workspace)
        await self._check_abilities(caller, body.abilities)
        access = self._check_tool_access(body.tool_access, body.abilities)
        await self._check_model(caller, body.model, body.data_workspace)
        self._check_catalogs(body.data_catalogs, body.data_workspace)
        profile = AgentProfile(
            id=new_id(),
            tenant_id=caller.tenant_id,
            user_id=caller.user_id,
            name=body.name.strip(),
            role=body.role.strip(),
            instructions=body.instructions,
            allowed_tools=None if body.allowed_tools is None else tuple(body.allowed_tools),
            abilities=tuple(dict.fromkeys(body.abilities)),
            tool_access=access,
            model=body.model or None,
            look=body.look,
            data_workspace=body.data_workspace,
            data_catalogs=tuple(dict.fromkeys(body.data_catalogs)),
            risk_tier=body.risk_tier,
            limits=body.limits,
            created_at=time.time(),
        )
        await self._store.insert(profile)
        return self._out(profile, None)

    @staticmethod
    def _check_catalogs(catalogs: list[str], workspace: str | None) -> None:
        """What may be chosen is a Data catalog id of the agent's own workspace. Who may actually read it is Data's to say, on every call."""
        if catalogs and not workspace:
            raise InvalidRequestError("An agent with data access belongs to a Data workspace.")
        if any(not re.fullmatch(r"[A-Za-z0-9_-]{1,80}", c) or c == "none" for c in catalogs):
            raise InvalidRequestError("A catalog is named by its id.")

    async def patch(self, caller: Caller, agent_id: str, body: AgentPatch) -> AgentOut:
        profile = await self.get_owned(caller, agent_id)
        await self._check_limits(caller.tenant_id, profile.data_workspace, body.limits)
        await self._check_tools(caller, body.allowed_tools, profile.data_workspace)
        if body.abilities is not None:
            await self._check_abilities(caller, body.abilities)
        await self._check_model(caller, body.model, profile.data_workspace)
        change: dict[str, object] = {}
        if body.data_catalogs is not None:
            self._check_catalogs(body.data_catalogs, profile.data_workspace)
            change["data_catalogs"] = tuple(dict.fromkeys(body.data_catalogs))
        if body.risk_tier is not None:
            change["risk_tier"] = body.risk_tier
        if body.limits is not None:
            change["limits"] = body.limits
        if body.name is not None:
            change["name"] = body.name.strip()
        if body.role is not None:
            change["role"] = body.role.strip()
        if body.instructions is not None:
            change["instructions"] = body.instructions
        if body.clear_look:
            change["look"] = None
        elif body.look is not None:
            change["look"] = body.look
        if body.default_model:
            change["model"] = None
        elif body.model is not None:
            change["model"] = body.model or None
        if body.all_tools:
            change["allowed_tools"] = None
        elif body.allowed_tools is not None:
            change["allowed_tools"] = tuple(body.allowed_tools)
        if body.abilities is not None:
            change["abilities"] = tuple(dict.fromkeys(body.abilities))
        if body.tool_access is not None or body.abilities is not None:
            # Taking a connector away takes its tool choices with it; new choices must be for connectors the agent has.
            kept = body.tool_access if body.tool_access is not None else profile.tool_access
            have = change.get("abilities", profile.abilities)
            change["tool_access"] = self._check_tool_access(
                {k: v for k, v in kept.items() if k in have} if body.tool_access is None else kept,
                have,  # type: ignore[arg-type]
            )
        profile = profile.model_copy(update=change)
        await self._store.update(profile)
        if (
            "name" in change
        ):  # its chat is named after it; a rename is the only writer of that title
            thread = await self._main_thread(caller, agent_id)
            if thread is not None and thread.name != profile.name:
                await self._agent_store.thread_headers.update(
                    caller.tenant_id, thread.id, name=profile.name
                )
        for hook in self.hooks.changed:
            await hook(profile)
        return await self._one(caller, profile)

    async def delete(self, caller: Caller, agent_id: str) -> None:
        """Erase the owned agent and its private conversations and files."""
        from loamz.runtime.kernel.runtime.persistence.store import RuntimeStore

        profile = await self.get_owned(caller, agent_id)
        await self._store.retire(caller.tenant_id, caller.user_id, agent_id)
        for hook in self.hooks.deleted:
            await hook(profile)
        await self._files.delete_prefix(
            conversation_prefix(caller.tenant_id, caller.user_id, profile.workspace_id) + "/"
        )
        await self.pairs.delete_pairs_of(caller.tenant_id, agent_id)
        headers = self._agent_store.thread_headers
        sessions = await headers.owned_ids(
            caller.tenant_id, caller.user_id, limit=None, include_deleted=True, agent_id=agent_id
        )
        scope = self._agent_store.tenant(caller.tenant_id)
        journal = RuntimeStore(self._c.database) if await self._agent_store.has("runtime") else None
        for session in sessions:
            if journal is not None:
                await journal.erase(tenant=caller.tenant_id, thread_id=session)
            await scope.erase_session(session)
            await self._files.delete_prefix(
                conversation_prefix(caller.tenant_id, caller.user_id, session) + "/"
            )
            await headers.erase_thread(caller.tenant_id, session)
        await self._pins.forget(caller.tenant_id, caller.user_id, PIN_KIND, agent_id)
        await self._store.delete(caller.tenant_id, caller.user_id, agent_id)

    # ── picture and pin ─────────────────────────────────────────────────────
    async def set_avatar(self, caller: Caller, agent_id: str, data: bytes) -> AgentOut:
        profile = await self.get_owned(caller, agent_id)
        key = await self._avatars.replace(caller, profile.workspace_id, profile.avatar_key, data)
        profile = profile.model_copy(update={"avatar_key": key})
        await self._store.update(profile)
        return await self._one(caller, profile)

    async def clear_avatar(self, caller: Caller, agent_id: str) -> AgentOut:
        profile = await self.get_owned(caller, agent_id)
        await self._avatars.remove(profile.avatar_key)
        profile = profile.model_copy(update={"avatar_key": None})
        await self._store.update(profile)
        return await self._one(caller, profile)

    async def set_pinned(self, caller: Caller, agent_id: str, pinned: bool) -> AgentOut:
        profile = await self.get_owned(caller, agent_id)
        await self._pins.set_pinned(caller, PIN_KIND, agent_id, pinned)
        return await self._one(caller, profile)

    # ── tools and contacts ──────────────────────────────────────────────────
    def tools(self) -> ToolList:
        return ToolList(
            items=[
                ToolInfo(name=n, description=d[:200]) for n, d in sorted(self.known_tools().items())
            ]
        )

    async def get_contacts(self, caller: Caller, agent_id: str) -> ContactList:
        await self.get_owned(caller, agent_id)
        return await self._contact_list(caller, agent_id)

    async def _contact_list(self, caller: Caller, agent_id: str) -> ContactList:
        return ContactList(
            items=[
                ContactOut(agent_id=a.id, name=a.name, role=a.role, note=note)
                for a, note in await self._store.contacts(caller.tenant_id, agent_id)
            ]
        )

    async def put_contacts(
        self, caller: Caller, agent_id: str, contacts: list[ContactIn]
    ) -> ContactList:
        """Replace the agents `agent_id` may message directly. Only the caller's own agents, never itself."""
        profile = await self.get_owned(caller, agent_id)
        wanted: dict[str, str] = {}
        for contact in contacts:
            if contact.agent_id == agent_id:
                continue
            await self.get_owned(caller, contact.agent_id)
            wanted[contact.agent_id] = contact.note
        await self._store.set_contacts(caller.tenant_id, agent_id, wanted)
        for hook in self.hooks.changed:  # the agent knows its contacts by name
            await hook(profile)
        return await self._contact_list(caller, agent_id)

    async def contacts_for(self, caller: Caller, agent_id: str) -> list[AgentRef]:
        """The agents `agent_id` may message: its contacts, and only those. An agent is not handed the whole roster."""
        return [
            AgentRef(a.id, a.name, a.role, note)
            for a, note in await self._store.contacts(caller.tenant_id, agent_id)
            if a.user_id == caller.user_id
        ]

    async def other_agents(self, caller: Caller, exclude_id: str | None = None) -> list[AgentRef]:
        """The user's agents that can be asked, besides the one asking."""
        return [
            AgentRef(a.id, a.name, a.role)
            for a in await self._store.list(caller.tenant_id, caller.user_id)
            if a.id != exclude_id
        ]

    def ask_agent_tool(
        self,
        caller: Caller,
        others: list[AgentRef],
        name_of: Callable[[object], str],
        run_delegate: RunDelegate,
        *,
        asker: str | None = None,
    ) -> AskAgentTool:
        """The `ask_agent` tool for one message. `run_delegate(caller, profile, question) -> answer` is the caller's
        runner (it must not hand the delegate this tool). With `asker` (the asking agent's id) what is said is kept
        as their pair. `name_of` is accepted for symmetry with `narrow_tools` and unused: the tool names itself."""

        async def resolve(agent_id: str) -> AgentProfile | None:
            profile = await self._store.published(caller.tenant_id, caller.user_id, agent_id)
            return (
                profile.model_copy(update={"limits": await self.effective_limits(profile)})
                if profile
                else None
            )

        async def record(
            target: str,
            speaker: str,
            text: str,
            part: str,
            status: str,
            delegation: str,
            asked: bool,
        ) -> None:
            assert asker is not None
            pair = await self.pairs.get_or_create(caller.tenant_id, caller.user_id, asker, target)
            await self.pairs.record(
                pair,
                speaker=speaker,
                text=text,
                thread_id=delegation,
                part=part,
                status=status,
                asked=asked,
            )

        return AskAgentTool(
            caller, others, run_delegate, resolve, asker=asker, record=record if asker else None
        )

    # ── member assembly ─────────────────────────────────────────────────────
    def build_member(
        self,
        caller: Caller,
        profile: AgentProfile,
        *,
        tools: list[Tool],
        name_of: Callable[[Tool], str],
        base_instructions: str = "",
        extra_instructions: str = "",
        drives: Sequence[Drive] = (),
        extra_tools: Sequence[Tool] = (),
        session_id: str,
        name: str,
        channel: object = None,
        drop_tools: tuple[str, ...] = (),
        wrap_summarizer: Callable[[object, object], object] | None = None,
        **options: object,
    ) -> ReActAgent:
        """The agent for `profile` (unregistered): its role, permitted tools plus `extra_tools`, its own model, keeping
        its conversation under `session_id`. With a `ChannelMemberConfig` as `channel` it is an agent that lives in
        channels. `options` go to `create_assistant_agent` (middleware, approval_required_risk…)."""
        from loamz.runtime.kernel.agents.factory import create_assistant_agent

        llm = self._c.settings.llm
        wanted = profile.model or llm.model
        model = resolve_model_for_available_credentials(
            wanted, api_keys=llm.api_keys(), fallback_models=[llm.model]
        )
        allowed = narrow_tools([t for t in tools if name_of(t) not in drop_tools], profile, name_of)
        chat = self._c.settings.chat
        history = self._agent_store.tenant(profile.tenant_id).threads
        # Every agent can look back through its own conversation, and a long one is summarized rather than cut.
        recall, summarizer = self._c.conversation_memory(history, session_id, model)
        if wrap_summarizer is not None:
            summarizer = wrap_summarizer(summarizer, history)
        return create_assistant_agent(
            model_client=self._c.chat_model(model),
            summarizer=summarizer,
            tools=[*allowed, *extra_tools, recall],
            system_instructions=base_instructions
            + instructions_block(profile, drives)
            + extra_instructions,
            history=history,
            model_context_window=chat.context_window,
            max_iterations=chat.max_iterations,
            name=name,
            session_id=session_id,
            channel=channel,
            **self.runtime_options(profile),
            **options,
        )

    # ── views ───────────────────────────────────────────────────────────────
    async def view_chats(
        self,
        caller: Caller,
        agent_id: str,
        *,
        q: str = "",
        kind: str = "all",
        before: datetime | None = None,
        limit: int = 30,
    ) -> ViewChats:
        agent = await self.get_owned(caller, agent_id)
        rows: list[ViewChat] = []
        if kind in ("all", "agents"):
            before_ts = before.timestamp() if before else None
            pair_list = await self.pairs.of_agent(
                caller.tenant_id, caller.user_id, agent.id, q=q, before=before_ts, limit=limit
            )
            for pair, other_name, other_avatar in pair_list:
                rows.append(
                    ViewChat(
                        key=f"pair-{pair.id}",
                        kind="agent",
                        id=str(pair.id),
                        name=other_name,
                        avatar=other_avatar,
                        preview=pair.last_text,
                        last_sender=pair.last_sender,
                        at=datetime.fromtimestamp(pair.last_at, UTC) if pair.last_at else None,
                        count=pair.exchanges,
                    )
                )
        if kind in ("all", "you") and not q:
            thread = await self._main_thread(caller, agent.id)
            if thread is not None:
                activity = self.activity()
                last = await activity.last_word(thread.id)
                rows.insert(
                    0,
                    ViewChat(
                        key="you",
                        kind="you",
                        id=thread.id,
                        name=caller.name or "You",
                        preview=last.text if last else "",
                        at=last.at if last else None,
                    ),
                )
        return ViewChats(items=rows[:limit])

    async def view_messages(
        self,
        caller: Caller,
        agent_id: str,
        key: str,
        *,
        before: int | None = None,
        limit: int = 50,
    ) -> ViewMessages:
        agent = await self.get_owned(caller, agent_id)
        if key == "you":
            thread = await self._main_thread(caller, agent.id)
            if thread is None:
                return ViewMessages(items=[])
            activity = self.activity()
            said = await activity.said(thread.id)
            return ViewMessages(
                items=[
                    ViewMessage(
                        seq=i,
                        sender=s.role,
                        text=s.text,
                        at=s.at,
                    )
                    for i, s in enumerate(said)
                ]
            )
        if key.startswith("pair-"):
            pair_id = key.removeprefix("pair-")
            pair = await self.pairs.pair_for(caller.tenant_id, caller.user_id, agent.id, pair_id)
            if pair is None:
                raise NotFoundError("Chat not found")
            channel_store = self._c.get(channels)
            entries = (
                await channel_store.channel_last(pair.channel, limit)
                if before is None
                else await channel_store.channel_read_before(pair.channel, before, limit)
            )
            return ViewMessages(
                items=[
                    ViewMessage(
                        seq=e.seq,
                        sender=str(e.sender.id if e.sender else ""),
                        text=e.text or "",
                        at=e.created_at,
                        data=dict(e.data or {}),
                    )
                    for e in entries
                ]
            )
        raise NotFoundError(f"Unknown chat key '{key}'")

    # ── erasure ─────────────────────────────────────────────────────────────
    async def erase(self, tenant_id: str, user_id: str | None = None) -> int:
        """Remove a user's (or the tenant's) agents with contacts, pairs and pins."""
        removed = await self.pairs.erase(tenant_id, user_id)
        removed += await self._pins.erase(tenant_id, user_id)
        return removed + await self._store.erase(tenant_id, user_id)


def agents(container: Container) -> AgentsService:
    return AgentsService(
        container,
        AgentsStore(container.database),
        container.get(pins),
        container.get(pairs),
        container.get(avatars),
        container.get(agent_hooks),
        container.get(tool_catalog),
    )
