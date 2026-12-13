//! Everything the server is told when it starts, declared in one place. Each setting is a flag and an environment variable
//! (`--listen`, `LOAMZ_AGENTS_LISTEN`); run `loamz-agents serve --help` for the list. An empty value counts as not set.
//!
//! A secret is `NAME`, or the contents of the file `NAME_FILE` points at: a mounted secret does not show in the process's
//! environment or in `docker inspect`.

use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(name = "loamz-agents", version, about = "The Loamz Agents server")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Run the server.
    Serve(Box<Settings>),
    /// Print the API's `OpenAPI` document as YAML.
    Openapi,
}

/// Why a setting cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("{name} is not set ({hint})")]
    Missing {
        name: &'static str,
        hint: &'static str,
    },
    #[error(
        "set LOAMZ_AGENTS_DATA_URL to run with Loamz Data, or LOAMZ_AGENTS_ADMINS (the subjects who may create workspaces) to run without it"
    )]
    NoPlatform,
    #[error("{}: {source}", file.display())]
    Unreadable {
        file: PathBuf,
        source: std::io::Error,
    },
    #[error("{} is empty", .0.display())]
    Empty(PathBuf),
    #[error("{0} is a number of bytes")]
    NotBytes(&'static str),
}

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

    /// Run with Loamz Data at this address: workspaces and members are Data's.
    #[arg(long, env = "LOAMZ_AGENTS_DATA_URL", help_heading = "Platform")]
    data_url: Option<String>,
    /// Data's token audience. Default loamz-data.
    #[arg(long, env = "LOAMZ_AGENTS_DATA_AUDIENCE", help_heading = "Platform")]
    data_audience: Option<String>,
    /// The client this server exchanges a person's token with. Default loamz-agents.
    #[arg(
        long,
        env = "LOAMZ_AGENTS_EXCHANGE_CLIENT_ID",
        help_heading = "Platform"
    )]
    exchange_client_id: Option<String>,
    /// The file holding this server's client secret for token exchange.
    #[arg(
        long,
        env = "LOAMZ_AGENTS_EXCHANGE_CLIENT_SECRET_FILE",
        help_heading = "Platform"
    )]
    exchange_client_secret_file: Option<PathBuf>,
    /// Without Data: the subjects, comma separated, who may create workspaces.
    #[arg(long, env = "LOAMZ_AGENTS_ADMINS", help_heading = "Platform")]
    admins: Option<String>,
    /// Without Data: where uploaded files are kept.
    #[arg(long, env = "LOAMZ_AGENTS_FILES_DIR", help_heading = "Platform")]
    files_dir: Option<PathBuf>,
    /// The most one workspace may keep in the files folder. Default 1 GiB.
    #[arg(
        long,
        env = "LOAMZ_AGENTS_FILES_QUOTA_BYTES",
        help_heading = "Platform"
    )]
    files_quota_bytes: Option<String>,

    /// The code interpreter's sandbox service.
    #[arg(long, env = "LOAMZ_AGENTS_SANDBOX_URL", help_heading = "Tools")]
    sandbox_url: Option<String>,
    /// Shared sandbox data root. Enables governed query files in conversations.
    #[arg(long, env = "LOAMZ_AGENTS_QUERY_FILES_DIR", help_heading = "Tools")]
    pub(crate) query_files_dir: Option<PathBuf>,
    /// The file holding the token the sandbox service reads too.
    #[arg(long, env = "LOAMZ_AGENTS_SANDBOX_TOKEN_FILE", help_heading = "Tools")]
    sandbox_token_file: Option<PathBuf>,
    /// `on` to give agents web fetch.
    #[arg(long, env = "LOAMZ_AGENTS_WEB", help_heading = "Tools")]
    web: Option<String>,
    /// `on` to let web fetch use plain http.
    #[arg(long, env = "LOAMZ_AGENTS_WEB_ALLOW_HTTP", help_heading = "Tools")]
    web_allow_http: Option<String>,
    /// The web search key; with it, agents also get web search.
    #[arg(
        long,
        env = "LOAMZ_AGENTS_SEARCH_API_KEY",
        hide_env_values = true,
        help_heading = "Tools"
    )]
    search_api_key: Option<String>,
    #[arg(long, env = "LOAMZ_AGENTS_SEARCH_API_KEY_FILE", help_heading = "Tools")]
    search_api_key_file: Option<PathBuf>,
    /// The document reader service; without it knowledge imports read only text and Markdown.
    #[arg(long, env = "LOAMZ_AGENTS_READER_URL", help_heading = "Tools")]
    reader_url: Option<String>,
    #[arg(
        long,
        env = "LOAMZ_AGENTS_READER_TOKEN",
        hide_env_values = true,
        help_heading = "Tools"
    )]
    reader_token: Option<String>,
    #[arg(long, env = "LOAMZ_AGENTS_READER_TOKEN_FILE", help_heading = "Tools")]
    reader_token_file: Option<PathBuf>,
    /// The hosts, comma separated, that MCP connections may point at.
    #[arg(long, env = "LOAMZ_AGENTS_MCP_HOSTS", help_heading = "Tools")]
    mcp_hosts: Option<String>,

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
}

fn text(value: Option<&String>) -> Option<&str> {
    value.map(String::as_str).filter(|v| !v.is_empty())
}

fn file(value: Option<&PathBuf>) -> Option<&Path> {
    value
        .map(PathBuf::as_path)
        .filter(|p| !p.as_os_str().is_empty())
}

fn list(value: Option<&String>) -> Vec<String> {
    text(value)
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn required<'a>(
    value: Option<&'a String>,
    name: &'static str,
    hint: &'static str,
) -> Result<&'a str, SettingsError> {
    text(value).ok_or(SettingsError::Missing { name, hint })
}

/// A secret given directly or as a file; the file wins nothing: the direct value is used first.
fn secret(
    value: Option<&String>,
    from_file: Option<&PathBuf>,
) -> Result<Option<String>, SettingsError> {
    if let Some(value) = text(value) {
        return Ok(Some(value.to_owned()));
    }
    let Some(path) = file(from_file) else {
        return Ok(None);
    };
    let read = std::fs::read_to_string(path).map_err(|source| SettingsError::Unreadable {
        file: path.to_owned(),
        source,
    })?;
    let read = read.trim();
    if read.is_empty() {
        return Err(SettingsError::Empty(path.to_owned()));
    }
    Ok(Some(read.to_owned()))
}

/// What the voice features are told about the installation's models.
pub struct VoiceNames<'a> {
    pub transcribe: Option<&'a str>,
    pub speech: Option<&'a str>,
    pub speech_voice: Option<&'a str>,
    pub realtime: Option<&'a str>,
    pub realtime_voice: Option<&'a str>,
}

/// The client this server trades a person's token with at the sign-in provider.
pub struct ExchangeClient {
    pub id: String,
    pub secret: String,
}

impl Settings {
    #[must_use]
    pub fn listen(&self) -> &str {
        text(self.listen.as_ref()).unwrap_or("127.0.0.1:8001")
    }

    #[must_use]
    pub fn address(&self) -> &str {
        text(self.address.as_ref()).unwrap_or_default()
    }

    #[must_use]
    pub const fn model_context(&self) -> usize {
        self.model_context
    }

    /// At least one, or nobody would ever be answered.
    #[must_use]
    pub fn chat_places(&self) -> usize {
        self.chat_places.max(1)
    }

    #[must_use]
    pub fn background_places(&self) -> usize {
        self.background_places.max(1)
    }

    pub fn database_url(&self) -> Result<String, SettingsError> {
        secret(self.database_url.as_ref(), self.database_url_file.as_ref())?.ok_or(
            SettingsError::Missing {
                name: "LOAMZ_AGENTS_DATABASE_URL",
                hint: "sqlite:path?mode=rwc or postgres://..., or _FILE",
            },
        )
    }

    pub fn issuer(&self) -> Result<&str, SettingsError> {
        required(
            self.oidc_issuer.as_ref(),
            "LOAMZ_AGENTS_OIDC_ISSUER",
            "the OpenID provider, such as a `Keycloak` realm",
        )
    }

    #[must_use]
    pub fn audience(&self) -> &str {
        text(self.oidc_audience.as_ref()).unwrap_or("loamz-agents")
    }

    /// The address this server reaches the sign-in provider at.
    pub fn discovery_url(&self) -> Result<&str, SettingsError> {
        Ok(text(self.oidc_discovery_url.as_ref()).unwrap_or(self.issuer()?))
    }

    pub fn openai_key(&self) -> Result<String, SettingsError> {
        secret(
            self.openai_api_key.as_ref(),
            self.openai_api_key_file.as_ref(),
        )?
        .ok_or(SettingsError::Missing {
            name: "LOAMZ_AGENTS_OPENAI_API_KEY",
            hint: "or _FILE",
        })
    }

    #[must_use]
    pub fn openai_base(&self) -> &str {
        text(self.openai_base_url.as_ref()).unwrap_or("https://api.openai.com")
    }

    #[must_use]
    pub fn model(&self) -> &str {
        text(self.model.as_ref()).unwrap_or("gpt-5.4-mini")
    }

    #[must_use]
    pub fn embedding_model(&self) -> &str {
        text(self.embedding_model.as_ref()).unwrap_or("text-embedding-3-small")
    }

    #[must_use]
    pub fn embedding_base(&self) -> Option<&str> {
        text(self.embedding_base_url.as_ref())
    }

    pub fn embedding_key(&self) -> Result<Option<String>, SettingsError> {
        secret(
            self.embedding_api_key.as_ref(),
            self.embedding_api_key_file.as_ref(),
        )
    }

    #[must_use]
    pub fn voice_base(&self) -> Option<&str> {
        text(self.voice_base_url.as_ref())
    }

    pub fn voice_key(&self) -> Result<Option<String>, SettingsError> {
        secret(
            self.voice_api_key.as_ref(),
            self.voice_api_key_file.as_ref(),
        )
    }

    #[must_use]
    pub fn voice_names(&self) -> VoiceNames<'_> {
        VoiceNames {
            transcribe: text(self.transcribe_model.as_ref()),
            speech: text(self.speech_model.as_ref()),
            speech_voice: text(self.speech_voice.as_ref()),
            realtime: text(self.realtime_model.as_ref()),
            realtime_voice: text(self.realtime_voice.as_ref()),
        }
    }

    /// Loamz Data's address, when the server runs with it.
    #[must_use]
    pub fn data_url(&self) -> Option<&str> {
        text(self.data_url.as_ref())
    }

    #[must_use]
    pub fn data_audience(&self) -> &str {
        text(self.data_audience.as_ref()).unwrap_or("loamz-data")
    }

    pub fn exchange_client(&self) -> Result<ExchangeClient, SettingsError> {
        let path =
            file(self.exchange_client_secret_file.as_ref()).ok_or(SettingsError::Missing {
                name: "LOAMZ_AGENTS_EXCHANGE_CLIENT_SECRET_FILE",
                hint: "the file holding this server's client secret for token exchange",
            })?;
        let secret = std::fs::read_to_string(path).map_err(|source| SettingsError::Unreadable {
            file: path.to_owned(),
            source,
        })?;
        Ok(ExchangeClient {
            id: text(self.exchange_client_id.as_ref())
                .unwrap_or("loamz-agents")
                .to_owned(),
            secret: secret.trim().to_owned(),
        })
    }

    /// The installation's admins, who create workspaces on a server without Data. There must be some.
    pub fn admins(&self) -> Result<Vec<String>, SettingsError> {
        let admins = list(self.admins.as_ref());
        if admins.is_empty() {
            return Err(SettingsError::NoPlatform);
        }
        Ok(admins)
    }

    #[must_use]
    pub fn files_dir(&self) -> Option<&Path> {
        file(self.files_dir.as_ref())
    }

    pub fn files_quota(&self) -> Result<u64, SettingsError> {
        match text(self.files_quota_bytes.as_ref()) {
            Some(q) => q
                .parse()
                .map_err(|_| SettingsError::NotBytes("LOAMZ_AGENTS_FILES_QUOTA_BYTES")),
            None => Ok(1024 * 1024 * 1024),
        }
    }

    /// The sandbox service's address and the file holding its token, when a sandbox is configured.
    pub fn sandbox(&self) -> Result<Option<(&str, &Path)>, SettingsError> {
        let Some(url) = text(self.sandbox_url.as_ref()) else {
            return Ok(None);
        };
        let token = file(self.sandbox_token_file.as_ref()).ok_or(SettingsError::Missing {
            name: "LOAMZ_AGENTS_SANDBOX_TOKEN_FILE",
            hint: "the token the sandbox service reads too",
        })?;
        Ok(Some((url, token)))
    }

    #[must_use]
    pub fn web_on(&self) -> bool {
        text(self.web.as_ref()) == Some("on")
    }

    #[must_use]
    pub fn web_allows_http(&self) -> bool {
        text(self.web_allow_http.as_ref()) == Some("on")
    }

    pub fn search_key(&self) -> Result<Option<String>, SettingsError> {
        secret(
            self.search_api_key.as_ref(),
            self.search_api_key_file.as_ref(),
        )
    }

    #[must_use]
    pub fn reader_url(&self) -> Option<&str> {
        text(self.reader_url.as_ref())
    }

    pub fn reader_token(&self) -> Result<Option<String>, SettingsError> {
        secret(self.reader_token.as_ref(), self.reader_token_file.as_ref())
    }

    #[must_use]
    pub fn mcp_hosts(&self) -> Vec<String> {
        list(self.mcp_hosts.as_ref())
    }

    #[must_use]
    pub fn openbao(&self) -> crate::mcp::OpenBaoSettings {
        crate::mcp::OpenBaoSettings {
            address: text(self.openbao_addr.as_ref()).map(str::to_owned),
            mount: text(self.openbao_mount.as_ref()).map(str::to_owned),
            token_file: file(self.openbao_token_file.as_ref()).map(Path::to_owned),
            role_id: text(self.openbao_role_id.as_ref()).map(str::to_owned),
            secret_id_file: file(self.openbao_secret_id_file.as_ref()).map(Path::to_owned),
        }
    }

    #[must_use]
    pub fn console_dir(&self) -> Option<&Path> {
        file(self.console_dir.as_ref())
    }

    #[must_use]
    pub fn console_client_id(&self) -> &str {
        text(self.console_client_id.as_ref()).unwrap_or("loamz-console")
    }

    #[must_use]
    pub fn frame_origins(&self) -> Vec<String> {
        list(self.frame_origins.as_ref())
    }
}
