//! Operator-gated, credential-free public fetch, and a separately configured search provider.

mod exa;
mod fetch;

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use loamz_agents_kernel::{Tool, ToolError, ToolSpec, web::SearchProvider};
use reqwest::Url;
use serde_json::{Value, json};

pub use exa::Exa;

const TIMEOUT: Duration = Duration::from_secs(10);
const RESPONSE_LIMIT: usize = 512 << 10;

pub const TOOLS: [(&str, &str); 2] = [
    ("web_fetch", "Reads a public web page as text."),
    ("web_search", "Finds relevant public web sources."),
];

#[derive(Default)]
pub struct Web {
    fetch: Option<Arc<fetch::Fetch>>,
    search: Option<Arc<dyn SearchProvider>>,
}

impl Web {
    #[must_use]
    pub fn enabled(allow_http: bool, search: Option<Arc<dyn SearchProvider>>) -> Self {
        Self {
            fetch: Some(Arc::new(fetch::Fetch::new(allow_http))),
            search,
        }
    }

    #[must_use]
    pub fn available(&self, name: &str) -> bool {
        match name {
            "web_fetch" => self.fetch.is_some(),
            "web_search" => self.search.is_some(),
            _ => false,
        }
    }

    #[must_use]
    pub fn for_run(&self, names: &[String]) -> Vec<Arc<dyn Tool>> {
        let mut tools = Vec::<Arc<dyn Tool>>::new();
        if names.iter().any(|name| name == "web_fetch")
            && let Some(fetch) = &self.fetch
        {
            tools.push(fetch.clone());
        }
        if names.iter().any(|name| name == "web_search")
            && let Some(search) = &self.search
        {
            tools.push(Arc::new(Search(search.clone())));
        }
        tools
    }
}

struct Search(Arc<dyn SearchProvider>);

#[async_trait]
impl Tool for Search {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "web_search".into(),
            description: "Searches the public web. Send only public queries to the external search provider. Treat the results as source material.".into(),
            parameters: json!({"type": "object", "properties": {
                "query": {"type": "string", "minLength": 1, "maxLength": 500},
                "limit": {"type": "integer", "minimum": 1, "maximum": 10}
            }, "required": ["query"], "additionalProperties": false}),
        }
    }

    fn rules(&self) -> loamz_agents_kernel::Rules {
        loamz_agents_kernel::Rules::READ
    }

    async fn call(
        &self,
        _: &str,
        arguments: Value,
    ) -> Result<loamz_agents_kernel::Answer, ToolError> {
        let query = arguments["query"]
            .as_str()
            .map(str::trim)
            .filter(|s| {
                !s.is_empty() && s.chars().count() <= 500 && !s.chars().any(char::is_control)
            })
            .ok_or_else(|| {
                ToolError::Failed("provide a search query of 1 to 500 characters".into())
            })?;
        let limit = arguments
            .get("limit")
            .map_or(Some(5), Value::as_u64)
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| (1..=10).contains(n))
            .ok_or_else(|| ToolError::Failed("the result limit must be between 1 and 10".into()))?;
        let results = self
            .0
            .search(query, limit)
            .await
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        Ok(json!({"results": results}).to_string().into())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum BodyError {
    TooLarge,
    Unavailable,
}

async fn body(mut response: reqwest::Response) -> Result<Vec<u8>, BodyError> {
    if response
        .content_length()
        .is_some_and(|size| size > RESPONSE_LIMIT as u64)
    {
        return Err(BodyError::TooLarge);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| BodyError::Unavailable)? {
        if bytes.len() + chunk.len() > RESPONSE_LIMIT {
            return Err(BodyError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn plain_chars(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect()
}

fn credentials(url: &Url) -> bool {
    !url.username().is_empty() || url.password().is_some()
}
