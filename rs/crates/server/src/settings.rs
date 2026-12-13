//! Everything the server itself is told when it starts, declared in one place; add-ons declare their own. Each setting is a flag and an
//! environment variable (`--listen`, `LOAMZ_AGENTS_LISTEN`); run `loamz-agents serve --help` for the list. An empty value counts as not
//! set.
//!
//! A secret is `NAME`, or the contents of the file `NAME_FILE` points at: a mounted secret does not show in the process's environment or
//! in `docker inspect`.

mod read;

use std::path::PathBuf;

use clap::Args;

pub use loamz_agents_integration::settings::SettingsError;
pub use read::VoiceNames;

#[derive(Args)]
pub struct Settings {
    /// Where to listen. Default 127.0.0.1:8001.
    #[arg(long, env = "LOAMZ_AGENTS_LISTEN", help_heading = "Server")]
    listen: Option<String>,
    /// Where the other servers on the same database reach this one, such as `http://10.0.0.5:8001`. Needed only when there are several.
    #[arg(long, env = "LOAMZ_AGENTS_ADDRESS", help_heading = "Server")]
    address: Option<String>,
    /// How many conversations are answered at once.
    #[arg(
        long,
        env = "LOAMZ_AGENTS_CHAT_PLACES",
        default_value_t = 60,
        help_heading = "Server"
    )]
    chat_places: usize,
    /// How many agents work by themselves at once.
    #[arg(
        long,
        env = "LOAMZ_AGENTS_BACKGROUND_PLACES",
        default_value_t = 40,
        help_heading = "Server"
    )]
    background_places: usize,
    /// `sqlite:path?mode=rwc` or `postgres://...`.
    #[arg(
        long,
        env = "LOAMZ_AGENTS_DATABASE_URL",
        hide_env_values = true,
        help_heading = "Server"
    )]
    database_url: Option<String>,
    /// A file holding the database URL.
    #[arg(long, env = "LOAMZ_AGENTS_DATABASE_URL_FILE", help_heading = "Server")]
    database_url_file: Option<PathBuf>,

    /// The `OpenID` provider, such as a `Keycloak` realm.
    #[arg(long, env = "LOAMZ_AGENTS_OIDC_ISSUER", help_heading = "Sign-in")]
    oidc_issuer: Option<String>,
    /// The token audience. Default loamz-agents.
    #[arg(long, env = "LOAMZ_AGENTS_OIDC_AUDIENCE", help_heading = "Sign-in")]
    oidc_audience: Option<String>,
    /// The address this server reaches the provider at, when it is not the one people use.
    #[arg(
        long,
        env = "LOAMZ_AGENTS_OIDC_DISCOVERY_URL",
        help_heading = "Sign-in"
    )]
    oidc_discovery_url: Option<String>,

    /// The model provider's key.
    #[arg(
        long,
        env = "LOAMZ_AGENTS_OPENAI_API_KEY",
        hide_env_values = true,
        help_heading = "Models"
    )]
    openai_api_key: Option<String>,
    /// A file holding the model provider's key.
    #[arg(
        long,
        env = "LOAMZ_AGENTS_OPENAI_API_KEY_FILE",
        help_heading = "Models"
    )]
    openai_api_key_file: Option<PathBuf>,
    /// The model provider's address; it must speak the `OpenAI` Responses API. Default <https://api.openai.com>.
    #[arg(long, env = "LOAMZ_AGENTS_OPENAI_BASE_URL", help_heading = "Models")]
    openai_base_url: Option<String>,
    /// The chat model. Default gpt-5.4-mini.
    #[arg(long, env = "LOAMZ_AGENTS_MODEL", help_heading = "Models")]
    model: Option<String>,
    /// How many tokens the chat model can be shown. A conversation that comes near it is summarised. Set it to what a local model has.
    #[arg(
        long,
        env = "LOAMZ_AGENTS_MODEL_CONTEXT",
        default_value_t = 128_000,
        help_heading = "Models"
    )]
    model_context: usize,
    /// The embedding model. Default text-embedding-3-small. Vectors of different models are never compared, so changing it means indexing again.
    #[arg(long, env = "LOAMZ_AGENTS_EMBEDDING_MODEL", help_heading = "Models")]
    embedding_model: Option<String>,
    /// A local server that speaks /v1/embeddings, instead of the provider.
    #[arg(long, env = "LOAMZ_AGENTS_EMBEDDING_BASE_URL", help_heading = "Models")]
    embedding_base_url: Option<String>,
    #[arg(
        long,
        env = "LOAMZ_AGENTS_EMBEDDING_API_KEY",
        hide_env_values = true,
        help_heading = "Models"
    )]
    embedding_api_key: Option<String>,
    #[arg(
        long,
        env = "LOAMZ_AGENTS_EMBEDDING_API_KEY_FILE",
        help_heading = "Models"
    )]
    embedding_api_key_file: Option<PathBuf>,
    /// A local server for transcription and speech (live keys stay the provider's).
    #[arg(long, env = "LOAMZ_AGENTS_VOICE_BASE_URL", help_heading = "Models")]
    voice_base_url: Option<String>,
    #[arg(
        long,
        env = "LOAMZ_AGENTS_VOICE_API_KEY",
        hide_env_values = true,
        help_heading = "Models"
    )]
    voice_api_key: Option<String>,
    #[arg(long, env = "LOAMZ_AGENTS_VOICE_API_KEY_FILE", help_heading = "Models")]
    voice_api_key_file: Option<PathBuf>,
    #[arg(long, env = "LOAMZ_AGENTS_TRANSCRIBE_MODEL", help_heading = "Models")]
    transcribe_model: Option<String>,
    #[arg(long, env = "LOAMZ_AGENTS_SPEECH_MODEL", help_heading = "Models")]
    speech_model: Option<String>,
    #[arg(long, env = "LOAMZ_AGENTS_SPEECH_VOICE", help_heading = "Models")]
    speech_voice: Option<String>,
    #[arg(long, env = "LOAMZ_AGENTS_REALTIME_MODEL", help_heading = "Models")]
    realtime_model: Option<String>,
    #[arg(long, env = "LOAMZ_AGENTS_REALTIME_VOICE", help_heading = "Models")]
    realtime_voice: Option<String>,

    /// The subjects, comma separated, of the people who may create workspaces.
    #[arg(long, env = "LOAMZ_AGENTS_ADMINS", help_heading = "Workspaces")]
    admins: Option<String>,
    /// Where uploaded files are kept. Without it this server keeps none.
    #[arg(long, env = "LOAMZ_AGENTS_FILES_DIR", help_heading = "Workspaces")]
    files_dir: Option<PathBuf>,
    /// The most one workspace may keep in the files folder. Default 1 GiB.
    #[arg(
        long,
        env = "LOAMZ_AGENTS_FILES_QUOTA_BYTES",
        help_heading = "Workspaces"
    )]
    files_quota_bytes: Option<String>,

    /// The code interpreter's sandbox service.
    #[arg(long, env = "LOAMZ_AGENTS_SANDBOX_URL", help_heading = "Tools")]
    sandbox_url: Option<String>,
    /// Shared sandbox data root. Enables governed query files in conversations.
    #[arg(long, env = "LOAMZ_AGENTS_QUERY_FILES_DIR", help_heading = "Tools")]
    query_files_dir: Option<PathBuf>,
    /// The file holding the token the sandbox service reads too.
    #[arg(long, env = "LOAMZ_AGENTS_SANDBOX_TOKEN_FILE", help_heading = "Tools")]
    sandbox_token_file: Option<PathBuf>,
    /// `on` to give agents web fetch.
    #[arg(long, env = "LOAMZ_AGENTS_WEB", help_heading = "Tools")]
    web: Option<String>,
    /// `on` to let web fetch use plain http.
    #[arg(long, env = "LOAMZ_AGENTS_WEB_ALLOW_HTTP", help_heading = "Tools")]
    web_allow_http: Option<String>,
    /// `OpenBao`, where connection credentials are kept.
    #[arg(long, env = "LOAMZ_AGENTS_OPENBAO_ADDR", help_heading = "Vault")]
    openbao_addr: Option<String>,
    /// The secrets engine's mount. Default secret.
    #[arg(long, env = "LOAMZ_AGENTS_OPENBAO_MOUNT", help_heading = "Vault")]
    openbao_mount: Option<String>,
    #[arg(long, env = "LOAMZ_AGENTS_OPENBAO_TOKEN_FILE", help_heading = "Vault")]
    openbao_token_file: Option<PathBuf>,
    #[arg(long, env = "LOAMZ_AGENTS_OPENBAO_ROLE_ID", help_heading = "Vault")]
    openbao_role_id: Option<String>,
    #[arg(
        long,
        env = "LOAMZ_AGENTS_OPENBAO_SECRET_ID_FILE",
        help_heading = "Vault"
    )]
    openbao_secret_id_file: Option<PathBuf>,

    /// A folder holding the built console, which is then served.
    #[arg(long, env = "LOAMZ_AGENTS_CONSOLE_DIR", help_heading = "Console")]
    console_dir: Option<PathBuf>,
    /// The console's client in the provider. Default loamz-console.
    #[arg(long, env = "LOAMZ_AGENTS_CONSOLE_CLIENT_ID", help_heading = "Console")]
    console_client_id: Option<String>,
    /// The origins, comma separated, that may frame the console.
    #[arg(long, env = "LOAMZ_AGENTS_FRAME_ORIGINS", help_heading = "Console")]
    frame_origins: Option<String>,
    /// Sign-in providers that get a button of their own, comma separated, such as google,microsoft: each is the name of an identity
    /// provider in the sign-in service (an alias in Keycloak). Left out, there is one Sign in button, and the service shows its choices.
    #[arg(long, env = "LOAMZ_AGENTS_SIGN_IN_PROVIDERS", help_heading = "Console")]
    sign_in_providers: Option<String>,
}
