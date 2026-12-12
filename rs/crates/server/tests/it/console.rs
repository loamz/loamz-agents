//! The console served by the server: its pages by the paths people use, its settings, the headers that fence it in, and nothing
//! outside its folder.
#![allow(clippy::expect_used)]

use crate::common;

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use common::{server, standalone, token};
use http_body_util::BodyExt;
use loamz_agents_server::console::{Settings, mount};
use tower::ServiceExt;

fn settings(frames: &[&str]) -> Settings {
    Settings {
        authority: "http://localhost:8082/realms/loamz".into(),
        client_id: "loamz-console".into(),
        frame_origins: frames.iter().map(|f| (*f).to_owned()).collect(),
    }
}

async fn get(router: &Router, path: &str) -> (StatusCode, String, String) {
    let response = router
        .clone()
        .oneshot(Request::get(path).body(Body::empty()).expect("request"))
        .await
        .expect("response");
    let status = response.status();
    let policy = response
        .headers()
        .get("content-security-policy")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (status, policy, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn pages_settings_and_fences() {
    let root = std::env::temp_dir().join(format!("loamz-console-{}", uuid::Uuid::new_v4()));
    let folder = root.join("out");
    std::fs::create_dir_all(&folder).expect("dirs");
    for (file, text) in [("index.html", "home"), ("app.js", "script")] {
        std::fs::write(folder.join(file), text).expect("write");
    }
    std::fs::write(root.join("secret"), "outside").expect("write");
    let api = Router::new().route("/healthz", axum::routing::get(|| async { "ok" }));
    let router = mount(
        api,
        settings(&["https://*.data.example.com"]),
        Some(&folder),
    )
    .expect("mount");

    for (path, text) in [
        ("/", "home"),
        ("/chat", "home"),
        ("/chat/?thread=1", "home"),
        ("/agents/new", "home"),
        ("/unknown-route", "home"),
        ("/app.js", "script"),
        ("/healthz", "ok"),
    ] {
        let (status, _, body) = get(&router, path).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, text), "{path}");
    }
    for path in [
        "/missing.js",
        "/assets/missing.css",
        "/api",
        "/api/v1/nothing",
        "/../secret",
        "/%2e%2e/secret",
        "/agents/%2e%2e%2f%2e%2e%2fsecret",
    ] {
        let (status, _, body) = get(&router, path).await;
        assert_ne!(status, StatusCode::OK, "{path}");
        assert!(!body.contains("outside"), "{path}");
    }
    let (status, policy, body) = get(&router, "/config.json").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(r#""client_id":"loamz-console""#), "{body}");
    assert!(
        policy.contains("connect-src 'self' http://localhost:8082;"),
        "{policy}"
    );
    assert!(
        policy.ends_with("frame-ancestors 'self' https://*.data.example.com"),
        "{policy}"
    );
    assert!(policy.contains("script-src 'self';"), "{policy}");
    assert!(policy.contains("img-src 'self' data: blob:;"), "{policy}");
    // Spoken answers are played from a blob.
    assert!(policy.contains("media-src 'self' blob:;"), "{policy}");

    for bad in [
        "https://a.example; script-src *",
        "*",
        "javascript:1",
        "https://",
    ] {
        assert!(
            mount(Router::new(), settings(&[bad]), None).is_err(),
            "{bad}"
        );
    }
    assert!(
        mount(Router::new(), settings(&[]), Some(&root)).is_err(),
        "no index.html"
    );
    std::fs::remove_dir_all(root).expect("remove");
}

#[tokio::test]
async fn catalogs_are_listed_through_this_server_as_the_person() {
    let data = server(None).await;
    let reply = data
        .call(
            "GET",
            "/api/v1/workspaces/w1/catalogs",
            Some(&token("ana")),
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(
        reply.json()["items"],
        serde_json::json!([{"id": "c1", "name": "shop"}])
    );
    // The person's exchanged token, and no narrowing: an empty narrowing would mean no catalog at all.
    {
        let seen = data.seen.lock().expect("lock");
        let asked = seen
            .iter()
            .find(|s| s.path == "/securables")
            .expect("asked Data");
        assert!(
            asked.authorization.starts_with("Bearer dt:"),
            "{}",
            asked.authorization
        );
        assert_eq!(asked.catalogs, None);
    }

    let alone = standalone(common::Mode::Count).await;
    let ana = token("ana");
    let ws = alone
        .call(
            "POST",
            "/api/v1/workspaces",
            Some(&ana),
            Some(serde_json::json!({"name": "Solo"})),
        )
        .await
        .json()["id"]
        .as_str()
        .expect("workspace")
        .to_owned();
    let none = alone
        .call(
            "GET",
            &format!("/api/v1/workspaces/{ws}/catalogs"),
            Some(&ana),
            None,
        )
        .await;
    assert_eq!(none.json()["items"], serde_json::json!([]));
}

#[tokio::test]
async fn a_person_is_told_what_they_are_in_a_workspace() {
    let s = server(None).await;
    for (who, role) in [("ana", "admin"), ("bob", "member"), ("carol", "viewer")] {
        let reply = s
            .call(
                "GET",
                "/api/v1/workspaces/w1/standing",
                Some(&token(who)),
                None,
            )
            .await;
        assert_eq!(reply.json()["role"], role, "{who}: {}", reply.body);
    }
    let outside = s
        .call(
            "GET",
            "/api/v1/workspaces/w1/standing",
            Some(&token("outside")),
            None,
        )
        .await;
    assert_eq!(outside.status, StatusCode::NOT_FOUND);
}
