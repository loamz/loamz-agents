from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime
from typing import Literal

from pydantic import BaseModel, ConfigDict, Field

from loamz.server.agents.features.directory.agents.looks import Look

MAX_AGENTS_PER_USER = 20
MAX_NAME_CHARS = 60


MAX_TOOL_ACCESS_NAMES = 200
ToolAccess = dict[str, dict[str, Literal["allow", "ask"]]]


class AgentLimits(BaseModel):
    """A run's ceilings. An agent may only reduce its workspace's limits."""

    max_steps: int = Field(default=20, ge=1, le=1000)
    max_cost_usd: float = Field(default=1.0, gt=0, le=10000, allow_inf_nan=False)
    tool_risk: Literal["safe", "high", "critical"] = "high"


class AgentIn(BaseModel):
    name: str = Field(min_length=1, max_length=MAX_NAME_CHARS)
    role: str = Field(default="", max_length=160)
    instructions: str = Field(default="", max_length=8000)
    allowed_tools: list[str] | None = Field(default_factory=list)
    """The built-in tools it may use. A new agent starts with none; `None` (every tool) is only for agents made before abilities."""
    abilities: list[str] = Field(default_factory=list, max_length=50)
    """Marketplace skills, tools and connectors this agent uses (by listing id). Only these reach its runs."""
    tool_access: ToolAccess = Field(default_factory=dict)
    """Which tools of each connector it may use, and how: `{connector id: {tool name: allow | ask}}`. A connector with no entry here
    offers every tool the person's own choices allow; one with an entry offers only the tools listed."""
    model: str | None = Field(default=None, max_length=120)
    """`provider/name`; `None`: the deployment's own."""
    look: Look | None = None
    """Its icon and colour, shown when it has no photo; `None`: its first letter."""
    data_workspace: str | None = Field(default=None, pattern=r"^[0-9a-f-]{8,64}$")
    risk_tier: Literal["low", "medium", "high"] = "low"
    limits: AgentLimits | None = None
    """The Loamz Data workspace this agent belongs to, set when it is made and never changed: its chats read that workspace's data
    and no other. `None`: an agent with no workspace of its own."""
    data_catalogs: list[str] = Field(default_factory=list, max_length=50)
    """The catalogs (their ids) of that workspace the agent may reach, as the person using it and never beyond what they may read.
    Empty: no data at all."""


class AgentPatch(BaseModel):
    name: str | None = Field(default=None, min_length=1, max_length=MAX_NAME_CHARS)
    role: str | None = Field(default=None, max_length=160)
    instructions: str | None = Field(default=None, max_length=8000)
    allowed_tools: list[str] | None = None
    all_tools: bool = False
    """`allowed_tools: null` is "leave as it is", so going back to every tool needs its own flag."""
    abilities: list[str] | None = Field(default=None, max_length=50)
    tool_access: ToolAccess | None = None
    model: str | None = Field(default=None, max_length=120)
    data_catalogs: list[str] | None = Field(default=None, max_length=50)
    default_model: bool = False
    """Likewise `model: null` leaves it as it is, so going back to the deployment's own needs a flag."""
    look: Look | None = None
    clear_look: bool = False
    risk_tier: Literal["low", "medium", "high"] | None = None
    limits: AgentLimits | None = None
    """Likewise `look: null` leaves it as it is, so going back to its first letter needs a flag."""


class AgentProfile(BaseModel):
    """An agent's saved definition as plain values: what anything that builds the agent (a chat, a delegation,
    a group member) needs, with no request attached."""

    model_config = ConfigDict(frozen=True)

    id: str
    tenant_id: str
    user_id: str
    name: str
    role: str = ""
    instructions: str = ""
    allowed_tools: tuple[str, ...] | None = None
    abilities: tuple[str, ...] = ()
    """Marketplace listing ids (skills, tools, connectors) this agent uses."""
    tool_access: dict[str, dict[str, str]] = Field(default_factory=dict)
    """Per connector, the tools this agent may use (see `AgentIn.tool_access`)."""
    model: str | None = None
    avatar_key: str | None = None
    look: Look | None = None
    data_workspace: str | None = None
    data_catalogs: tuple[str, ...] = ()
    status: Literal["draft", "published", "retired"] = "draft"
    published_version: int | None = None
    risk_tier: Literal["low", "medium", "high"] = "low"
    limits: AgentLimits | None = None
    created_at: float = 0.0

    @property
    def workspace_id(self) -> str:
        """The id this agent's files are keyed by (the path segment where a conversation's id would be)."""
        return f"dot-{self.id}"


class AgentOut(BaseModel):
    id: str
    name: str
    role: str
    instructions: str
    allowed_tools: list[str] | None = None
    abilities: list[str] = Field(default_factory=list)
    tool_access: dict[str, dict[str, str]] = Field(default_factory=dict)
    workspace_id: str
    data_workspace: str | None = None
    data_catalogs: list[str] = Field(default_factory=list)
    owner: str = ""
    status: Literal["draft", "published", "retired"] = "draft"
    published_version: int | None = None
    risk_tier: Literal["low", "medium", "high"] = "low"
    limits: AgentLimits | None = None
    created_at: datetime
    thread_id: str | None = None
    """The agent's one conversation (absent until it is first opened)."""
    last_active: datetime | None = None
    """When that conversation last moved: never the thread's own time, opening a chat is not a message."""
    last_message: str | None = None
    working: bool = False
    avatar: str | None = None
    look: Look | None = None
    pinned_at: datetime | None = None
    model: str | None = None
    sees: bool | None = None
    """Whether its own model reads pictures (`None` while it uses the deployment's)."""


class AgentList(BaseModel):
    items: list[AgentOut]


class ThreadRef(BaseModel):
    id: str


class ToolInfo(BaseModel):
    name: str
    description: str = ""


class ToolList(BaseModel):
    items: list[ToolInfo]


class ContactIn(BaseModel):
    agent_id: str
    note: str = Field(default="", max_length=300)


class ContactsIn(BaseModel):
    contacts: list[ContactIn]


class ContactOut(BaseModel):
    agent_id: str
    name: str
    role: str
    note: str


class ContactList(BaseModel):
    items: list[ContactOut]


class ViewChat(BaseModel):
    key: str
    kind: str
    id: str
    name: str
    avatar: str | None = None
    preview: str = ""
    last_sender: str | None = None
    at: datetime | None = None
    count: int = 0


class ViewChats(BaseModel):
    items: list[ViewChat]
    next: datetime | None = None


class ViewMessage(BaseModel):
    seq: int
    sender: str
    text: str
    at: datetime
    data: dict[str, object] = Field(default_factory=dict)


class ViewMessages(BaseModel):
    items: list[ViewMessage]


@dataclass(frozen=True, slots=True)
class Drive:
    """One group's shared folder as an agent's code sees it."""

    label: str
    """The folder: /groups/<label>."""
    group: str
    """The group's name, as people know it."""
    workspace_id: str
    """`group-<id>`."""


def files_instructions(drives: tuple[Drive, ...] | list[Drive]) -> str:
    """Tell the model where its files are."""
    lines = [
        "Your files: /workspace is your own folder. What you save there stays between all your conversations, "
        "and only you can see it."
    ]
    if drives:
        lines.append(
            "Each group you belong to has a shared folder that everyone in it can read and write: "
            "the same files for all of them."
        )
        lines += [f'  /groups/{d.label} - the group "{d.group}"' for d in drives]
        lines.append(
            "What the user shares in a group is saved in its uploads/ folder. "
            "Use the code tool to read, edit or make files in any of these."
        )
    return "\n".join(lines)
