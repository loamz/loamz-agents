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
    // A route that takes the rest of the path (`{*path}`) is written `{path}` in the document.
    let in_router: BTreeSet<_> = seen
        .into_iter()
        .map(|(m, p)| (m.to_owned(), p.replace("{*", "{")))
        .collect();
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

/// Two types with one schema name make one entry in the document: the other silently takes its shape, and clients are made wrong.
#[test]
fn no_two_types_share_a_schema_name() {
    let mut seen = std::collections::BTreeMap::<String, Vec<String>>::new();
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    schema_names(&crates, &mut seen);
    assert!(seen.len() > 40, "the sources were not read");
    let twice: Vec<_> = seen.iter().filter(|(_, at)| at.len() > 1).collect();
    assert!(
        twice.is_empty(),
        "give one of each a name of its own with #[schema(as = ...)]: {twice:?}"
    );
}

/// The schema name of every type that derives `ToSchema` under `dir`, with the files that declare it.
fn schema_names(dir: &std::path::Path, seen: &mut std::collections::BTreeMap<String, Vec<String>>) {
    for entry in std::fs::read_dir(dir).expect("sources") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            if !path.ends_with("tests") && !path.ends_with("target") {
                schema_names(&path, seen);
            }
            continue;
        }
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let (mut derive, mut schema, mut alias) = (String::new(), false, None);
        for line in std::fs::read_to_string(&path).expect("a source").lines() {
            let line = line.trim();
            if !derive.is_empty() || line.starts_with("#[derive(") {
                derive.push_str(line);
                if derive.ends_with(']') {
                    schema |= derive.contains("ToSchema");
                    derive.clear();
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("#[schema(as = ") {
                alias = rest.split([')', ',']).next().map(str::to_owned);
                continue;
            }
            let declared = line
                .trim_start_matches("pub(crate) ")
                .trim_start_matches("pub ");
            if let Some(rest) = declared
                .strip_prefix("struct ")
                .or_else(|| declared.strip_prefix("enum "))
            {
                if schema {
                    let own = rest
                        .split(|c: char| !c.is_alphanumeric() && c != '_')
                        .next();
                    let name = alias.take().or_else(|| own.map(str::to_owned));
                    seen.entry(name.expect("a name"))
                        .or_default()
                        .push(path.display().to_string());
                }
                (schema, alias) = (false, None);
            }
        }
    }
}
