use async_trait::async_trait;
use loamz_agents_kernel::web::{SearchError, SearchHit, SearchProvider};
use reqwest_web::{Client, Url, header::HeaderValue};
use serde::Deserialize;
use serde_json::json;

use super::{TIMEOUT, body, credentials, plain_chars};

const ENDPOINT: &str = "https://api.exa.ai/search";

pub struct Exa {
    key: HeaderValue,
}

impl Exa {
    pub fn new(secret: &str) -> Result<Self, SearchError> {
        if secret.trim().is_empty() || secret.len() > 1024 {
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
        let response = client.post(endpoint)
            .header("x-api-key", self.key.clone())
            .json(&json!({"query": query, "type": "auto", "numResults": limit, "contents": {"highlights": true}}))
            .send().await.map_err(|_| SearchError)?;
        if !response.status().is_success() {
            return Err(SearchError);
        }
        let wire = body(response).await.map_err(|_| SearchError)?;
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
        if hit.url.len() > 800 || hit.url.contains(secret) {
            return None;
        }
        let url = Url::parse(&hit.url).ok()?;
        if !matches!(url.scheme(), "https" | "http")
            || credentials(&url)
            || url.host_str().is_none()
        {
            return None;
        }
        let clean = |text: &str, limit| plain_chars(&text.replace(secret, "***"), limit);
        Some(SearchHit {
            title: clean(hit.title.as_deref().unwrap_or_default(), 200),
            url: url.into(),
            excerpt: clean(&hit.highlights.unwrap_or_default().join(" "), 800),
        })
    }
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
