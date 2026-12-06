#![allow(clippy::expect_used)]

use crate::common;

use axum::http::StatusCode;
use common::{Mode, Reply, Server, server_with, token};
use serde_json::{Value, json};

const W1: &str = "/api/v1/workspaces/w1";
const W2: &str = "/api/v1/workspaces/w2";
const NAME: &str = "sales-playbook";

fn document(marker: &str) -> Value {
    json!({"markdown": format!("---\nname: {NAME}\ndescription: Validate sales denominators.\n---\n# Evidence\n{marker}\n")})
}

async fn skill(s: &Server, method: &str, tail: &str, subject: &str, body: Option<Value>) -> Reply {
    s.call(
        method,
        &format!("{W1}/skills{tail}"),
        Some(&token(subject)),
        body,
    )
    .await
}

async fn add_agent(
    s: &Server,
    workspace: &str,
    subject: &str,
    name: &str,
    attached: &[&str],
) -> Reply {
    s.call("POST", &format!("{workspace}/agents"), Some(&token(subject)),
        Some(json!({"name": name, "instructions": "Check the requested sales data.", "skills": attached}))).await
}

async fn send(s: &Server, agent: &Value, subject: &str) -> Reply {
    let caller = token(subject);
    let thread = s
        .call(
            "POST",
            &format!("{W1}/threads"),
            Some(&caller),
            Some(json!({"title": "Sales evidence", "agent_id": agent["id"]})),
        )
        .await;
    assert_eq!(thread.status, StatusCode::CREATED, "{}", thread.body);
    let thread = thread.json();
    let id = thread["id"].as_str().expect("thread id");
    s.call(
        "POST",
        &format!("{W1}/threads/{id}/messages"),
        Some(&caller),
        Some(json!({"text": "Check our playbook."})),
    )
    .await
}

async fn publish(s: &Server, version: i64) {
    let reply = skill(
        s,
        "PUT",
        &format!("/{NAME}/published"),
        "ana",
        Some(json!({"version": version})),
    )
    .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT, "{}", reply.body);
}

async fn check_builtins_and_validation(s: &Server) {
    let builtins = skill(s, "GET", "", "carol", None).await;
    assert!(
        builtins.json()["items"]
            .as_array()
            .expect("catalog")
            .iter()
            .any(|item| item["name"] == "debugging" && item["builtin"] == true)
    );
    let builtin = skill(s, "GET", "/code-review", "bob", None).await;
    assert!(
        builtin.json()["markdown"]
            .as_str()
            .expect("markdown")
            .contains("severity")
    );
    let reserved = skill(
        s,
        "POST",
        "",
        "ana",
        Some(json!({"markdown": "---\nname: debugging\ndescription: duplicate\n---\nAttempt"})),
    )
    .await;
    assert_eq!(reserved.status, StatusCode::CONFLICT);
    assert_eq!(
        skill(s, "POST", "", "carol", Some(document("viewer")))
            .await
            .status,
        404
    );
    assert_eq!(
        skill(
            s,
            "POST",
            "",
            "ana",
            Some(json!({"markdown": "no front matter"}))
        )
        .await
        .status,
        400
    );
}

#[tokio::test]
async fn drafts_and_workspace_skills_are_hidden_until_published() {
    let s = server_with(None, Mode::Count).await;
    check_builtins_and_validation(&s).await;

    let created = skill(&s, "POST", "", "ana", Some(document("draft-only-phrase"))).await;
    assert_eq!(created.status, 201, "{}", created.body);
    assert_eq!(created.json()["published_version"], 0);
    assert_eq!(
        skill(&s, "GET", &format!("/{NAME}"), "bob", None)
            .await
            .status,
        404
    );
    assert_eq!(
        add_agent(&s, W1, "ana", "Cannot attach a draft", &[NAME])
            .await
            .status,
        404
    );

    publish(&s, 1).await;
    let public = skill(&s, "GET", &format!("/{NAME}"), "bob", None).await;
    assert!(public.body.contains("draft-only-phrase"));
    assert_eq!(
        skill(&s, "GET", &format!("/{NAME}"), "outside", None)
            .await
            .status,
        404
    );
    let foreign = s
        .call(
            "GET",
            &format!("{W2}/skills/{NAME}"),
            Some(&token("bob")),
            None,
        )
        .await;
    assert_eq!(foreign.status, 404);
    assert_eq!(
        add_agent(&s, W2, "bob", "Cannot attach foreign", &[NAME])
            .await
            .status,
        404
    );
    assert_eq!(
        skill(&s, "DELETE", &format!("/{NAME}"), "bob", None)
            .await
            .status,
        404
    );

    let path = format!("/{NAME}/versions");
    let a = skill(&s, "POST", &path, "ana", Some(document("second-draft")));
    let b = skill(&s, "POST", &path, "ana", Some(document("third-draft")));
    let (a, b) = tokio::join!(a, b);
    assert_eq!(a.status, 201, "{}", a.body);
    assert_eq!(b.status, 201, "{}", b.body);
    let mut versions = [
        a.json()["version"].as_i64().expect("version"),
        b.json()["version"].as_i64().expect("version"),
    ];
    versions.sort_unstable();
    assert_eq!(versions, [2, 3]);
    assert_eq!(
        skill(&s, "GET", &format!("/{NAME}/versions/2"), "bob", None)
            .await
            .status,
        404
    );
    let audit = s
        .call("GET", &format!("{W1}/audit"), Some(&token("ana")), None)
        .await;
    assert_eq!(audit.status, 200);
    for action in ["skill.create", "skill.version", "skill.publish"] {
        assert!(audit.body.contains(action), "{}", audit.body);
    }
    assert!(!audit.body.contains("draft-only-phrase"));
    assert!(!audit.body.contains("second-draft"));
}

#[tokio::test]
async fn agent_reads_pinned_markdown_and_revocation_removes_the_skill() {
    let s = server_with(None, Mode::ReadsSkillThenSays).await;
    let first = "original-body-canary";
    let second = "new-release-canary";
    assert_eq!(
        skill(&s, "POST", "", "ana", Some(document(first)))
            .await
            .status,
        201
    );
    publish(&s, 1).await;

    let agent = add_agent(&s, W1, "ana", "Pinned", &[NAME, "debugging"]).await;
    assert_eq!(agent.status, 201, "{}", agent.body);
    let agent = agent.json();
    let id = agent["id"].as_str().expect("id");
    let publication = s
        .call(
            "POST",
            &format!("{W1}/agents/{id}/publish"),
            Some(&token("ana")),
            Some(json!({"version": 1})),
        )
        .await;
    assert!(publication.status.is_success(), "{}", publication.body);
    assert_eq!(
        skill(
            &s,
            "POST",
            &format!("/{NAME}/versions"),
            "ana",
            Some(document(second))
        )
        .await
        .status,
        201
    );
    publish(&s, 2).await;

    let answer = send(&s, &agent, "bob").await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert!(
        answer.body.contains(first) && !answer.body.contains(second),
        "{}",
        answer.body
    );
    assert!(answer.body.contains("run.completed"));
    {
        let requests = s.requests.lock().expect("requests");
        let initial = &requests[0];
        let system = &initial.messages[0].text;
        assert!(system.contains("Validate sales denominators.") && system.contains("debugging"));
        assert!(!system.contains(first));
        assert!(initial.tools.iter().any(|item| item.name == "read_skill"));
        let reply = requests[1].messages.last().expect("tool reply");
        let expected = document(first);
        assert_eq!(reply.text, expected["markdown"]);
    }

    let other = add_agent(&s, W1, "ana", "Unattached", &["debugging"]).await;
    assert_eq!(other.status, 201, "{}", other.body);
    let refused = send(&s, &other.json(), "ana").await;
    assert!(
        refused
            .body
            .contains("the skill is not attached or is unavailable")
    );
    assert!(!refused.body.contains(first) && !refused.body.contains(second));

    publish(&s, 0).await;
    let revoked = send(&s, &agent, "bob").await;
    assert!(
        revoked
            .body
            .contains("the skill is not attached or is unavailable")
    );
    assert!(!revoked.body.contains(first) && !revoked.body.contains(second));

    assert_eq!(
        skill(&s, "DELETE", &format!("/{NAME}"), "ana", None)
            .await
            .status,
        204
    );
    assert_eq!(
        skill(&s, "POST", "", "ana", Some(document("recreated-canary")))
            .await
            .status,
        201
    );
    publish(&s, 1).await;
    let after_recreation = send(&s, &agent, "bob").await;
    assert!(!after_recreation.body.contains("recreated-canary"));
}
