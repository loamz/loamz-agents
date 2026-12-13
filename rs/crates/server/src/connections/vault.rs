//! Where the secrets of connections are kept: in `OpenBao`. The database has only the reference.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use reqwest::{RequestBuilder, Response, StatusCode, Url, header::HeaderValue};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::error::{Error, Result};

const CALL_TIMEOUT: Duration = Duration::from_secs(5);
/// A login is renewed at least this often, and this long before it ends.
const MAX_LOGIN_SECONDS: u64 = 3600;
const RENEW_BEFORE_SECONDS: u64 = 10;
const DEFAULT_MOUNT: &str = "secret";

/// The folders this server keeps secrets in. Those of `mcp` were written before connections had kinds.
const FOLDERS: [&str; 2] = ["connection", "mcp"];
const REFERENCE_START: &str = "loamz-agents/";
const REFERENCE_END: &str = "#token";

#[async_trait]
pub trait SecretStore: Send + Sync {
    /// Keeps a secret under a reference that was never used before.
    async fn write(&self, reference: &str, secret: &str) -> Result<()>;
    async fn get(&self, reference: &str) -> Result<String>;
    async fn destroy(&self, reference: &str) -> Result<()>;
}

/// The reference of a new secret. A changed secret gets a new one, so whoever still reads the old one is not given half of a change.
pub(super) fn new_reference() -> String {
    let id = uuid::Uuid::new_v4();
    format!("{REFERENCE_START}{}/{id}{REFERENCE_END}", FOLDERS[0])
}

pub(super) fn unavailable() -> Error {
    Error::Unavailable("the connection vault is not available".into())
}

/// How to reach `OpenBao`, as the operator gave it. With no address there is no vault.
#[derive(Default)]
pub struct OpenBaoSettings {
    pub address: Option<String>,
    pub mount: Option<String>,           // The secrets engine's
    pub token_file: Option<PathBuf>,     // Holds a token to log in with...
    pub role_id: Option<String>,         // ...or an `AppRole` logs in,
    pub secret_id_file: Option<PathBuf>, // with the secret id in this file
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

enum Login {
    Token(String),
    Role { id: String, secret: String },
}

struct OpenBao {
    http: reqwest::Client, // Never follows a redirect: the secret would go with it
    address: String,
    mount: String,
    login: Login,
    session: Mutex<Option<(String, Instant)>>, // The token of an `AppRole`, and when to log in again
}

/// A name that goes into an address as it is.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn login_file(path: &Path) -> std::result::Result<String, VaultError> {
    let value = std::fs::read_to_string(path).map_err(|_| VaultError::LoginFile)?;
    if value.trim().is_empty() {
        return Err(VaultError::LoginFileEmpty);
    }
    Ok(value.trim().into())
}

fn login(settings: &OpenBaoSettings) -> std::result::Result<Login, VaultError> {
    if let Some(file) = &settings.token_file {
        return Ok(Login::Token(login_file(file)?));
    }
    let id = settings.role_id.clone().ok_or(VaultError::NoLogin)?;
    let secret = settings.secret_id_file.as_deref();
    Ok(Login::Role {
        id,
        secret: login_file(secret.ok_or(VaultError::NoSecretId)?)?,
    })
}

/// Only HTTPS, or a vault on this machine: secrets travel to this address.
fn checked_address(address: &str) -> std::result::Result<String, VaultError> {
    let address = Url::parse(address).map_err(|_| VaultError::Address)?;
    let local = address
        .host_str()
        .is_some_and(|host| matches!(host, "localhost" | "127.0.0.1" | "[::1]"));
    let private = address.scheme() == "https" || (address.scheme() == "http" && local);
    let plain = address.username().is_empty()
        && address.password().is_none()
        && address.query().is_none()
        && address.fragment().is_none();
    if !private || !plain {
        return Err(VaultError::NotHttps);
    }
    Ok(address.as_str().trim_end_matches('/').to_owned())
}

/// The vault the operator named, if any.
pub fn open_vault(
    settings: &OpenBaoSettings,
) -> std::result::Result<Option<Arc<dyn SecretStore>>, VaultError> {
    let Some(address) = settings.address.as_deref() else {
        return Ok(None);
    };
    let address = checked_address(address)?;
    let login = login(settings)?;
    let mount = settings.mount.as_deref().unwrap_or(DEFAULT_MOUNT);
    if !is_plain_name(mount) {
        return Err(VaultError::Mount);
    }

    let http = reqwest::Client::builder()
        .timeout(CALL_TIMEOUT)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| VaultError::Client)?;
    Ok(Some(Arc::new(OpenBao {
        http,
        address,
        mount: mount.to_owned(),
        login,
        session: Mutex::new(None),
    })))
}

impl OpenBao {
    async fn token(&self) -> Result<String> {
        let (id, secret) = match &self.login {
            Login::Token(token) => return Ok(token.clone()),
            Login::Role { id, secret } => (id, secret),
        };
        let mut session = self.session.lock().await;
        if let Some((token, renew_at)) = &*session
            && Instant::now() < *renew_at
        {
            return Ok(token.clone());
        }

        let request = self
            .http
            .post(format!("{}/v1/auth/approle/login", self.address))
            .json(&json!({"role_id": id, "secret_id": secret}));
        let answer = answer_of(request).await?;
        if !answer.status().is_success() {
            return Err(unavailable());
        }
        let body: Value = answer.json().await.map_err(|_| unavailable())?;
        let token = body["auth"]["client_token"]
            .as_str()
            .ok_or_else(unavailable)?
            .to_owned();
        let seconds = body["auth"]["lease_duration"]
            .as_u64()
            .unwrap_or(0)
            .min(MAX_LOGIN_SECONDS);
        let renew_in = Duration::from_secs(seconds.saturating_sub(RENEW_BEFORE_SECONDS));
        *session = Some((token.clone(), Instant::now() + renew_in));
        Ok(token)
    }

    /// The address of a secret. `part` is `data` for its value and `metadata` for all there is of it.
    fn address_of(&self, reference: &str, part: &str) -> Result<String> {
        let path = reference
            .strip_prefix(REFERENCE_START)
            .and_then(|rest| rest.strip_suffix(REFERENCE_END))
            .and_then(|rest| rest.split_once('/'))
            .filter(|(folder, id)| FOLDERS.contains(folder) && is_plain_name(id));
        let (folder, id) = path.ok_or_else(unavailable)?;
        Ok(format!(
            "{}/v1/{}/{part}/{REFERENCE_START}{folder}/{id}",
            self.address, self.mount
        ))
    }

    async fn ask(&self, request: RequestBuilder) -> Result<Response> {
        let mut token = HeaderValue::from_str(&self.token().await?).map_err(|_| unavailable())?;
        token.set_sensitive(true);
        answer_of(request.header("X-Vault-Token", token)).await
    }
}

async fn answer_of(request: RequestBuilder) -> Result<Response> {
    request.send().await.map_err(|_| unavailable())
}

#[async_trait]
impl SecretStore for OpenBao {
    async fn write(&self, reference: &str, secret: &str) -> Result<()> {
        let only_when_new = json!({"options": {"cas": 0}, "data": {"token": secret}});
        let request = self.http.post(self.address_of(reference, "data")?);
        let answer = self.ask(request.json(&only_when_new)).await?;
        if answer.status().is_success() {
            Ok(())
        } else {
            Err(unavailable())
        }
    }

    async fn get(&self, reference: &str) -> Result<String> {
        let request = self.http.get(self.address_of(reference, "data")?);
        let answer = self.ask(request).await?;
        if !answer.status().is_success() {
            return Err(unavailable());
        }
        let body: Value = answer.json().await.map_err(|_| unavailable())?;
        body["data"]["data"]["token"]
            .as_str()
            .filter(|secret| !secret.is_empty())
            .map(str::to_owned)
            .ok_or_else(unavailable)
    }

    async fn destroy(&self, reference: &str) -> Result<()> {
        let request = self.http.delete(self.address_of(reference, "metadata")?);
        let status = self.ask(request).await?.status();
        // One that is not there is destroyed already.
        if status.is_success() || status == StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(unavailable())
        }
    }
}
