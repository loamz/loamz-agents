//! Web search through Exa. Only the question goes out; what comes back is cleaned before an agent sees it.

use std::{path::PathBuf, time::Duration};

use async_trait::async_trait;
use clap::Args;
use loamz_agents_integration::settings::{SettingsError, secret};
use loamz_agents_kernel::web::{SearchError, SearchHit, SearchProvider};
use loamz_agents_outbound::read_body;
use reqwest::{Client, Url, header::HeaderValue};
use serde::Deserialize;
use serde_json::json;

const ENDPOINT: &str = "https://api.exa.ai/search";
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_ANSWER_BYTES: usize = 512 << 10;
const MAX_KEY_BYTES: usize = 1024;
const MAX_URL_BYTES: usize = 800;
const MAX_TITLE_CHARS: usize = 200;
const MAX_EXCERPT_CHARS: usize = 800;

#[derive(Args, Default)]
#[command(next_help_heading = "Web search")]
#[group(id = "exa")] // Two add-ons may not share one: it would be `Settings` for all
pub struct Settings {
    /// The Exa key. With it, agents that may use the web can also search it.
    #[arg(long, env = "LOAMZ_AGENTS_SEARCH_API_KEY", hide_env_values = true)]
    search_api_key: Option<String>,
    #[arg(long, env = "LOAMZ_AGENTS_SEARCH_API_KEY_FILE")]
    search_api_key_file: Option<PathBuf>,
}

impl Settings {
    /// Nothing when the operator gave no key.
    pub fn web_search(&self) -> Result<Option<Exa>, SettingsError> {
        let key = secret(
            self.search_api_key.as_ref(),
            self.search_api_key_file.as_ref(),
        )?;
        let engine = key.as_deref().map(Exa::new).transpose();
        engine.map_err(|_| SettingsError::Invalid {
            name: "LOAMZ_AGENTS_SEARCH_API_KEY",
            reason: "this cannot be a key".into(),
        })
    }
}

pub struct Exa {
    key: HeaderValue,
}

impl Exa {
    pub fn new(secret: &str) -> Result<Self, SearchError> {
        if secret.trim().is_empty() || secret.len() > MAX_KEY_BYTES {
            return Err(SearchError);
        }
        let mut key = HeaderValue::from_str(secret).map_err(|_| SearchError)?;
        key.set_sensitive(true);
        Ok(Self { key })
    }

    async fn send(
        &self,
        client: Client,
        endpoint: Url,
        query: &str,
        limit: u8,
    ) -> Result<Vec<SearchHit>, SearchError> {
        let body = json!({
            "query": query,
            "type": "auto",
            "numResults": limit,
            "contents": {"highlights": true},
        });
        let response = client
            .post(endpoint)
            .header("x-api-key", self.key.clone())
            .json(&body)
            .send()
            .await
            .map_err(|_| SearchError)?;
        if !response.status().is_success() {
            return Err(SearchError);
        }
        let wire = read_body(response, MAX_ANSWER_BYTES)
            .await
            .map_err(|_| SearchError)?;
        let results: Results = serde_json::from_slice(&wire).map_err(|_| SearchError)?;
        Ok(results
            .results
            .into_iter()
            .filter_map(|hit| self.clean(hit))
            .take(usize::from(limit))
            .collect())
    }

    fn clean(&self, hit: Hit) -> Option<SearchHit> {
        let secret = self.key.to_str().ok()?;
        let url = result_url(&hit.url, secret)?;
        let clean = |text: &str, limit| plain_chars(&text.replace(secret, "***"), limit);
        Some(SearchHit {
            title: clean(hit.title.as_deref().unwrap_or_default(), MAX_TITLE_CHARS),
            url: url.into(),
            excerpt: clean(
                &hit.highlights.unwrap_or_default().join(" "),
                MAX_EXCERPT_CHARS,
            ),
        })
    }
}

fn result_url(address: &str, secret: &str) -> Option<Url> {
    if address.len() > MAX_URL_BYTES || address.contains(secret) {
        return None;
    }
    let url = Url::parse(address).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host_str().is_none()
    {
        return None;
    }
    Some(url)
}

fn plain_chars(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect()
}

#[derive(Deserialize)]
struct Results {
    results: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    title: Option<String>,
    url: String,
    highlights: Option<Vec<String>>,
}

#[async_trait]
impl SearchProvider for Exa {
    async fn search(&self, query: &str, limit: u8) -> Result<Vec<SearchHit>, SearchError> {
        tokio::time::timeout(TIMEOUT, async {
            let endpoint = Url::parse(ENDPOINT).map_err(|_| SearchError)?;
            let client = loamz_agents_outbound::pinned(&endpoint, TIMEOUT)
                .await
                .map_err(|_| SearchError)?;
            self.send(client, endpoint, query, limit).await
        })
        .await
        .map_err(|_| SearchError)?
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::{Json, Router, http::HeaderMap, routing::post};
    use serde_json::Value;

    #[tokio::test]
    async fn exa_request_shape_and_response_keep_the_key_out_of_tool_output() {
        let key = "test-search-secret";
        let routes = Router::new().route("/search", post(move |headers: HeaderMap, Json(payload): Json<Value>| async move {
            assert_eq!(headers["x-api-key"], key);
            assert_eq!(payload, json!({"query": "public numbers", "type": "auto", "numResults": 3, "contents": {"highlights": true}}));
            Json(json!({"results": [
                {"title": "Annual data", "url": "https://example.org/stats", "highlights": [key,"A valid excerpt"]},
                {"title": "bad scheme", "url": "javascript:alert(1)"},
                {"title": "secret in URL", "url": format!("https://example.org/?key={key}")}
            ]}))
        }));
        let listen = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = Url::parse(&format!("http://{}/search", listen.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move { axum::serve(listen, routes).await.unwrap() });
        let web = loamz_agents_outbound::client(TIMEOUT).build().unwrap();
        let exa = Exa::new(key).unwrap();
        let reply = exa.send(web, url, "public numbers", 3).await.unwrap();
        assert_eq!(reply.len(), 1);
        assert_eq!(reply[0].excerpt, "*** A valid excerpt");
        assert!(!serde_json::to_string(&reply).unwrap().contains(key));
        server.abort();
    }
}
