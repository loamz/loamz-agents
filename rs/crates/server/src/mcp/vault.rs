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

pub(crate) fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}

pub(crate) fn login_file(name: &str) -> std::result::Result<String, String> {
    let value =
        std::fs::read_to_string(name).map_err(|_| "could not read the OpenBao login file")?;
    if value.trim().is_empty() {
        return Err("the OpenBao login file is empty".into());
    }
    Ok(value.trim().into())
}

impl OpenBao {
    pub(super) fn configured() -> std::result::Result<Option<Arc<dyn SecretStore>>, String> {
        let Some(address) = setting("LOAMZ_AGENTS_OPENBAO_ADDR") else {
            return Ok(None);
        };
        let address = reqwest::Url::parse(&address).map_err(|_| "invalid OpenBao address")?;
        let local = address
            .host_str()
            .is_some_and(|h| matches!(h, "localhost" | "127.0.0.1" | "[::1]"));
        if !(address.scheme() == "https" || (address.scheme() == "http" && local))
            || !address.username().is_empty()
            || address.password().is_some()
            || address.query().is_some()
            || address.fragment().is_some()
        {
            return Err("OpenBao must use HTTPS except on loopback".into());
        }
        let login = if let Some(file) = setting("LOAMZ_AGENTS_OPENBAO_TOKEN_FILE") {
            Login::Token(login_file(&file)?)
        } else {
            Login::Role {
                id: setting("LOAMZ_AGENTS_OPENBAO_ROLE_ID")
                    .ok_or("OpenBao needs a token file or an AppRole")?,
                secret: login_file(
                    &setting("LOAMZ_AGENTS_OPENBAO_SECRET_ID_FILE")
                        .ok_or("OpenBao AppRole needs a secret ID file")?,
                )?,
            }
        };
        let mount = setting("LOAMZ_AGENTS_OPENBAO_MOUNT").unwrap_or_else(|| "secret".into());
        if !tool_name(&mount) {
            return Err("invalid OpenBao mount name".into());
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "could not initialize the OpenBao client")?;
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
