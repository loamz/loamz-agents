//! What each setting comes to: its value, its default, or why it cannot be used.

use std::path::Path;

use loamz_agents_integration::settings::{SettingsError, list, path, required, secret, text};

use super::Settings;
use crate::connections::OpenBaoSettings;

const DEFAULT_FILES_QUOTA: u64 = 1024 * 1024 * 1024;

/// What the voice features are told about the installation's models.
pub struct VoiceNames<'a> {
    pub transcribe: Option<&'a str>,
    pub speech: Option<&'a str>,
    pub speech_voice: Option<&'a str>,
    pub realtime: Option<&'a str>,
    pub realtime_voice: Option<&'a str>,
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

    /// The installation's admins. Without one, nobody could ever create a workspace.
    pub fn admins(&self) -> Result<Vec<String>, SettingsError> {
        let admins = list(self.admins.as_ref());
        if admins.is_empty() {
            return Err(SettingsError::Missing {
                name: "LOAMZ_AGENTS_ADMINS",
                hint: "the subjects, comma separated, of the people who may create workspaces",
            });
        }
        Ok(admins)
    }

    #[must_use]
    pub fn files_dir(&self) -> Option<&Path> {
        path(self.files_dir.as_ref())
    }

    pub fn files_quota(&self) -> Result<u64, SettingsError> {
        let Some(quota) = text(self.files_quota_bytes.as_ref()) else {
            return Ok(DEFAULT_FILES_QUOTA);
        };
        quota.parse().map_err(|_| SettingsError::Invalid {
            name: "LOAMZ_AGENTS_FILES_QUOTA_BYTES",
            reason: "is a number of bytes".into(),
        })
    }

    /// The folder shared with the sandbox, where an agent's Python finds the results of queries.
    #[must_use]
    pub fn query_files_dir(&self) -> Option<&Path> {
        path(self.query_files_dir.as_ref())
    }

    /// The sandbox service's address and the file holding its token, when a sandbox is configured.
    pub fn sandbox(&self) -> Result<Option<(&str, &Path)>, SettingsError> {
        let Some(url) = text(self.sandbox_url.as_ref()) else {
            return Ok(None);
        };
        let token = path(self.sandbox_token_file.as_ref()).ok_or(SettingsError::Missing {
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

    #[must_use]
    pub fn openbao(&self) -> OpenBaoSettings {
        OpenBaoSettings {
            address: text(self.openbao_addr.as_ref()).map(str::to_owned),
            mount: text(self.openbao_mount.as_ref()).map(str::to_owned),
            token_file: path(self.openbao_token_file.as_ref()).map(Path::to_owned),
            role_id: text(self.openbao_role_id.as_ref()).map(str::to_owned),
            secret_id_file: path(self.openbao_secret_id_file.as_ref()).map(Path::to_owned),
        }
    }

    #[must_use]
    pub fn console_dir(&self) -> Option<&Path> {
        path(self.console_dir.as_ref())
    }

    #[must_use]
    pub fn console_client_id(&self) -> &str {
        text(self.console_client_id.as_ref()).unwrap_or("loamz-console")
    }

    #[must_use]
    pub fn frame_origins(&self) -> Vec<String> {
        list(self.frame_origins.as_ref())
    }

    #[must_use]
    pub fn sign_in_providers(&self) -> Vec<String> {
        list(self.sign_in_providers.as_ref())
    }
}
