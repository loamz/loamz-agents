//! What happens in the systems a workspace is connected to, as messages on topics. A connection is read while it has a secret to read
//! with and something in the workspace listens to one of its topics. Every event is published once, whichever server reads it.

use std::time::Duration;

use loamz_agents_integration::{Event, EventSource};
use loamz_agents_kernel::Topic;
use loamz_agents_stores::{FeedConnection, FeedPage, Item};
use tokio::{task::JoinHandle, time::MissedTickBehavior};

use crate::{
    error::{Error, Result},
    state::Shared,
};

/// Pages read from one connection in one look. What is left waits for the next.
const MAX_PAGES: usize = 5;

pub fn spawn(app: Shared, every: Duration) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(error) = look(&app).await {
                tracing::error!(%error, "could not look for events of connections");
            }
        }
    })
}

async fn look(app: &Shared) -> Result<()> {
    for kind in app.connections.kinds() {
        let Some(source) = kind.events() else {
            continue;
        };
        let kind = kind.about().kind;
        for connection in app.feed.listening(kind, source.topics()).await? {
            // One that cannot be read does not stop the others.
            if let Err(error) = read(app, source, &connection).await {
                let FeedConnection {
                    workspace,
                    connection,
                } = &connection;
                tracing::warn!(%workspace, %connection, %error, "could not read the events of a connection");
            }
        }
    }
    Ok(())
}

async fn read(app: &Shared, source: &dyn EventSource, from: &FeedConnection) -> Result<()> {
    let (feed, connections) = (&app.feed, &app.connections);
    let connection = connections.find(&from.workspace, &from.connection).await?;
    let link = connection.ok_or(Error::NotFound)?.link;

    let Some(mut cursor) = feed.cursor(&from.connection).await? else {
        // Start from now: what happened before anyone listened starts nothing.
        let now = source.events(link.as_ref(), None).await?;
        return Ok(feed.begin(&from.connection, &now.next).await?);
    };
    for _ in 0..MAX_PAGES {
        let page = source.events(link.as_ref(), Some(&cursor)).await?;
        if page.next == cursor {
            break;
        }
        let items: Vec<Item> = page.items.into_iter().filter_map(item_of).collect();
        let read = FeedPage {
            from: &cursor,
            to: &page.next,
            items: &items,
        };
        if !feed.take(from, &read).await? {
            break;
        }
        cursor = page.next;
    }
    Ok(())
}

fn item_of(event: Event) -> Option<Item> {
    Some(Item {
        topic: Topic::new(event.topic).ok()?,
        id: event.id,
        body: event.body,
    })
}
