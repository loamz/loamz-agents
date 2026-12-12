//! Where connection credentials are kept: a secret store, in practice `OpenBao`.

//! MCP connections and the write-only credentials held for them in `OpenBao`.

use async_trait::async_trait;
use loamz_agents_mcp::tool_name;
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

use crate::error::{Error, Result};

#[async_trait]
pub trait SecretStore: Send + Sync {
    async fn write(&self, reference: &str, credential: &str) -> Result<()>;
    async fn get(&self, reference: &str) -> Result<String>;
    async fn destroy(&self, reference: &str) -> Result<()>;
}

pub(crate) enum Login {
    Token(String),
    Role { id: String, secret: String },
}

pub(crate) struct OpenBao {
    pub(super) http: reqwest::Client,
    pub(super) address: String,
    pub(super) mount: String,
    pub(super) login: Login,
    pub(super) session: Mutex<Option<(String, Instant)>>,
}

pub(crate) fn vault_unavailable() -> Error {
    Error::Unavailable("the connection vault is not available".into())
}

/// How to reach `OpenBao`, as the operator gave it. With no address there is no vault.
#[derive(Default)]
pub struct OpenBaoSettings {
    pub address: Option<String>,
    /// The secrets engine's mount; `secret` when none is named.
    pub mount: Option<String>,
    /// A file holding a token to log in with...
    pub token_file: Option<std::path::PathBuf>,
    /// ...or an `AppRole`: its role id and a file holding its secret id.
    pub role_id: Option<String>,
    pub secret_id_file: Option<std::path::PathBuf>,
}

/// Why the vault could not be set up.
#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("invalid OpenBao address")]
    Address,
    #[error("OpenBao must use HTTPS except on loopback")]
    NotHttps,
    #[error("OpenBao needs a token file or an AppRole")]
    NoLogin,
    #[error("OpenBao AppRole needs a secret ID file")]
    NoSecretId,
    #[error("invalid OpenBao mount name")]
    Mount,
    #[error("could not read the OpenBao login file")]
    LoginFile,
    #[error("the OpenBao login file is empty")]
    LoginFileEmpty,
    #[error("could not initialize the OpenBao client")]
    Client,
}

fn login_file(path: &std::path::Path) -> std::result::Result<String, VaultError> {
    let value = std::fs::read_to_string(path).map_err(|_| VaultError::LoginFile)?;
    if value.trim().is_empty() {
        return Err(VaultError::LoginFileEmpty);
    }
    Ok(value.trim().into())
}

impl OpenBao {
    pub(super) fn configured(
        settings: &OpenBaoSettings,
    ) -> std::result::Result<Option<Arc<dyn SecretStore>>, VaultError> {
        let Some(address) = settings.address.as_deref() else {
            return Ok(None);
        };
        let address = reqwest::Url::parse(address).map_err(|_| VaultError::Address)?;
        let local = address
            .host_str()
            .is_some_and(|h| matches!(h, "localhost" | "127.0.0.1" | "[::1]"));
        if !(address.scheme() == "https" || (address.scheme() == "http" && local))
            || !address.username().is_empty()
            || address.password().is_some()
            || address.query().is_some()
            || address.fragment().is_some()
        {
            return Err(VaultError::NotHttps);
        }
        let login = if let Some(file) = &settings.token_file {
            Login::Token(login_file(file)?)
        } else {
            Login::Role {
                id: settings.role_id.clone().ok_or(VaultError::NoLogin)?,
                secret: login_file(
                    settings
                        .secret_id_file
                        .as_deref()
                        .ok_or(VaultError::NoSecretId)?,
                )?,
            }
        };
        let mount = settings.mount.clone().unwrap_or_else(|| "secret".into());
        if !tool_name(&mount) {
            return Err(VaultError::Mount);
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| VaultError::Client)?;
        Ok(Some(Arc::new(Self {
            http,
            address: address.as_str().trim_end_matches('/').into(),
            mount,
            login,
            session: Mutex::new(None),
        })))
    }

    pub(super) async fn token(&self) -> Result<reqwest::header::HeaderValue> {
        let token = match &self.login {
            Login::Token(token) => token.clone(),
            Login::Role { id, secret } => {
                let mut session = self.session.lock().await;
                if let Some((token, expires)) = &*session
                    && Instant::now() < *expires
                {
                    token.clone()
                } else {
                    let response = self
                        .http
                        .post(format!("{}/v1/auth/approle/login", self.address))
                        .json(&json!({"role_id": id, "secret_id": secret}))
                        .send()
                        .await
                        .map_err(|_| vault_unavailable())?;
                    if !response.status().is_success() {
                        return Err(vault_unavailable());
                    }
                    let body: Value = response.json().await.map_err(|_| vault_unavailable())?;
                    let token = body["auth"]["client_token"]
                        .as_str()
                        .ok_or_else(vault_unavailable)?
                        .to_owned();
                    let seconds = body["auth"]["lease_duration"]
                        .as_u64()
                        .unwrap_or(0)
                        .clamp(0, 3600);
                    *session = Some((
                        token.clone(),
                        Instant::now() + Duration::from_secs(seconds.saturating_sub(10)),
                    ));
                    token
                }
            }
        };
        let mut header =
            reqwest::header::HeaderValue::from_str(&token).map_err(|_| vault_unavailable())?;
        header.set_sensitive(true);
        Ok(header)
    }

    pub(super) fn path(&self, reference: &str, kind: &str) -> Result<String> {
        // What this server keeps: an MCP connection's credential, and a workspace's workflow identity.
        let (area, id) = ["mcp", "workflow"]
            .iter()
            .find_map(|area| {
                reference
                    .strip_prefix(&format!("loamz-agents/{area}/"))
                    .and_then(|s| s.strip_suffix("#token"))
                    .filter(|s| tool_name(s))
                    .map(|id| (*area, id))
            })
            .ok_or_else(vault_unavailable)?;
        Ok(format!(
            "{}/v1/{}/{kind}/loamz-agents/{area}/{id}",
            self.address, self.mount
        ))
    }
}

#[async_trait]
impl SecretStore for OpenBao {
    async fn write(&self, reference: &str, credential: &str) -> Result<()> {
        let response = self
            .http
            .post(self.path(reference, "data")?)
            .header("X-Vault-Token", self.token().await?)
            .json(&json!({"options":{"cas":0},"data":{"token":credential}}))
            .send()
            .await
            .map_err(|_| vault_unavailable())?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(vault_unavailable())
        }
    }

    async fn get(&self, reference: &str) -> Result<String> {
        let response = self
            .http
            .get(self.path(reference, "data")?)
            .header("X-Vault-Token", self.token().await?)
            .send()
            .await
            .map_err(|_| vault_unavailable())?;
        if !response.status().is_success() {
            return Err(vault_unavailable());
        }
        let body: Value = response.json().await.map_err(|_| vault_unavailable())?;
        body["data"]["data"]["token"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .ok_or_else(vault_unavailable)
    }

    async fn destroy(&self, reference: &str) -> Result<()> {
        let response = self
            .http
            .delete(self.path(reference, "metadata")?)
            .header("X-Vault-Token", self.token().await?)
            .send()
            .await
            .map_err(|_| vault_unavailable())?;
        if response.status().is_success() || response.status() == reqwest::StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(vault_unavailable())
        }
    }
}
