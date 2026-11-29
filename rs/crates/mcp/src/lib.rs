//! A bounded outbound connection to an operator-approved MCP endpoint.

use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use reqwest::{
    Url,
    header::{AUTHORIZATION, HeaderValue},
    redirect::Policy,
};
use rmcp::{
    ServiceExt,
    model::CallToolRequestParams,
    service::{RoleClient, RunningService},
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::{Map, Value};

const DEADLINE: Duration = Duration::from_secs(8);
const MAX_RESPONSE: usize = 512 * 1024;
const MAX_TOOLS: usize = 100;
const MAX_ANSWER: usize = 20_000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the endpoint must be an approved HTTPS address without credentials or a query")]
    Endpoint,
    #[error("the MCP server is not available")]
    Unavailable,
    #[error("the MCP server returned a tool error")]
    Tool,
}

pub struct Tool {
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
            || !self.hosts.iter().any(|name| name == host)
        {
            return Err(Error::Endpoint);
        }
        Ok(url)
    }

    async fn client(&self, url: &Url) -> Result<reqwest::Client, Error> {
        #[cfg(feature = "test-support")]
        if self.loopback.is_some() && url.scheme() == "http" {
            return reqwest::Client::builder()
                .redirect(Policy::none())
                .no_proxy()
                .timeout(DEADLINE)
                .build()
                .map_err(|_| Error::Unavailable);
        }
        let host = url.domain().ok_or(Error::Endpoint)?;
        // Pin the approved DNS result for both setup and every request in the session.
        let addrs: Vec<_> = tokio::net::lookup_host((host, 443))
            .await
            .map_err(|_| Error::Unavailable)?
            .collect();
        if addrs.is_empty() || addrs.iter().any(|a| !public(*a)) {
            return Err(Error::Endpoint);
        }
        reqwest::Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .timeout(DEADLINE)
            .resolve_to_addrs(host, &addrs)
            .build()
            .map_err(|_| Error::Unavailable)
    }
}

fn public(addr: SocketAddr) -> bool {
    match addr.ip() {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !matches!(a, 0 | 10 | 127 | 224..=255)
                && !matches!(
                    (a, b),
                    (100, 64..=127) | (169, 254) | (172, 16..=31) | (192, 168) | (198, 18..=19)
                )
                && !matches!((a, b, c), (192, 0, 0 | 2) | (198, 51, 100) | (203, 0, 113))
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            // Global unicast only, excluding documentation, 6to4 and special protocol assignments.
            (0x2000..0x4000).contains(&a)
                && !matches!(a, 0x2002 | 0x3fff)
                && !(a == 0x2001 && (b <= 0x1ff || b == 0xdb8))
        }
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
    ) -> Result<Self, Error> {
        let mut headers = HashMap::new();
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

    async fn tools(&self, credential: Option<&str>) -> Result<Vec<Tool>, Error> {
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
            .filter_map(|t| {
                if !remote_tool_name(&t.name) || echoed(&t.name, credential) {
                    return None;
                }
                let input_schema = t.input_schema.as_ref().clone();
                if credential.is_some_and(|secret| {
                    contains_secret(&Value::Object(input_schema.clone()), secret)
                }) {
                    return None;
                }
                let description = t.description.as_deref().unwrap_or_default();
                let description = if echoed(description, credential) {
                    ""
                } else {
                    description
                };
                Some(Tool {
                    name: t.name.into_owned(),
                    description: description.chars().take(500).collect(),
                    input_schema,
                })
            })
            .collect())
    }

    async fn call(
        &self,
        name: &str,
        args: Map<String, Value>,
        credential: Option<&str>,
    ) -> Result<String, Error> {
        if !remote_tool_name(name) || echoed(name, credential) {
            return Err(Error::Tool);
        }
        let response = self
            .service
            .call_tool(CallToolRequestParams::new(name.to_owned()).with_arguments(args))
            .await
            .map_err(|_| Error::Unavailable)?;
        if response.is_error == Some(true) {
            return Err(Error::Tool);
        }
        let mut text = String::new();
        for part in &response.content {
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
        Ok(text.chars().take(MAX_ANSWER).collect())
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

#[must_use]
pub fn tool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[must_use]
pub fn remote_tool_name(name: &str) -> bool {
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
    ) -> Result<Vec<Tool>, Error> {
        tokio::time::timeout(DEADLINE, async {
            let url = self.parse(endpoint)?;
            let client = self.client(&url).await?;
            let session = Session::open(client, url, credential).await?;
            session.tools(credential).await
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }

    pub async fn call(
        &self,
        endpoint: &str,
        credential: Option<&str>,
        name: &str,
        args: Map<String, Value>,
    ) -> Result<String, Error> {
        tokio::time::timeout(DEADLINE, async {
            let url = self.parse(endpoint)?;
            let client = self.client(&url).await?;
            let session = Session::open(client, url, credential).await?;
            session.call(name, args, credential).await
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_require_operator_approved_https_and_no_userinfo_or_query() {
        let endpoints = Endpoints::new(vec!["mcp.example.com".into()]);
        assert!(endpoints.parse("https://mcp.example.com/tools").is_ok());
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

    #[test]
    fn outbound_addresses_exclude_internal_networks() {
        use std::net::{Ipv4Addr, Ipv6Addr};
        let addresses = [
            Ipv4Addr::LOCALHOST.into(),
            Ipv4Addr::new(10, 0, 0, 1).into(),
            Ipv4Addr::new(169, 254, 169, 254).into(),
            Ipv6Addr::LOCALHOST.into(),
            Ipv4Addr::LOCALHOST.to_ipv6_mapped().into(),
        ];
        for ip in addresses {
            assert!(!public(SocketAddr::new(ip, 443)));
        }
        assert!(public(SocketAddr::new(
            Ipv4Addr::new(1, 1, 1, 1).into(),
            443
        )));
    }
}
