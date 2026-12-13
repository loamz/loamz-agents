//! What happens in an outside system, read page by page and published on topics of the workspace.

use async_trait::async_trait;

use crate::{Link, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub topic: &'static str, // One of the source's own topics
    pub id: String,          // Its id over there: the same event is published once
    pub body: String,
}

pub struct EventPage {
    pub items: Vec<Event>,
    pub next: String, // Where the following page starts
}

#[async_trait]
pub trait EventSource: Send + Sync {
    /// The topics it publishes on. They are its own: nobody else may publish there.
    fn topics(&self) -> &'static [&'static str];

    /// What came after `cursor`. Without one, nothing but where the feed stands now.
    async fn events(&self, link: &dyn Link, cursor: Option<&str>) -> Result<EventPage>;
}
