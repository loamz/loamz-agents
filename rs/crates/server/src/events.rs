//! Data's events as topics. Where a workspace has a workflow identity and a workflow listens to a `data.` topic, the server reads
//! Data's feed of the workspace as that identity (so only what it may see) and publishes each event to `data.<kind>`:
//! `data.run.succeeded`, `data.run.failed`, `data.table.committed`, `data.file.arrived`. The event is the run's input.

use std::time::Duration;

use loamz_agents_kernel::Topic;
use loamz_agents_stores::Item;
use serde::Deserialize;
use serde_json::Value;

use crate::{data::Data, state::Shared};

/// Topics that start so are Data's: nobody else publishes to them.
pub const PREFIX: &str = "data.";
/// The kinds of event Data's feed carries.
const KINDS: [&str; 4] = [
    "run.succeeded",
    "run.failed",
    "table.committed",
    "file.arrived",
];
/// Who the messages are from.
const SOURCE: &str = "data/events";
/// Pages read from one workspace in one look; what is left waits for the next.
const MAX_PAGES: usize = 5;

#[derive(Deserialize)]
struct Page {
    items: Vec<Value>,
    next: String,
}

pub fn spawn(app: Shared, every: Duration) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(why) = look(&app).await {
                tracing::error!(error = %why, "could not look for Data events");
            }
        }
    })
}

async fn look(app: &Shared) -> Result<(), String> {
    let Some(data) = &app.data else {
        return Ok(());
    };
    let topics: Vec<String> = KINDS.iter().map(|k| format!("{PREFIX}{k}")).collect();
    let topics: Vec<&str> = topics.iter().map(String::as_str).collect();
    for workspace in app
        .feed
        .listening(&topics)
        .await
        .map_err(|e| e.to_string())?
    {
        // One workspace that cannot be read does not stop the others.
        if let Err(why) = read(app, data, &workspace).await {
            tracing::warn!(%workspace, reason = %why, "could not read the workspace's events");
        }
    }
    Ok(())
}

async fn read(app: &Shared, data: &Data, workspace: &str) -> Result<(), String> {
    let Some(token) = crate::identity::token(app, workspace)
        .await
        .map_err(|e| e.to_string())?
    else {
        return Ok(());
    };
    let feed = format!("/api/v1/workspaces/{workspace}/events");
    let Some(mut from) = app
        .feed
        .cursor(workspace)
        .await
        .map_err(|e| e.to_string())?
    else {
        // Start from now: what happened before anyone listened starts nothing.
        let now = page(data, &token, &format!("{feed}?latest=true")).await?;
        return app
            .feed
            .begin(workspace, &now.next)
            .await
            .map_err(|e| e.to_string());
    };
    for _ in 0..MAX_PAGES {
        // Data's cursor is a time and an id; anything else is not put into an address.
        if !from
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-'))
        {
            return Err("Data's cursor was not readable".into());
        }
        let got = page(data, &token, &format!("{feed}?limit=100&after={from}")).await?;
        if got.next == from {
            break;
        }
        let items = got.items.iter().filter_map(item).collect::<Vec<_>>();
        if !app
            .feed
            .take(workspace, &from, &got.next, SOURCE, &items)
            .await
            .map_err(|e| e.to_string())?
        {
            break;
        }
        from = got.next;
    }
    Ok(())
}

async fn page(data: &Data, token: &str, path: &str) -> Result<Page, String> {
    let value = data.as_principal(token, path).await?;
    serde_json::from_value(value).map_err(|e| format!("Data's events were not readable: {e}"))
}

fn item(event: &Value) -> Option<Item> {
    let kind = event["kind"].as_str()?;
    let kind = KINDS.iter().find(|k| **k == kind)?;
    Some(Item {
        topic: Topic::new(&format!("{PREFIX}{kind}")).ok()?,
        kind: (*kind).to_owned(),
        body: event.to_string(),
    })
}
