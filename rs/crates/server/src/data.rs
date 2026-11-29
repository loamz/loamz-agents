//! Loamz Data, which decides who may see what: who belongs to a workspace, and the data an agent may read for a person. The person's
//! token is exchanged (RFC 8693) for one the agents server holds for them, so Data sees "this agent, acting for this person" and gives
//! what both may do.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

/// How long an exchanged token or a membership answer is believed.
const FRESH: Duration = Duration::from_mins(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Admin,
    Member,
    Viewer,
}

impl Standing {
    /// Making and changing agents.
    #[must_use]
    pub fn may_build(self) -> bool {
        matches!(self, Self::Admin | Self::Member)
    }

    /// Reading the audit trail.
    #[must_use]
    pub fn may_audit(self) -> bool {
        self == Self::Admin
    }
}

/// What was last heard of a person's standing in a workspace, and when.
type Standings = HashMap<(String, String), (Instant, Option<Standing>)>;

pub struct Exchange {
    pub endpoint: String,
    pub client_id: String,
    pub client_secret: String,
}

pub struct Data {
    http: reqwest::Client,
    base: String,
    audience: String,
    exchange: Exchange,
    tokens: Mutex<HashMap<String, (Instant, String)>>,
    standing: Mutex<Standings>,
}

/// What Data says of a workspace to the caller: the standing is the person's as far as this agents server may act for them.
#[derive(Deserialize)]
struct Workspace {
    #[serde(default)]
    role: String,
    /// Whether the person is an admin, whatever the agent may do for them (the role above is what both may do together).
    #[serde(default)]
    person_admin: Option<bool>,
}

#[derive(Deserialize)]
struct Exchanged {
    access_token: String,
}

fn key(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .fold(String::new(), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        })
}

impl Data {
    /// `base` is Data's address; `audience` its token audience; `exchange` how this server trades a person's token for one Data accepts.
    #[must_use]
    pub fn new(base: &str, audience: &str, exchange: Exchange) -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(40))
                .build()
                .unwrap_or_default(),
            base: base.trim_end_matches('/').to_owned(),
            audience: audience.to_owned(),
            exchange,
            tokens: Mutex::new(HashMap::new()),
            standing: Mutex::new(HashMap::new()),
        }
    }

    #[must_use]
    pub fn base(&self) -> &str {
        &self.base
    }

    #[must_use]
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// A token for Data that acts for the person who holds `user_token`.
    pub async fn token_for(&self, user_token: &str) -> Result<String> {
        let id = key(user_token);
        if let Ok(tokens) = self.tokens.lock()
            && let Some((at, token)) = tokens.get(&id)
            && at.elapsed() < FRESH
        {
            return Ok(token.clone());
        }
        let form = [
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:token-exchange",
            ),
            ("subject_token", user_token),
            (
                "subject_token_type",
                "urn:ietf:params:oauth:token-type:access_token",
            ),
            (
                "requested_token_type",
                "urn:ietf:params:oauth:token-type:access_token",
            ),
            ("audience", self.audience.as_str()),
            ("client_id", self.exchange.client_id.as_str()),
            ("client_secret", self.exchange.client_secret.as_str()),
        ];
        let response = self
            .http
            .post(&self.exchange.endpoint)
            .form(&form)
            .send()
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "the realm could not be reached for a token exchange");
                Error::Unavailable("sign-in is not reachable".into())
            })?;
        if !response.status().is_success() {
            tracing::warn!(status = %response.status(), "a token exchange was refused");
            return Err(Error::Unauthorized);
        }
        let token = response
            .json::<Exchanged>()
            .await
            .map_err(|_| Error::Unavailable("sign-in answered something unreadable".into()))?
            .access_token;
        if let Ok(mut tokens) = self.tokens.lock() {
            tokens.retain(|_, (at, _)| at.elapsed() < FRESH);
            tokens.insert(id, (Instant::now(), token.clone()));
        }
        Ok(token)
    }

    /// The person's standing in a workspace, or `None` when they do not belong to it (Data's own answer: it decides).
    pub async fn standing(
        &self,
        subject: &str,
        user_token: &str,
        workspace: &str,
    ) -> Result<Option<Standing>> {
        let id = (subject.to_owned(), workspace.to_owned());
        if let Ok(known) = self.standing.lock()
            && let Some((at, s)) = known.get(&id)
            && at.elapsed() < FRESH
        {
            return Ok(*s);
        }
        let token = self.token_for(user_token).await?;
        let response = self
            .http
            .get(format!("{}/api/v1/workspaces/{workspace}", self.base))
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "Loamz Data could not be reached");
                Error::Unavailable("Loamz Data is not reachable".into())
            })?;
        // Not a member, and a workspace that does not exist, are the same answer from Data.
        let found = match response.status().as_u16() {
            404 => None,
            200 => {
                let w: Workspace = response.json().await.map_err(|_| {
                    Error::Unavailable("Loamz Data answered something unreadable".into())
                })?;
                Some(match w.role.as_str() {
                    _ if w.person_admin == Some(true) => Standing::Admin,
                    "admin" => Standing::Admin,
                    "viewer" => Standing::Viewer,
                    _ => Standing::Member,
                })
            }
            _ => return Err(Error::Unauthorized),
        };
        if let Ok(mut known) = self.standing.lock() {
            known.retain(|_, (at, _)| at.elapsed() < FRESH);
            known.insert(id, (Instant::now(), found));
        }
        Ok(found)
    }

    /// A call to Data for an agent: the person's exchanged token, and the narrowing to the catalogs the agent was given (an agent with
    /// none reads nothing: an empty value means none).
    pub async fn get(
        &self,
        token: &str,
        path: &str,
        catalogs: &[String],
    ) -> std::result::Result<Value, String> {
        let r = self
            .http
            .get(format!("{}{path}", self.base))
            .bearer_auth(token)
            .header("X-Loamz-Catalogs", catalogs.join(","))
            .send()
            .await;
        Self::answer(r).await
    }

    /// A call to Data as a service principal for itself, with no narrowing to catalogs: what it may see is what it was granted.
    pub async fn as_principal(
        &self,
        token: &str,
        path: &str,
    ) -> std::result::Result<Value, String> {
        let r = self
            .http
            .get(format!("{}{path}", self.base))
            .bearer_auth(token)
            .send()
            .await;
        Self::answer(r).await
    }

    pub async fn post(
        &self,
        token: &str,
        path: &str,
        catalogs: &[String],
        body: &Value,
    ) -> std::result::Result<(u16, Value), String> {
        let r = self
            .http
            .post(format!("{}{path}", self.base))
            .bearer_auth(token)
            .header("X-Loamz-Catalogs", catalogs.join(","))
            .json(body)
            .send()
            .await;
        let r = r.map_err(|_| "the data service could not be reached".to_owned())?;
        let status = r.status().as_u16();
        let value: Value = r.json().await.unwrap_or(Value::Null);
        if status >= 400 {
            return Err(value["detail"]
                .as_str()
                .unwrap_or("the data service refused the request")
                .to_owned());
        }
        Ok((status, value))
    }

    async fn answer(r: reqwest::Result<reqwest::Response>) -> std::result::Result<Value, String> {
        let r = r.map_err(|_| "the data service could not be reached".to_owned())?;
        let status = r.status().as_u16();
        let value: Value = r.json().await.unwrap_or(Value::Null);
        if status >= 400 {
            return Err(value["detail"]
                .as_str()
                .unwrap_or("the data service refused the request")
                .to_owned());
        }
        Ok(value)
    }
}
