#![allow(clippy::expect_used, clippy::too_many_lines)]
use crate::common;

use axum::http::StatusCode;
use common::{DATA_CONNECTION, Mode, imported, server_with, token};
use serde_json::{Value, json};

/// A folder of a volume in Loamz Data.
fn from_data() -> Value {
    json!({"connection_id": DATA_CONNECTION, "volume": "v1", "path": "flowers"})
}

#[tokio::test]
async fn collections_index_and_search_with_source_rights_and_an_agent_tool() {
    let s = server_with(None, Mode::SearchesThenSays).await;
    let ana = token("ana");
    let bob = token("bob");
    let base = "/api/v1/workspaces/w1";
    let collections = format!("{base}/collections");
    let made = s
        .call(
            "POST",
            &collections,
            Some(&ana),
            Some(json!({"name":"Flowers"})),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let collection = made.json();
    let id = collection["id"].as_str().expect("id");
    let one = format!("{collections}/{id}");
    let job = imported(&s, &one, &ana, from_data()).await;
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(
        (
            &job["total"],
            &job["done"],
            &job["indexed"],
            &job["unchanged"]
        ),
        (&json!(4), &json!(4), &json!(2), &json!(0))
    );
    let listed = s
        .call("GET", &format!("{one}/documents"), Some(&ana), None)
        .await
        .json();
    let sources: Vec<_> = listed
        .as_array()
        .expect("documents")
        .iter()
        .map(|d| d["source"].as_str().expect("source").to_owned())
        .collect();
    assert_eq!(sources, ["flowers/report.pdf", "flowers/tulips.md"]);
    assert_eq!(
        (&job["connection_id"], &job["volume"]),
        (&json!(DATA_CONNECTION), &json!("v1"))
    );
    // What was not indexed is named, with why; a file with a page that could not be read says which.
    assert_eq!(
        job["left_out"],
        json!([
            {"path": "flowers/scan.pdf", "reason": "this file is damaged"},
            {"path": "flowers/song.mp3", "reason": "not a kind of file that is read"}
        ])
    );
    assert_eq!(
        job["incomplete"],
        json!([{"path": "flowers/report.pdf", "unread_pages": [2]}])
    );
    // Importing again embeds nothing that has not changed.
    let again = imported(&s, &one, &ana, from_data()).await;
    assert_eq!(
        (&again["state"], &again["indexed"], &again["unchanged"]),
        (&json!("done"), &json!(0), &json!(2))
    );
    let latest = s
        .call("GET", &format!("{one}/imports"), Some(&ana), None)
        .await
        .json();
    assert_eq!(latest.as_array().expect("imports").len(), 2);
    // Who may not read the volume in Data is told what is missing, and a connection of another workspace is not there.
    let refused = async |body: Value| {
        s.call("POST", &format!("{one}/import"), Some(&ana), Some(body))
            .await
    };
    let missing = refused(json!({"connection_id": "another", "volume": "v1", "path": ""})).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND, "{}", missing.body);
    // Only the collection's owner sees how its imports went.
    let hidden = s
        .call("GET", &format!("{one}/imports"), Some(&bob), None)
        .await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
    let search = json!({"question":"tulips"});
    let found = s
        .call(
            "POST",
            &format!("{one}/search"),
            Some(&ana),
            Some(search.clone()),
        )
        .await;
    assert_eq!(found.json()[0]["source"], "flowers/tulips.md");
    let denied = s
        .call(
            "POST",
            &format!("{one}/search"),
            Some(&bob),
            Some(search.clone()),
        )
        .await;
    assert_eq!(denied.json(), json!([]), "{}", denied.body);
    for (workspace, user) in [("w2", &bob), ("w1", &token("outside"))] {
        let answer = s
            .call(
                "POST",
                &format!("/api/v1/workspaces/{workspace}/collections/{id}/search"),
                Some(user),
                Some(search.clone()),
            )
            .await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND);
    }

    let a = s.call("POST", &format!("{base}/agents"), Some(&ana), Some(json!({
        "name": "Botanist", "instructions": "Answer about plants", "tools": ["search_knowledge"],
        "connections": {"loamz-data": ["c1"]}, "knowledge": [id]
    }))).await;
    assert_eq!(a.status, StatusCode::CREATED, "{}", a.body);
    let a = a.json();
    let sent = s.ask(base, &ana, &a["id"], "Tell me about tulips").await;
    assert!(sent.body.contains("flowers/tulips.md"), "{}", sent.body);
    assert!(sent.body.contains("run.completed"), "{}", sent.body);
}

#[tokio::test]
async fn an_agent_opens_the_page_a_passage_came_from() {
    let s = server_with(None, Mode::ViewsPageThenSays).await;
    let ana = token("ana");
    let base = "/api/v1/workspaces/w1";
    let id = s
        .call(
            "POST",
            &format!("{base}/collections"),
            Some(&ana),
            Some(json!({"name": "Flowers"})),
        )
        .await
        .json()["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let one = format!("{base}/collections/{id}");
    imported(&s, &one, &ana, from_data()).await;
    let found = s
        .call(
            "POST",
            &format!("{one}/search"),
            Some(&ana),
            Some(json!({"question": "orchids shade"})),
        )
        .await
        .json();
    assert_eq!(
        (&found[0]["source"], &found[0]["page"]),
        (&json!("flowers/report.pdf"), &json!(1)),
        "{found}"
    );
    let agent = s
        .call(
            "POST",
            &format!("{base}/agents"),
            Some(&ana),
            Some(json!({
                "name": "Botanist", "instructions": "Answer about plants", "tools": ["search_knowledge"],
                "connections": {"loamz-data": ["c1"]}, "knowledge": [id]
            })),
        )
        .await
        .json();
    let sent = s
        .ask(base, &ana, &agent["id"], "What does the table say?")
        .await;
    assert!(sent.body.contains("run.completed"), "{}", sent.body);
    let requests = s.requests.lock().expect("lock");
    let answer = requests
        .last()
        .expect("a call")
        .messages
        .last()
        .expect("tool");
    assert_eq!(answer.text, "flowers/report.pdf, page 1:");
    assert_eq!(answer.attachments[0].media_type, "image/png");
    assert_eq!(&*answer.attachments[0].bytes, b"drawn page");
}
