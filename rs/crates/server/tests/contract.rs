//! The API document is what the annotations say, and it covers exactly the routes the server has.
#![allow(
    clippy::expect_used,
    clippy::type_complexity,
    clippy::unnecessary_wraps,
    clippy::must_use_candidate,
    clippy::doc_markdown,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::unnecessary_literal_bound
)]

use std::collections::BTreeSet;

use loamz_agents_server::{openapi, routes};
use serde_json::Value;

fn document() -> Value {
    serde_json::to_value(openapi::generated()).expect("json")
}

#[test]
fn the_committed_document_is_what_the_annotations_say() {
    assert!(
        openapi::yaml().expect("yaml") == openapi::COMMITTED,
        "specs/agents/next/openapi.yaml is out of date: run `target/debug/loamz-agents openapi > specs/agents/next/openapi.yaml`"
    );
}

#[test]
fn the_routes_and_the_document_agree() {
    let (_, seen) = routes().into_parts();
    let in_router: BTreeSet<_> = seen.into_iter().map(|(m, p)| (m.to_owned(), p)).collect();
    let mut in_doc = BTreeSet::new();
    for (path, item) in document()["paths"].as_object().expect("paths") {
        for method in item.as_object().expect("item").keys() {
            in_doc.insert((method.to_uppercase(), path.clone()));
        }
    }
    assert_eq!(
        in_router, in_doc,
        "left: the server's routes, right: the document"
    );
}

#[test]
fn every_operation_is_named_tagged_and_says_what_it_answers() {
    let mut ids = BTreeSet::new();
    for (path, item) in document()["paths"].as_object().expect("paths") {
        for (method, op) in item.as_object().expect("item") {
            let here = format!("{} {path}", method.to_uppercase());
            let id = op["operationId"].as_str().unwrap_or_default();
            assert!(
                !id.is_empty() && ids.insert(id.to_owned()),
                "{here}: operation id {id:?}"
            );
            assert!(
                op["tags"].as_array().is_some_and(|t| !t.is_empty()),
                "{here} has no tag"
            );
            let says = op["responses"]
                .as_object()
                .expect("responses")
                .iter()
                .any(|(code, r)| {
                    code.starts_with('2')
                        && (code == "204"
                            || r["content"].as_object().is_some_and(|c| !c.is_empty()))
                });
            assert!(says, "{here} does not say what it answers");
        }
    }
}
