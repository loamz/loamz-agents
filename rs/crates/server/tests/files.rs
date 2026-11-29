//! Files on a server without Data: members write and import them, what is imported is seen while the file is there, one workspace
//! never reaches another's, and no path or link leads outside a volume.
#![allow(clippy::expect_used, clippy::too_many_lines, clippy::similar_names)]

mod common;

use axum::http::StatusCode;
use common::{Mode, Server, standalone, token};
use serde_json::{Value, json};

async fn workspace(s: &Server, name: &str) -> String {
    s.call(
        "POST",
        "/api/v1/workspaces",
        Some(&token("ana")),
        Some(json!({"name": name})),
    )
    .await
    .json()["id"]
        .as_str()
        .expect("workspace")
        .to_owned()
}

async fn put(s: &Server, who: &str, path: &str, body: Value) -> StatusCode {
    // The body is sent as these bytes: the test's caller only speaks JSON.
    s.call("PUT", path, Some(&token(who)), Some(body))
        .await
        .status
}

#[tokio::test]
async fn files_are_written_imported_and_stay_inside_their_workspace() {
    let s = standalone(Mode::Count).await;
    let (ana, carol) = (token("ana"), token("carol"));
    let one = format!("/api/v1/workspaces/{}", workspace(&s, "One").await);
    let other_id = workspace(&s, "Two").await;
    let two = format!("/api/v1/workspaces/{other_id}");
    s.call(
        "PUT",
        &format!("{one}/members/carol"),
        Some(&ana),
        Some(json!({"role": "viewer"})),
    )
    .await;

    let note = format!("{one}/files/docs/flowers/tulips.md");
    let report = format!("{one}/files/docs/flowers/report.pdf");
    assert_eq!(
        put(&s, "carol", &note, json!("x")).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        put(&s, "ana", &note, json!("Red tulips bloom.")).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        put(&s, "ana", &report, json!("%PDF")).await,
        StatusCode::NO_CONTENT
    );

    let listed = s
        .call("GET", &format!("{one}/files/docs"), Some(&carol), None)
        .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    let paths: Vec<_> = listed.json()["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|f| f["path"].as_str().expect("path").to_owned())
        .collect();
    assert_eq!(paths, ["flowers/report.pdf", "flowers/tulips.md"]);
    let got = s.call("GET", &note, Some(&carol), None).await;
    assert!(got.body.contains("Red tulips"), "{}", got.body);
    assert_eq!(got.content_type, "application/octet-stream");

    // Another workspace has nothing of it, even asked by name.
    assert_eq!(
        s.call("GET", &format!("{two}/files/docs"), Some(&ana), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    // No path climbs out, and no link leads out.
    for bad in [
        format!("{one}/files/docs/..%2F..%2Fsecret"),
        format!("{one}/files/docs/a/%2E%2E/%2E%2E/b"),
        format!("{one}/files/.hidden"),
    ] {
        let status = s.call("GET", &bad, Some(&ana), None).await.status;
        assert!(
            status == StatusCode::BAD_REQUEST || status == StatusCode::NOT_FOUND,
            "{bad}: {status}"
        );
    }
    // A link, as code running over the folder could make one, to the other workspace's file.
    assert_eq!(
        put(
            &s,
            "ana",
            &format!("{two}/files/docs/secret.md"),
            json!("TOPSECRET")
        )
        .await,
        StatusCode::NO_CONTENT
    );
    let ws = one.rsplit('/').next().expect("ws");
    let inside = s.folders.join(ws).join("docs");
    std::os::unix::fs::symlink(
        s.folders.join(&other_id).join("docs/secret.md"),
        inside.join("absolute.md"),
    )
    .expect("link");
    std::os::unix::fs::symlink(
        format!("../../{other_id}/docs/secret.md"),
        inside.join("relative.md"),
    )
    .expect("link");
    for link in ["absolute.md", "relative.md"] {
        let got = s
            .call("GET", &format!("{one}/files/docs/{link}"), Some(&ana), None)
            .await;
        assert!(!got.body.contains("TOPSECRET"), "{link}: {}", got.body);
        assert_ne!(got.status, StatusCode::OK, "{link}");
    }
    let listed = s
        .call("GET", &format!("{one}/files/docs"), Some(&ana), None)
        .await;
    assert!(!listed.body.contains("absolute.md") && !listed.body.contains("relative.md"));

    // Imported, searched; a deleted file's passages are not given any more.
    let collection = s
        .call(
            "POST",
            &format!("{one}/collections"),
            Some(&ana),
            Some(json!({"name": "Garden"})),
        )
        .await
        .json()["id"]
        .as_str()
        .expect("collection")
        .to_owned();
    let imported = s
        .call(
            "POST",
            &format!("{one}/collections/{collection}/import"),
            Some(&ana),
            Some(json!({"volume": "docs", "path": "flowers"})),
        )
        .await;
    assert_eq!(imported.status, StatusCode::CREATED, "{}", imported.body);
    assert_eq!(
        imported.json()["documents"]
            .as_array()
            .expect("documents")
            .len(),
        2
    );
    let search = async || {
        s.call(
            "POST",
            &format!("{one}/collections/{collection}/search"),
            Some(&ana),
            Some(json!({"question": "tulips"})),
        )
        .await
        .body
    };
    assert!(search().await.contains("Red tulips"));
    assert_eq!(
        s.call("DELETE", &note, Some(&ana), None).await.status,
        StatusCode::NO_CONTENT
    );
    assert!(!search().await.contains("Red tulips"));

    // The workspace's storage has a limit (the tests' is 4096 bytes).
    assert_eq!(
        put(
            &s,
            "ana",
            &format!("{one}/files/docs/big.txt"),
            json!("x".repeat(5000))
        )
        .await,
        StatusCode::TOO_MANY_REQUESTS
    );
    let trail = s
        .call("GET", &format!("{one}/audit?limit=500"), Some(&ana), None)
        .await;
    assert!(trail.body.contains("file.write") && trail.body.contains("file.delete"));
    assert!(
        s.seen
            .lock()
            .expect("seen")
            .iter()
            .all(|r| r.path != "/workspace")
    );
}

#[tokio::test]
async fn with_data_the_servers_own_files_are_not_there() {
    let s = common::server(None).await;
    let status = s
        .call(
            "GET",
            "/api/v1/workspaces/w1/files/docs",
            Some(&token("ana")),
            None,
        )
        .await
        .status;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
