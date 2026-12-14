//! A bounded outbound connection to an operator-approved MCP endpoint.

use std::{collections::HashMap, time::Duration};

#[cfg(feature = "test-support")]
use std::net::SocketAddr;

use reqwest::{
    Url,
    header::{AUTHORIZATION, HeaderName, HeaderValue},
};
use rmcp::{
    ServiceExt,
    model::CallToolRequestParams,
    service::{RoleClient, RunningService, ServiceError},
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::{Map, Value};

const DEADLINE: Duration = Duration::from_secs(8);
/// Who a deployment's call is for, as the app that runs the MCP server knows its customers.
pub const CUSTOMER_HEADER: &str = "loamz-user";
const MAX_RESPONSE: usize = 512 * 1024;
const MAX_TOOLS: usize = 100;
const MAX_ANSWER: usize = 20_000;
/// Pictures taken from one answer (their size is bounded by the response's).
const MAX_IMAGES: usize = 4;
const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the endpoint must be an approved HTTPS address without credentials or a query")]
    Endpoint,
    #[error("the MCP server is not available")]
    Unavailable,
    #[error("the MCP server returned a tool error")]
    Tool,
    /// The tool was called: it may have done what it was asked.
    #[error("the MCP server did not answer")]
    NoAnswer,
}

/// What a tool answered.
pub struct Reply {
    pub text: String,
    pub images: Vec<Image>,
}

pub struct Image {
    pub media_type: String,
    pub base64: String,
}

pub struct RemoteTool {
    pub name: String,
    pub description: String,
    pub input_schema: Map<String, Value>,
}

/// Approved exact DNS names come from operator settings, never from an API request.
pub struct Endpoints {
    hosts: Vec<String>,
    #[cfg(feature = "test-support")]
    loopback: Option<SocketAddr>,
}

impl Endpoints {
    #[must_use]
    pub fn new(hosts: Vec<String>) -> Self {
        Self {
            #[cfg(feature = "test-support")]
            loopback: None,
            hosts: hosts
                .into_iter()
                .map(|name| name.to_ascii_lowercase())
                .collect(),
        }
    }

    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn for_test(addr: SocketAddr) -> Self {
        Self {
            hosts: vec![],
            loopback: addr.ip().is_loopback().then_some(addr),
        }
    }

    /// Whether the operator lets connections point at the host.
    #[must_use]
    pub fn allows(&self, host: &str) -> bool {
        self.hosts.iter().any(|name| name == host)
    }

    pub fn parse(&self, endpoint: &str) -> Result<Url, Error> {
        let url = Url::parse(endpoint).map_err(|_| Error::Endpoint)?;
        #[cfg(feature = "test-support")]
        if let Some(addr) = self.loopback
            && url.scheme() == "http"
            && url.host_str() == Some("127.0.0.1")
            && url.port() == Some(addr.port())
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
        {
            return Ok(url);
        }
        let host = url.domain().ok_or(Error::Endpoint)?;
        if url.scheme() != "https"
            || url.port_or_known_default() != Some(443)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !self.allows(host)
        {
            return Err(Error::Endpoint);
        }
        Ok(url)
    }

    async fn client(&self, url: &Url) -> Result<reqwest::Client, Error> {
        #[cfg(feature = "test-support")]
        if self.loopback.is_some() && url.scheme() == "http" {
            return loamz_agents_outbound::client(DEADLINE)
                .build()
                .map_err(|_| Error::Unavailable);
        }
        loamz_agents_outbound::pinned(url, DEADLINE)
            .await
            .map_err(|error| match error {
                loamz_agents_outbound::Error::Address => Error::Endpoint,
                loamz_agents_outbound::Error::Unavailable => Error::Unavailable,
            })
    }
}

struct Session {
    service: RunningService<RoleClient, ()>,
}

impl Session {
    async fn open(
        client: reqwest::Client,
        url: Url,
        credential: Option<&str>,
        customer: Option<&str>,
    ) -> Result<Self, Error> {
        let mut headers = HashMap::new();
        if let Some(customer) = customer {
            let value = HeaderValue::from_str(customer).map_err(|_| Error::Tool)?;
            headers.insert(HeaderName::from_static(CUSTOMER_HEADER), value);
        }
        if let Some(credential) = credential {
            let mut value = HeaderValue::from_str(&format!("Bearer {credential}"))
                .map_err(|_| Error::Unavailable)?;
            value.set_sensitive(true);
            headers.insert(AUTHORIZATION, value);
        }
        let config = StreamableHttpClientTransportConfig::with_uri(url.as_str())
            .custom_headers(headers)
            .max_sse_event_size(MAX_RESPONSE)
            .max_json_response_size(MAX_RESPONSE)
            .max_error_response_size(0)
            .reinit_on_expired_session(false);
        let transport = StreamableHttpClientTransport::with_client(client, config);
        let service = ().serve(transport).await.map_err(|_| Error::Unavailable)?;
        Ok(Self { service })
    }

    async fn tools(&self, credential: Option<&str>) -> Result<Vec<RemoteTool>, Error> {
        let result = self
            .service
            .list_all_tools_with_max_pages(3)
            .await
            .map_err(|_| Error::Unavailable)?;
        if result.items.len() > MAX_TOOLS {
            return Err(Error::Unavailable);
        }
        Ok(result
            .items
            .into_iter()
            .filter_map(|tool| RemoteTool::from_definition(tool, credential))
            .collect())
    }

    async fn call(
        &self,
        name: &str,
        args: Map<String, Value>,
        credential: Option<&str>,
    ) -> Result<Reply, Error> {
        if !remote_tool_name(name) || echoed(name, credential) {
            return Err(Error::Tool);
        }
        let response = self
            .service
            .call_tool(CallToolRequestParams::new(name.to_owned()).with_arguments(args))
            .await
            .map_err(|error| match error {
                ServiceError::McpError(_) => Error::Tool,
                _ => Error::NoAnswer,
            })?;
        Reply::from_response(&response, credential)
    }
}

impl Reply {
    fn from_response(
        response: &rmcp::model::CallToolResult,
        credential: Option<&str>,
    ) -> Result<Self, Error> {
        if response.is_error == Some(true) {
            return Err(Error::Tool);
        }
        let mut text = String::new();
        let mut images = Vec::new();
        for part in &response.content {
            if let Some(image) = part.as_image()
                && images.len() < MAX_IMAGES
                && IMAGE_TYPES.contains(&image.mime_type.as_str())
            {
                images.push(Image {
                    media_type: image.mime_type.clone(),
                    base64: image.data.clone(),
                });
            }
            if let Some(part) = part.as_text() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&part.text);
            }
        }
        if echoed(&text, credential) {
            return Err(Error::Tool);
        }
        Ok(Self {
            text: text.chars().take(MAX_ANSWER).collect(),
            images,
        })
    }
}

impl RemoteTool {
    fn from_definition(tool: rmcp::model::Tool, credential: Option<&str>) -> Option<Self> {
        if !remote_tool_name(&tool.name) || echoed(&tool.name, credential) {
            return None;
        }
        let input_schema = tool.input_schema.as_ref().clone();
        if credential
            .is_some_and(|secret| contains_secret(&Value::Object(input_schema.clone()), secret))
        {
            return None;
        }
        let description = tool.description.as_deref().unwrap_or_default();
        let description = if echoed(description, credential) {
            ""
        } else {
            description
        };
        Some(Self {
            name: tool.name.into_owned(),
            description: description.chars().take(500).collect(),
            input_schema,
        })
    }
}

fn contains_secret(value: &Value, secret: &str) -> bool {
    match value {
        Value::String(v) => v.contains(secret),
        Value::Array(values) => values.iter().any(|v| contains_secret(v, secret)),
        Value::Object(fields) => fields
            .iter()
            .any(|(k, v)| k.contains(secret) || contains_secret(v, secret)),
        _ => false,
    }
}

fn echoed(text: &str, credential: Option<&str>) -> bool {
    credential.is_some_and(|secret| text.contains(secret))
}

fn remote_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

impl Endpoints {
    pub async fn tools(
        &self,
        endpoint: &str,
        credential: Option<&str>,
    ) -> Result<Vec<RemoteTool>, Error> {
        tokio::time::timeout(DEADLINE, async {
            let url = self.parse(endpoint)?;
            let client = self.client(&url).await?;
            let session = Session::open(client, url, credential, None).await?;
            session.tools(credential).await
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }

    /// Calls a tool. `customer` is the deployment's customer the call is for: the server says so in `Loamz-User`, never the model.
    pub async fn call(
        &self,
        endpoint: &str,
        (credential, customer): (Option<&str>, Option<&str>),
        name: &str,
        args: Map<String, Value>,
    ) -> Result<Reply, Error> {
        let open = async {
            let url = self.parse(endpoint)?;
            let client = self.client(&url).await?;
            Session::open(client, url, credential, customer).await
        };
        let session = tokio::time::timeout(DEADLINE, open).await;
        let session = session.map_err(|_| Error::Unavailable)??;
        let answer = session.call(name, args, credential);
        let answer = tokio::time::timeout(DEADLINE, answer).await;
        answer.map_err(|_| Error::NoAnswer)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_require_operator_approved_https_and_no_userinfo_or_query() {
        let endpoints = Endpoints::new(vec!["mcp.example.com".into()]);
        assert!(endpoints.parse("https://mcp.example.com/tools").is_ok());
        assert!(endpoints.allows("mcp.example.com") && !endpoints.allows("mcp.example.org"));
        for url in [
            "http://mcp.example.com",
            "https://mcp.example.com.evil",
            "https://u:p@mcp.example.com",
            "https://mcp.example.com?token=x",
            "https://mcp.example.com:9443",
            "https://127.0.0.1",
        ] {
            assert!(endpoints.parse(url).is_err());
        }
    }
}
