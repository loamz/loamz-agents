"""Settings: the only place configuration is read. One typed tree, environment variables `LOAMZ_AGENTS_<SECTION>__<NAME>`.

    LOAMZ_AGENTS_DATABASE__URL=postgresql://…      (unset: SQLite in LOAMZ_AGENTS_DATABASE__PATH)
    LOAMZ_AGENTS_OIDC__ISSUER=https://id.example.com/realms/loamz

`.env.example`, the compose environment and the Helm values schema are generated from this model
(`loamz-agents settings export`), so they cannot drift from what the code reads.
"""

from __future__ import annotations

from pydantic import BaseModel, Field, model_validator
from pydantic_settings import BaseSettings, SettingsConfigDict


class DatabaseSettings(BaseModel):
    url: str = Field(
        default="", description="PostgreSQL DSN. Empty: an embedded SQLite file at `path`."
    )
    path: str = Field(
        default="./.loamz/agents.db", description="SQLite file used when `url` is empty."
    )
    schema_name: str = Field(
        default="loamz_agents", description="PostgreSQL schema holding the agent tables."
    )
    pool_min: int = Field(default=2, ge=1)
    pool_max: int = Field(default=10, ge=1)

    @model_validator(mode="before")
    @classmethod
    def _fallback_env(cls, data: object) -> object:
        if isinstance(data, dict) and not data.get("url"):
            import os

            url = os.environ.get("DATABASE_URL") or os.environ.get("ASYNC_DATABASE_URL")
            if url:
                data["url"] = url
        return data


class OidcSettings(BaseModel):
    issuer: str = Field(
        default="", description="Keycloak realm issuer; empty disables sign-in (local use only)."
    )
    audience: str = Field(default="loamz-agents")
    insecure_http: bool = Field(
        default=False, description="Allow plain http to the issuer (a private network)."
    )
    personal_tenant: str = Field(
        default="",
        description="Tenant for tokens that name no organization (personal accounts, as in Loamz Chat); empty refuses them.",
    )

    @model_validator(mode="before")
    @classmethod
    def _fallback_env(cls, data: object) -> object:
        if isinstance(data, dict):
            import os

            if not data.get("issuer") and os.environ.get("OIDC_ISSUER"):
                data["issuer"] = os.environ["OIDC_ISSUER"]
            if (
                not data.get("audience") or data.get("audience") == "loamz-agents"
            ) and os.environ.get("OIDC_AUDIENCE"):
                data["audience"] = os.environ["OIDC_AUDIENCE"]
            if not data.get("insecure_http") and os.environ.get("OIDC_INSECURE_HTTP") in (
                "true",
                "1",
                "yes",
            ):
                data["insecure_http"] = True
        return data


class LlmSettings(BaseModel):
    model: str = Field(
        default="gpt-4o-mini",
        description="Default chat model, `provider/model` or a bare name the provider is detected from.",
    )
    embedding_model: str = Field(default="text-embedding-3-small")
    openai_api_key: str = Field(default="", description="Also used by OpenAI-compatible servers.")
    openai_base_url: str = Field(
        default="", description="An OpenAI-compatible endpoint (vLLM, Ollama…)."
    )
    anthropic_api_key: str = ""
    gemini_api_key: str = ""
    groq_api_key: str = ""
    openrouter_api_key: str = ""
    nvidia_api_key: str = ""
    drafts_per_10_minutes: int = Field(
        default=5,
        ge=1,
        description="How many times one person may ask to have an agent written for them within ten minutes (each asks the model).",
    )
    drafts_per_day: int = Field(
        default=30, ge=1, description="The same, in a day (UTC): a cap on what drafting can cost."
    )

    @model_validator(mode="before")
    @classmethod
    def _fallback_env(cls, data: object) -> object:
        if isinstance(data, dict):
            import os

            if (not data.get("model") or data.get("model") == "gpt-4o-mini") and os.environ.get(
                "CHAT_MODEL"
            ):
                data["model"] = os.environ["CHAT_MODEL"]
            for key, env in [
                ("openai_api_key", "OPENAI_API_KEY"),
                ("anthropic_api_key", "ANTHROPIC_API_KEY"),
                ("gemini_api_key", "GEMINI_API_KEY"),
                ("openrouter_api_key", "OPENROUTER_API_KEY"),
            ]:
                if not data.get(key) and os.environ.get(env):
                    data[key] = os.environ[env]
        return data

    def api_keys(self) -> dict[str, str]:
        """Provider name -> key, as `providers.llm.create_model_client(..., api_keys=…)` takes them."""
        return {
            "openai": self.openai_api_key,
            "anthropic": self.anthropic_api_key,
            "google": self.gemini_api_key,
            "groq": self.groq_api_key,
            "openrouter": self.openrouter_api_key,
            "nvidia": self.nvidia_api_key,
        }


class RedisSettings(BaseModel):
    url: str = Field(
        default="", description="Redis for the event bus between roles; empty: an in-process bus."
    )

    @model_validator(mode="before")
    @classmethod
    def _fallback_env(cls, data: object) -> object:
        if isinstance(data, dict) and not data.get("url"):
            import os

            url = os.environ.get("REDIS_URL")
            if url:
                data["url"] = url
        return data


class TelemetrySettings(BaseModel):
    capture_content: bool = Field(
        default=False,
        description="Put prompt, response and tool text on spans (telemetry is not erased with a tenant).",
    )


class HttpSettings(BaseModel):
    cors_origins: list[str] = Field(default_factory=list)
    frontend_url: str = Field(
        default="http://127.0.0.1:5173",
        description="The address of the Loamz Chat app: links in notifications and e-mails, and where connector sign-in sends people back to.",
    )
    public_url: str = Field(
        default="http://127.0.0.1:8010",
        description="This server's public address, with any path prefix (for example https://chat.loamz.com/agents-api). "
        "Connector sign-in sends people back to `<public_url>/api/v1/connections/callback`.",
    )

    @model_validator(mode="before")
    @classmethod
    def _fallback_env(cls, data: object) -> object:
        if isinstance(data, dict) and (
            not data.get("frontend_url") or data.get("frontend_url") == "http://127.0.0.1:5173"
        ):
            import os

            url = os.environ.get("FRONTEND_URL")
            if url:
                data["frontend_url"] = url
        return data


class FilesSettings(BaseModel):
    path: str = Field(
        default="./.loamz/files",
        description="Folder holding file bytes when no data service is configured.",
    )
    max_upload_bytes: int = Field(default=200 * 1024 * 1024, ge=1)
    user_quota_bytes: int = Field(default=1024**3, ge=0, description="Per user; 0 is unlimited.")
    user_delete_allowed: bool = True
    staging_ttl_minutes: float = Field(
        default=10.0,
        description="An upload whose staging started but never finished is staged again once this old.",
    )


class ContextSettings(BaseModel):
    """How a long conversation stays inside the model's window: older messages are summarized, never deleted."""

    max_tokens: int = Field(
        default=128_000,
        ge=8_000,
        description="The most a request may carry, at most the model's own window (newer models take far more; this caps what a long conversation costs).",
    )
    output_reserve: int = Field(default=8_000, ge=0, description="Tokens kept free for the reply.")
    trigger_ratio: float = Field(
        default=0.8,
        gt=0,
        le=1,
        description="Summarize once a request would reach this share of the budget.",
    )
    tail_ratio: float = Field(
        default=0.2,
        gt=0,
        lt=1,
        description="The share of the budget kept word for word after a summary.",
    )
    min_tail_turns: int = Field(
        default=6, ge=1, description="Fewest recent turns kept word for word."
    )
    rebuild_every: int = Field(
        default=3,
        ge=2,
        description="Every this many summaries, make it again from the original messages so nothing is lost for good.",
    )
    summary_model: str = Field(
        default="", description="The model that writes summaries; empty: the agent's own."
    )
    idle_minutes: int = Field(
        default=30,
        ge=0,
        description="A long conversation idle this long is summarized in the background (its provider cache is cold by then). 0 turns it off.",
    )
    idle_ratio: float = Field(
        default=0.5,
        gt=0,
        le=1,
        description="How full the budget must be for an idle conversation to be worth a background summary.",
    )
    sweep_seconds: int = Field(
        default=300,
        ge=10,
        description="How often the background pass looks for idle conversations.",
    )


class ChatSettings(BaseModel):
    context_window: int = Field(
        default=200,
        ge=1,
        description="The most messages the model is shown: a safety limit. A conversation is summarized long before it (see `context`).",
    )
    max_iterations: int = Field(default=30, ge=1)
    max_concurrent_runs: int = Field(
        default=10, ge=1, description="Runs one worker executes at once."
    )
    disable_tool_approvals: bool = False
    attachment_pdf_max_chars: int = 20000
    knowledge_base: str = Field(
        default="default", description="The knowledge base the chat `knowledge` tool searches."
    )
    group_triage_model: str = Field(
        default="",
        description="Small model an agent in a group uses for its quick look at a message not for it; empty: the chat model.",
    )


class AudioSettings(BaseModel):
    stt_model: str = "whisper-1"
    tts_model: str = "local/kokoro-82m"
    tts_voice: str = "Kore"
    realtime_model: str = "gpt-4o-realtime-preview-2024-12-17"
    realtime_voice: str = "coral"


class DocumentSettings(BaseModel):
    max_pages: int = 300
    max_mb: int = 5
    summary_enabled: bool = True
    summary_model: str = Field(default="", description="Empty: the chat model.")
    summary_concurrency: int = 4
    summary_timeout_s: int = 180
    summary_daily_tokens: int = Field(
        default=5_000_000, description="Per tenant per day; 0 is no cap."
    )
    daily_doc_limit: int = 20
    daily_upload_attempt_limit: int = 100


class NotificationSettings(BaseModel):
    resend_api_key: str = Field(
        default="", description="With no key nothing is e-mailed; the in-app notice is still made."
    )
    from_email: str = "Assistant <notifications@localhost>"


class SchedulerSettings(BaseModel):
    catch_up: bool = Field(
        default=True,
        description="On start, run once each scheduled task whose firing came due while the server was down.",
    )


class RateLimitSettings(BaseModel):
    enabled: bool = True
    authed_rpm: int = 60
    anon_rpm: int = 5
    window_seconds: int = 60
    user_daily_messages: int = Field(
        default=100,
        ge=0,
        description="Chat turns one person may start per day (0: no limit). The model is the one cost that grows with use, so this "
        "is the first line of spend control; a plan's tenant limit (entitlements) applies on top.",
    )
    fail_open: bool = Field(
        default=False, description="Allow traffic when the counters are unavailable (dev only)."
    )


class SafetySettings(BaseModel):
    text_guard: bool = True
    text_threshold: float = 0.9
    image_nsfw_threshold: float = 0.5
    image_nsfl_threshold: float = 0.3


class DataSettings(BaseModel):
    """Loamz Data: where files are kept, and how agents reach governed data for the person they act for."""

    url: str = Field(
        default="",
        description="Loamz Data API address. Empty: files live in a local folder (`files.path`).",
    )
    audience: str = Field(
        default="loamz-data", description="The audience a credential for Loamz Data is issued for."
    )
    workspace: str = Field(
        default="",
        description="The Loamz Data workspace agents query, when a person's context names none (`loamz.data/workspace`).",
    )
    trace_experiments: dict[str, str] = Field(
        default_factory=dict,
        description="Workspace ID to MLflow experiment ID for turn tracing. Empty disables export.",
    )
    trace_content: bool = Field(
        default=False, description="Include bounded prompt and answer text in exported traces."
    )
    exchange_client_id: str = Field(
        default="",
        description="This server's own client at the identity provider: it exchanges a person's token for one for Loamz Data.",
    )
    exchange_client_secret_file: str = Field(
        default="", description="A file holding that client's secret."
    )


class ToolServerSettings(BaseModel):
    name: str = Field(
        description="Lower-case letters, digits and underscores. Prefixes every tool: `<name>__<tool>`."
    )
    url: str = Field(description="The MCP server's SSE endpoint, e.g. http://solutions:8765/sse.")
    token: str = Field(default="", description="Sent as a bearer token.")
    safe_tools: list[str] = Field(
        default_factory=list,
        description="Server-side names of tools that only read: they run without approval. Every other tool needs a person's approval.",
    )
    timeout: float = Field(default=30.0, gt=0, description="Seconds to connect.")
    call_timeout: float = Field(default=120.0, gt=0, description="Seconds for one tool call.")


class ToolsSettings(BaseModel):
    """Tool servers the operator connects to this deployment (MCP over SSE). Agents get a server's tools only when their
    `allowed_tools` names them, and anything not listed in `safe_tools` waits for a person's approval."""

    servers: list[ToolServerSettings] = Field(default_factory=list)
    refresh_seconds: float = Field(
        default=60.0, gt=0, description="How often to re-discover tools and reconnect."
    )


class ProductsSettings(BaseModel):
    """The Loamz products whose tools agents may use, from the product registry (loamz-deploy `products/`, exported with
    `validate.py --export-agents`). Unset: only the tools built into this server."""

    file: str = Field(
        default="", description="Path of the exported registry (JSON). Empty: no registry products."
    )
    refresh_seconds: float = Field(
        default=300.0, gt=0, description="How often a product's tools manifest is read again."
    )


class SandboxSettings(BaseModel):
    runtime: str = Field(default="nsjail", description="nsjail | k8s | inprocess (tests only)")
    network_policy: str = "deny"
    timeout_seconds: int = 60
    memory_bytes: int = 2 * 1024**3
    scratch_root: str = ""
    python: str = ""
    runtime_class: str = ""
    workspace_pvc_claim: str = ""

    @model_validator(mode="before")
    @classmethod
    def _fallback_env(cls, data: object) -> object:
        if isinstance(data, dict) and (not data.get("runtime") or data.get("runtime") == "nsjail"):
            import os

            runtime = os.environ.get("SANDBOX_RUNTIME")
            if runtime:
                data["runtime"] = runtime
        return data


class CodeInterpreterSettings(BaseModel):
    backend: str = Field(default="local", description="local | loamz-data")
    schema_name: str = Field(
        default="main.agents",
        alias="schema",
        description="The schema for agent files in Loamz Data (default main.agents).",
    )
    url: str = Field(
        default="",
        description="Loamz Data API address. If empty, falls back to settings.data.url.",
    )
    timeout_seconds: int = Field(default=60, ge=1, le=300)
    memory_mb: int = Field(default=2048, ge=128)
    cpu_millis: int = Field(default=1000, ge=100)

    @property
    def schema(self) -> str:
        return self.schema_name


class PushSettings(BaseModel):
    vapid_public_key: str = ""
    vapid_private_key: str = ""
    contact: str = "mailto:admin@example.invalid"


class SealingSettings(BaseModel):
    """Keys that seal chat content and stored tokens in the database. Empty keeps them readable there (development only)."""

    keys: dict[str, str] = Field(default_factory=dict)
    primary: str = ""
    require_keys: bool = False
    """Refuse to start without a key, instead of keeping content and tokens readable in the database. Set it wherever real data is held."""


class DirectorySettings(BaseModel):
    url: str = ""
    realm: str = "loamz"
    client_id: str = "loamz-directory"
    client_secret: str = ""


class Settings(BaseSettings):
    model_config = SettingsConfigDict(
        env_prefix="LOAMZ_AGENTS_", env_nested_delimiter="__", env_file=".env", extra="ignore"
    )

    database: DatabaseSettings = Field(default_factory=DatabaseSettings)
    oidc: OidcSettings = Field(default_factory=OidcSettings)
    directory: DirectorySettings = Field(default_factory=DirectorySettings)
    push: PushSettings = Field(default_factory=PushSettings)
    sealing: SealingSettings = Field(default_factory=SealingSettings)
    http: HttpSettings = Field(default_factory=HttpSettings)
    llm: LlmSettings = Field(default_factory=LlmSettings)
    redis: RedisSettings = Field(default_factory=RedisSettings)
    files: FilesSettings = Field(default_factory=FilesSettings)
    chat: ChatSettings = Field(default_factory=ChatSettings)
    context: ContextSettings = Field(default_factory=ContextSettings)
    audio: AudioSettings = Field(default_factory=AudioSettings)
    documents: DocumentSettings = Field(default_factory=DocumentSettings)
    notifications: NotificationSettings = Field(default_factory=NotificationSettings)
    scheduler: SchedulerSettings = Field(default_factory=SchedulerSettings)
    rate_limit: RateLimitSettings = Field(default_factory=RateLimitSettings)
    safety: SafetySettings = Field(default_factory=SafetySettings)
    sandbox: SandboxSettings = Field(default_factory=SandboxSettings)
    code_interpreter: CodeInterpreterSettings = Field(default_factory=CodeInterpreterSettings)
    data: DataSettings = Field(default_factory=DataSettings)
    tools: ToolsSettings = Field(default_factory=ToolsSettings)
    products: ProductsSettings = Field(default_factory=ProductsSettings)
    telemetry: TelemetrySettings = Field(default_factory=TelemetrySettings)
    roles: list[str] = Field(
        default_factory=lambda: ["all"],
        description="Which feature roles this process serves (`all`, or a subset: microservices mode).",
    )
