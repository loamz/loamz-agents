use std::{path::Path, time::Duration};

use async_trait::async_trait;
use reqwest::{Client, Url};
use serde::de::DeserializeOwned;

use crate::{Error, ExecRequest, ExecResult, OpenSession, Session, model::plain_id, token::Token};

impl Error {
    fn from_status(status: reqwest::StatusCode) -> Self {
        match status {
            reqwest::StatusCode::BAD_REQUEST => Self::Invalid,
            reqwest::StatusCode::UNAUTHORIZED => Self::Unauthorized,
            reqwest::StatusCode::NOT_FOUND => Self::NotFound,
            reqwest::StatusCode::CONFLICT => Self::Conflict,
            reqwest::StatusCode::GONE => Self::Gone,
            reqwest::StatusCode::METHOD_NOT_ALLOWED => Self::Method,
            reqwest::StatusCode::PAYLOAD_TOO_LARGE => Self::TooLarge,
            reqwest::StatusCode::TOO_MANY_REQUESTS => Self::AtCapacity,
            reqwest::StatusCode::GATEWAY_TIMEOUT => Self::Timeout,
            _ => Self::Unavailable,
        }
    }
}

#[async_trait]
pub trait CodeRunner: Send + Sync {
    async fn open(&self, request: OpenSession) -> Result<Session, Error>;
    async fn exec(&self, id: &str, request: ExecRequest) -> Result<ExecResult, Error>;
    async fn close(&self, id: &str) -> Result<(), Error>;
}

pub struct HttpCodeRunner {
    client: Client,
    base: Url,
    token: Token,
}

impl HttpCodeRunner {
    pub fn new(base: &str, token_file: &Path) -> Result<Self, Error> {
        let base = Url::parse(base).map_err(|_| Error::Invalid)?;
        if !matches!(base.scheme(), "http" | "https")
            || base.host().is_none()
            || base.path() != "/"
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(Error::Invalid);
        }
        let token = Token::from_file(token_file).map_err(|_| Error::Invalid)?;
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(140))
            .build()
            .map_err(|_| Error::Unavailable)?;
        Ok(Self {
            client,
            base,
            token,
        })
    }

    fn request(
        &self,
        method: reqwest::Method,
        path: &str,
    ) -> Result<reqwest::RequestBuilder, Error> {
        let url = self.base.join(path).map_err(|_| Error::Invalid)?;
        let mut bearer =
            reqwest::header::HeaderValue::from_str(&format!("Bearer {}", self.token.value()))
                .map_err(|_| Error::Invalid)?;
        bearer.set_sensitive(true);
        Ok(self
            .client
            .request(method, url)
            .header(reqwest::header::AUTHORIZATION, bearer))
    }
}

async fn response(
    response: reqwest::RequestBuilder,
    expected: reqwest::StatusCode,
) -> Result<reqwest::Response, Error> {
    let response = response.send().await.map_err(|_| Error::Unavailable)?;
    if response.status() != expected {
        return Err(Error::from_status(response.status()));
    }
    Ok(response)
}

async fn decode<T: DeserializeOwned>(mut response: reqwest::Response) -> Result<T, Error> {
    let mut body = Vec::new();
    while let Some(bytes) = response.chunk().await.map_err(|_| Error::Unavailable)? {
        if body.len() + bytes.len() > 8 << 20 {
            return Err(Error::Unavailable);
        }
        body.extend_from_slice(&bytes);
    }
    serde_json::from_slice(&body).map_err(|_| Error::Unavailable)
}

#[async_trait]
impl CodeRunner for HttpCodeRunner {
    async fn open(&self, mut request: OpenSession) -> Result<Session, Error> {
        request.validate()?;
        let call = self
            .request(reqwest::Method::POST, "/v1/sessions")?
            .json(&request);
        decode(response(call, reqwest::StatusCode::CREATED).await?).await
    }

    async fn exec(&self, id: &str, request: ExecRequest) -> Result<ExecResult, Error> {
        if !plain_id(id) {
            return Err(Error::Invalid);
        }
        request.validate()?;
        let call = self
            .request(reqwest::Method::POST, &format!("/v1/sessions/{id}/exec"))?
            .json(&request);
        decode(response(call, reqwest::StatusCode::OK).await?).await
    }

    async fn close(&self, id: &str) -> Result<(), Error> {
        if !plain_id(id) {
            return Err(Error::Invalid);
        }
        let call = self.request(reqwest::Method::DELETE, &format!("/v1/sessions/{id}"))?;
        response(call, reqwest::StatusCode::NO_CONTENT).await?;
        Ok(())
    }
}
