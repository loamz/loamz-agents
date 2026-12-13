//! Calls to Loamz Data. A person's token is exchanged (RFC 8693) for one this server holds for them, so Data sees "this agent, acting
//! for this person" and gives what both may do.

use std::{
    collections::HashMap,
    fmt::Write as _,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use loamz_agents_integration::{ActingAs, Error, Link, Result};
use loamz_agents_outbound::{BodyError, read_body};
use reqwest::{RequestBuilder, Response, StatusCode, redirect::Policy};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Short, so that somebody who lost a right in Data loses it here too.
const EXCHANGED_TOKEN_LIFETIME: Duration = Duration::from_mins(1);
const CALL_TIMEOUT: Duration = Duration::from_secs(40);
/// Which catalogs an agent was given. Sent empty for an agent with none, which then reads nothing.
const CATALOGS_HEADER: &str = "X-Loamz-Catalogs";
pub(crate) const ARROW_STREAM: &str = "application/vnd.apache.arrow.stream";

/// How this server trades a person's token for one that Data accepts.
pub struct Exchange {
    pub endpoint: String,
    pub client_id: String,
    pub client_secret: String,
}

pub struct Data {
    http: reqwest::Client, // Never follows a redirect: the token would go with it
    base: String,
    audience: String, // Of the tokens that Data accepts
    exchange: Exchange,
    exchanged_tokens: Mutex<HashMap<String, (Instant, String)>>, // By the digest of the person's own token
}

/// Who asks Data, about which workspace, and within which catalogs.
#[derive(Clone)]
pub(crate) struct Session {
    pub workspace: String,
    pub token: String,
    pub catalogs: Option<Vec<String>>, // None for a person, who sees all that they were granted
}

#[derive(Deserialize)]
struct ExchangedToken {
    access_token: String,
}

/// A workspace's id goes into addresses, so it is made of plain characters.
pub(crate) fn workspace_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn digest(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

fn unreachable(_: reqwest::Error) -> Error {
    Error::Unavailable("Loamz Data could not be reached".into())
}

impl Data {
    /// `base` is Data's address and `audience` the audience of its tokens.
    pub fn new(base: &str, audience: &str, exchange: Exchange) -> reqwest::Result<Self> {
        Ok(Self {
            http: reqwest::Client::builder()
                .redirect(Policy::none())
                .timeout(CALL_TIMEOUT)
                .build()?,
            base: base.trim_end_matches('/').to_owned(),
            audience: audience.to_owned(),
            exchange,
            exchanged_tokens: Mutex::default(),
        })
    }

    /// Whether an address is this Data server's own.
    pub(crate) fn serves(&self, address: &str) -> bool {
        let host = |url: &str| {
            let url = reqwest::Url::parse(url).ok()?;
            Some((url.host_str()?.to_owned(), url.port_or_known_default()))
        };
        host(address).is_some_and(|given| host(&self.base) == Some(given))
    }

    pub(crate) async fn session(
        &self,
        link: &dyn Link,
        acting: &ActingAs,
        catalogs: Option<&[String]>,
    ) -> Result<Session> {
        let connection = link.open().await?;
        Ok(Session {
            token: self.token_for(acting, connection.secret.as_deref()).await?,
            workspace: connection.address,
            catalogs: catalogs.map(<[String]>::to_vec),
        })
    }

    pub(crate) async fn token_for(
        &self,
        acting: &ActingAs,
        service_token: Option<&str>,
    ) -> Result<String> {
        match acting {
            ActingAs::Person { sign_in } => self.exchange(sign_in).await,
            // Data does not know a deployment's customers: they read as the deployment, only what an admin approved for it.
            ActingAs::Service | ActingAs::Customer { .. } => service_token.map(str::to_owned).ok_or_else(|| {
                Error::Invalid(
                    "the connection to Loamz Data has no service principal token, so nobody who works by themselves can read with it: an admin adds one in Connections".into(),
                )
            }),
        }
    }

    async fn exchange(&self, sign_in: &str) -> Result<String> {
        let id = digest(sign_in);
        if let Some(token) = self.known_token(&id) {
            return Ok(token);
        }

        let form = [
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:token-exchange",
            ),
            ("subject_token", sign_in),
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
        let answer = self.http.post(&self.exchange.endpoint).form(&form);
        let answer = answer.send().await.map_err(|error| {
            tracing::error!(%error, "the sign-in provider could not be reached for a token exchange");
            Error::Unavailable("sign-in is not reachable".into())
        })?;
        if !answer.status().is_success() {
            tracing::warn!(status = %answer.status(), "a token exchange was refused");
            return Err(Error::SignedOut);
        }

        let exchanged: ExchangedToken = answer
            .json()
            .await
            .map_err(|_| Error::Unavailable("sign-in answered something unreadable".into()))?;
        self.remember(id, &exchanged.access_token);
        Ok(exchanged.access_token)
    }

    fn known_token(&self, id: &str) -> Option<String> {
        let tokens = self
            .exchanged_tokens
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (since, token) = tokens.get(id)?;
        (since.elapsed() < EXCHANGED_TOKEN_LIFETIME).then(|| token.clone())
    }

    fn remember(&self, id: String, token: &str) {
        let mut tokens = self
            .exchanged_tokens
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        tokens.retain(|_, (since, _)| since.elapsed() < EXCHANGED_TOKEN_LIFETIME);
        tokens.insert(id, (Instant::now(), token.to_owned()));
    }

    /// The address of something in the session's workspace. Each of `parts` is one step of the path, whatever it is made of.
    pub(crate) fn address_of(&self, session: &Session, parts: &[&str]) -> Result<reqwest::Url> {
        let unusable = || Error::Unavailable("the address of Loamz Data is not usable".into());
        let mut url = reqwest::Url::parse(&self.base).map_err(|_| unusable())?;
        url.path_segments_mut()
            .map_err(|()| unusable())?
            .pop_if_empty()
            .extend(["api", "v1", "workspaces", &session.workspace])
            .extend(parts);
        Ok(url)
    }

    fn authorized(session: &Session, request: RequestBuilder) -> RequestBuilder {
        let request = request.bearer_auth(&session.token);
        match &session.catalogs {
            Some(catalogs) => request.header(CATALOGS_HEADER, catalogs.join(",")),
            None => request,
        }
    }

    fn in_workspace(&self, session: &Session, path: &str) -> String {
        format!(
            "{}/api/v1/workspaces/{}{path}",
            self.base, session.workspace
        )
    }

    /// Asks for something in the session's workspace. `path` starts with a slash, or is empty for the workspace itself.
    pub(crate) async fn get(&self, session: &Session, path: &str) -> Result<Value> {
        let request = self.http.get(self.in_workspace(session, path));
        let answer = Self::authorized(session, request).send().await;
        let (_, value) = read_answer(answer.map_err(unreachable)?).await?;
        Ok(value)
    }

    pub(crate) async fn post(
        &self,
        session: &Session,
        path: &str,
        body: &Value,
    ) -> Result<(StatusCode, Value)> {
        let request = self.http.post(self.in_workspace(session, path)).json(body);
        let answer = Self::authorized(session, request).send().await;
        read_answer(answer.map_err(unreachable)?).await
    }

    /// The content of a file in a volume, or a list of them: at most `max_bytes`.
    pub(crate) async fn download(
        &self,
        session: &Session,
        url: reqwest::Url,
        max_bytes: usize,
    ) -> Result<Vec<u8>> {
        let answer = Self::authorized(session, self.http.get(url)).send().await;
        let answer = answer.map_err(unreachable)?;
        match answer.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => {
                return Err(Error::NotFound);
            }
            _ => {
                return Err(Error::Unavailable(
                    "Loamz Data did not return the files".into(),
                ));
            }
        }
        read_body(answer, max_bytes).await.map_err(|why| match why {
            BodyError::TooLarge => Error::Invalid("the file is larger than may be read".into()),
            BodyError::Unavailable => {
                Error::Unavailable("Loamz Data stopped sending the file".into())
            }
        })
    }

    /// The result of a finished run as an Arrow stream of exactly `size` bytes, as the run said it would be.
    pub(crate) async fn arrow_result(
        &self,
        session: &Session,
        run: &str,
        size: usize,
    ) -> Result<Vec<u8>> {
        let changed =
            || Error::Invalid("the query export is unavailable or its size changed".into());

        let url = self.in_workspace(session, &format!("/runs/{run}/result"));
        let request = self.http.get(url).header("Accept", ARROW_STREAM);
        let answer = Self::authorized(session, request).send().await;
        let answer = answer.map_err(unreachable)?;

        let content_type = answer.headers().get("content-type");
        if answer.status() != StatusCode::OK
            || content_type.is_none_or(|value| value != ARROW_STREAM)
            || answer.content_length() != Some(size as u64)
        {
            return Err(changed());
        }
        let content = read_body(answer, size).await.map_err(|_| changed())?;
        if content.len() == size {
            Ok(content)
        } else {
            Err(changed())
        }
    }
}

/// Data's own words are kept for a refusal: the model or the person can act on them.
async fn read_answer(answer: Response) -> Result<(StatusCode, Value)> {
    let status = answer.status();
    let value: Value = answer.json().await.unwrap_or(Value::Null);
    if !status.is_client_error() && !status.is_server_error() {
        return Ok((status, value));
    }

    let why = value["detail"]
        .as_str()
        .unwrap_or("Loamz Data refused the request")
        .to_owned();
    Err(match status {
        StatusCode::UNAUTHORIZED => Error::SignedOut,
        _ if status.is_client_error() => Error::Invalid(why),
        _ => Error::Unavailable(why),
    })
}
