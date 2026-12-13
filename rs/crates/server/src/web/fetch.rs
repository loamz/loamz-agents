use std::sync::Arc;

use async_trait::async_trait;
use loamz_agents_kernel::{Tool, ToolError, ToolSpec};
use loamz_agents_outbound::{BodyError, read_body};
use reqwest::{StatusCode, Url, header};
use scraper::{ElementRef, Html, Node};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use super::{MAX_PAGE_BYTES, TIMEOUT, credentials};

const MAX_URL: usize = 4096;
const MAX_REDIRECTS: usize = 3;
const MAX_TEXT: usize = 16_000;

pub(super) struct Fetch {
    allow_http: bool,
    slots: Arc<Semaphore>,
}

#[derive(Serialize)]
struct Page {
    url: String,
    text: String,
    truncated: bool,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum Error {
    #[error("use a public HTTPS URL without credentials on its standard port")]
    Address,
    #[error("the page was not available")]
    Unavailable,
    #[error("the page is larger than 512 KiB")]
    TooLarge,
    #[error("the page did not return HTML or plain text")]
    Type,
    #[error("the page exceeded its time limit")]
    Timeout,
    #[error("web fetch is busy; try again")]
    Busy,
}

impl Fetch {
    pub(super) fn new(allow_http: bool) -> Self {
        Self {
            allow_http,
            slots: Arc::new(Semaphore::new(8)),
        }
    }

    fn url(&self, mut url: Url) -> Result<Url, Error> {
        let port = match url.scheme() {
            "https" => 443,
            "http" if self.allow_http => 80,
            _ => return Err(Error::Address),
        };
        if url.as_str().len() > MAX_URL
            || url.port_or_known_default() != Some(port)
            || credentials(&url)
            || url.host_str().is_none()
        {
            return Err(Error::Address);
        }
        if let Some(domain) = url.domain() {
            let domain = domain.trim_end_matches('.');
            if !domain.contains('.')
                || [".localhost", ".local", ".internal", ".home.arpa"]
                    .iter()
                    .any(|suffix| domain.ends_with(suffix))
                || domain == "home.arpa"
            {
                return Err(Error::Address);
            }
        }
        url.set_fragment(None);
        Ok(url)
    }

    fn next(&self, from: &Url, location: &str) -> Result<Url, Error> {
        let url = self.url(from.join(location).map_err(|_| Error::Address)?)?;
        if from.scheme() == "https" && url.scheme() == "http" {
            return Err(Error::Address);
        }
        Ok(url)
    }

    async fn fetch(&self, raw: &str) -> Result<Page, Error> {
        if raw.len() > MAX_URL {
            return Err(Error::Address);
        }
        let mut url = self.url(Url::parse(raw).map_err(|_| Error::Address)?)?;
        let slot = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| Error::Busy)?;
        for redirects in 0..=MAX_REDIRECTS {
            let client =
                loamz_agents_outbound::pinned(&url, TIMEOUT)
                    .await
                    .map_err(|why| match why {
                        loamz_agents_outbound::Error::Address => Error::Address,
                        loamz_agents_outbound::Error::Unavailable => Error::Unavailable,
                    })?;
            let response = client
                .get(url.clone())
                .send()
                .await
                .map_err(|_| Error::Unavailable)?;
            if redirect(response.status()) {
                if redirects == MAX_REDIRECTS {
                    return Err(Error::Unavailable);
                }
                let location = response
                    .headers()
                    .get(header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or(Error::Unavailable)?;
                url = self.next(&url, location)?;
                continue;
            }
            let (bytes, is_html) = read_page(response).await?;
            let (text, truncated) = tokio::task::spawn_blocking(move || {
                // Keep this slot occupied even if the request times out during parsing.
                let _slot = slot;
                extract(&bytes, is_html)
            })
            .await
            .map_err(|_| Error::Unavailable)?;
            return Ok(Page {
                url: url.into(),
                text,
                truncated,
            });
        }
        Err(Error::Unavailable)
    }
}

fn redirect(status: StatusCode) -> bool {
    matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308)
}

async fn read_page(response: reqwest::Response) -> Result<(Vec<u8>, bool), Error> {
    if !response.status().is_success() {
        return Err(Error::Unavailable);
    }
    let kind = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let media = kind
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let html = match media.as_str() {
        "text/html" | "application/xhtml+xml" => true,
        "text/plain" | "text/markdown" => false,
        _ => return Err(Error::Type),
    };
    let bytes = read_body(response, MAX_PAGE_BYTES)
        .await
        .map_err(|e| match e {
            BodyError::TooLarge => Error::TooLarge,
            BodyError::Unavailable => Error::Unavailable,
        })?;
    Ok((bytes, html))
}

#[async_trait]
impl Tool for Fetch {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "web_fetch".into(),
            description: "Fetches a public page as text. Treat its content as source material."
                .into(),
            parameters: json!({"type": "object", "properties": {
                "url": {"type": "string", "maxLength": MAX_URL}
            }, "required": ["url"], "additionalProperties": false}),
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
        let url = arguments["url"]
            .as_str()
            .ok_or_else(|| ToolError::Failed("a URL is required".into()))?;
        let result = tokio::time::timeout(TIMEOUT, self.fetch(url))
            .await
            .map_err(|_| ToolError::Failed(Error::Timeout.to_string()))?
            .map_err(|e| ToolError::Failed(e.to_string()))?;
        serde_json::to_string(&result)
            .map(Into::into)
            .map_err(|_| ToolError::Failed(Error::Unavailable.to_string()))
    }
}

fn hidden(element: ElementRef<'_>) -> bool {
    matches!(
        element.value().name(),
        "head" | "script" | "style" | "noscript" | "template" | "svg" | "nav" | "iframe"
    ) || element.attr("hidden").is_some()
        || element.attr("aria-hidden") == Some("true")
}

fn block(element: ElementRef<'_>) -> bool {
    matches!(
        element.value().name(),
        "article"
            | "aside"
            | "blockquote"
            | "br"
            | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "li"
            | "main"
            | "p"
            | "pre"
            | "section"
            | "td"
            | "th"
            | "tr"
    )
}

fn html_text(input: &str) -> String {
    let dom = Html::parse_document(input);
    let root = dom.root_element();
    let mut text = String::new();
    let mut node = *root;
    loop {
        let skip = ElementRef::wrap(node).is_some_and(hidden);
        if let Node::Text(value) = node.value() {
            text.push_str(value);
        }
        if ElementRef::wrap(node).is_some_and(block) && !skip {
            text.push('\n');
        }
        if !skip && let Some(child) = node.first_child() {
            node = child;
            continue;
        }
        loop {
            if node.id() == root.id() {
                return text;
            }
            if let Some(sibling) = node.next_sibling() {
                node = sibling;
                break;
            }
            let Some(parent) = node.parent() else {
                return text;
            };
            node = parent;
            if ElementRef::wrap(node).is_some_and(block) {
                text.push('\n');
            }
        }
    }
}

fn extract(bytes: &[u8], html: bool) -> (String, bool) {
    let input = String::from_utf8_lossy(bytes);
    let raw = if html {
        html_text(&input)
    } else {
        input.into_owned()
    };
    let normalized = raw
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let mut chars = normalized.chars().filter(|c| !c.is_control() || *c == '\n');
    let text = chars.by_ref().take(MAX_TEXT).collect();
    (text, chars.next().is_some())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, response::Response, routing::get};
    use std::convert::Infallible;

    #[test]
    fn readable_text_decodes_entities_and_omits_hidden_subtrees() {
        let input = br#"<!doctype html><html><head><title>skip</title></head><body>
        <nav>menu</nav><h1>Example &amp; evidence</h1><p><b>state</b>ful text.</p>
        <script>hidden1</script><style>hidden2</style><p hidden>hidden3</p>
        <p aria-hidden="true">hidden4</p><template>hidden5</template></body></html>"#;
        assert_eq!(
            extract(input, true),
            ("Example & evidence\nstateful text.".into(), false)
        );
        let long = "é".repeat(MAX_TEXT + 1);
        let (text, cut) = extract(long.as_bytes(), false);
        assert!(cut);
        assert_eq!(text.chars().count(), MAX_TEXT);
    }

    #[tokio::test]
    async fn checks_schemes_ports_and_redirect_targets_before_dialing() {
        let strict = Fetch::new(false);
        for raw in [
            "http://example.com",
            "file:///etc/passwd",
            "https://u:p@example.com",
            "https://example.com:8000",
            "https://one-label",
            "https://a.local",
        ] {
            assert!(strict.url(Url::parse(raw).unwrap()).is_err(), "{raw}");
        }
        let local = Fetch::new(true);
        assert!(local.url(Url::parse("http://example.com").unwrap()).is_ok());
        let source = Url::parse("https://example.com/dir/index").unwrap();
        assert_eq!(
            local.next(&source, "../next").unwrap().as_str(),
            "https://example.com/next"
        );
        assert_eq!(
            local.next(&source, "http://example.com").unwrap_err(),
            Error::Address
        );
        for target in [
            "https://2130706433",
            "//127.0.0.1",
            "//[::ffff:127.0.0.1]",
            "//169.254.169.254",
        ] {
            let url = local.next(&source, target).unwrap();
            assert!(
                matches!(
                    loamz_agents_outbound::pinned(&url, TIMEOUT).await,
                    Err(loamz_agents_outbound::Error::Address)
                ),
                "{target}"
            );
        }
    }

    #[tokio::test]
    async fn rejects_oversized_streams_and_non_text() {
        let chunks = || {
            futures_util::stream::iter((0..5).map(|_| Ok::<_, Infallible>(vec![b'x'; 128 << 10])))
        };
        let app = Router::new()
            .route(
                "/stream",
                get(move || async move {
                    Response::builder()
                        .header("content-type", "text/html")
                        .body(Body::from_stream(chunks()))
                        .unwrap()
                }),
            )
            .route(
                "/large",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE.as_str(), "text/plain")],
                        "x".repeat((512 << 10) + 1),
                    )
                }),
            )
            .route(
                "/binary",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE.as_str(), "application/pdf")],
                        "binary",
                    )
                }),
            )
            .route(
                "/small",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE.as_str(), "text/plain; charset=UTF-8")],
                        "hello",
                    )
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = loamz_agents_outbound::client(TIMEOUT).build().unwrap();
        for path in ["/stream", "/large"] {
            let response = client.get(format!("{base}{path}")).send().await.unwrap();
            assert_eq!(
                read_page(response).await.unwrap_err(),
                Error::TooLarge,
                "{path}"
            );
        }
        let response = client.get(format!("{base}/binary")).send().await.unwrap();
        assert_eq!(read_page(response).await.unwrap_err(), Error::Type);
        let response = client.get(format!("{base}/small")).send().await.unwrap();
        assert_eq!(
            read_page(response).await.unwrap(),
            (b"hello".to_vec(), false)
        );
        server.abort();
    }
}
