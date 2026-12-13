//! What happens in a Data workspace, as topics. It is read as the connection's service principal, so only what that one may see arrives.

use async_trait::async_trait;
use loamz_agents_integration::{ActingAs, Error, Event, EventPage, EventSource, Link, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::client::Data;

const TOPIC_PREFIX: &str = "data.";
static TOPICS: [&str; 4] = [
    "data.run.succeeded",
    "data.run.failed",
    "data.table.committed",
    "data.file.arrived",
];
const PAGE_SIZE: u32 = 100;

#[derive(Deserialize)]
struct Page {
    items: Vec<Value>,
    next: String,
}

/// Data's cursor is a time and an id. Anything else is not put into an address.
fn is_cursor(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-'))
}

/// Kinds of events that this version does not know are left out.
fn event_of(item: &Value) -> Option<Event> {
    let kind = item["kind"].as_str()?;
    let topic = TOPICS
        .into_iter()
        .find(|topic| topic.strip_prefix(TOPIC_PREFIX) == Some(kind))?;
    Some(Event {
        topic,
        id: item["id"].as_str()?.to_owned(),
        body: item.to_string(),
    })
}

#[async_trait]
impl EventSource for Data {
    fn topics(&self) -> &'static [&'static str] {
        &TOPICS
    }

    async fn events(&self, link: &dyn Link, cursor: Option<&str>) -> Result<EventPage> {
        let path = match cursor {
            None => "/events?latest=true".to_owned(),
            Some(after) if is_cursor(after) => format!("/events?limit={PAGE_SIZE}&after={after}"),
            Some(_) => {
                return Err(Error::Unavailable(
                    "the place in Loamz Data's events was not readable".into(),
                ));
            }
        };

        let session = self.session(link, &ActingAs::Service, None).await?;
        let page = self.get(&session, &path).await?;
        let page: Page = serde_json::from_value(page).map_err(|error| {
            Error::Unavailable(format!("Loamz Data's events were not readable: {error}"))
        })?;
        Ok(EventPage {
            items: page.items.iter().filter_map(event_of).collect(),
            next: page.next,
        })
    }
}
