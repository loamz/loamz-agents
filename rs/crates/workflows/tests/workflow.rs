//! A workflow's rules on their own: what is valid, what may run, what is blocked, how it ends, how a prompt is filled.
#![allow(clippy::expect_used)]

use std::collections::{BTreeMap, HashSet};

use loamz_agents_workflows::{
    Definition, Invalid, Kind, Outcome, State, Step, blocked, outcome, ready, render,
    upstream_steps, validate,
};
use serde_json::json;

fn agent(id: &str, needs: &[&str]) -> Step {
    Step {
        id: id.into(),
        needs: needs.iter().map(|n| (*n).into()).collect(),
        kind: Kind::Agent {
            agent_id: "a1".into(),
            prompt: "Do {{ input.topic }}".into(),
        },
    }
}

fn approval(id: &str, needs: &[&str]) -> Step {
    Step {
        id: id.into(),
        needs: needs.iter().map(|n| (*n).into()).collect(),
        kind: Kind::Approval {
            message: "ok?".into(),
        },
    }
}

fn states(pairs: &[(&str, State)]) -> loamz_agents_workflows::States {
    pairs.iter().map(|(k, v)| ((*k).into(), *v)).collect()
}

#[test]
fn a_definition_is_checked_before_it_is_ever_run() {
    let ok = Definition {
        steps: vec![agent("a", &[]), approval("b", &["a"]), agent("c", &["b"])],
    };
    assert_eq!(validate(&ok), Ok(()));
    let bad = |steps| validate(&Definition { steps }).expect_err("invalid").0;
    assert!(bad(vec![]).contains("1 to 50"));
    assert!(bad(vec![agent("a", &[]), agent("a", &[])]).contains("twice"));
    assert!(bad(vec![agent("a b", &[])]).contains("not letters"));
    assert!(bad(vec![agent("a", &["zz"])]).contains("not a step"));
    assert!(bad(vec![agent("a", &["a"])]).contains("itself"));
    assert!(
        bad(vec![
            agent("a", &["c"]),
            agent("b", &["a"]),
            agent("c", &["b"])
        ])
        .contains("circle")
    );
    let mut broken = agent("a", &[]);
    broken.kind = Kind::Agent {
        agent_id: "a1".into(),
        prompt: "{{ unclosed".into(),
    };
    assert!(bad(vec![broken]).contains("template"));
    assert!(bad((0..51).map(|i| agent(&format!("s{i}"), &[])).collect()).contains("1 to 50"));
}

#[test]
fn a_definition_is_read_from_and_written_as_plain_json() {
    let text = r#"{"steps":[{"id":"a","kind":"agent","agent_id":"x","prompt":"hi"},{"id":"b","kind":"approval","message":"go?","needs":["a"]}]}"#;
    let d: Definition = serde_json::from_str(text).expect("parsed");
    assert_eq!(d.steps[1].needs, ["a"]);
    assert_eq!(
        serde_json::from_str::<Definition>(&serde_json::to_string(&d).expect("json"))
            .expect("again"),
        d
    );
}

#[test]
fn what_may_run_next_is_what_is_pending_and_has_everything_it_needs() {
    let d = Definition {
        steps: vec![agent("a", &[]), agent("b", &[]), agent("c", &["a", "b"])],
    };
    let names = |s: &loamz_agents_workflows::States| {
        ready(&d, s)
            .into_iter()
            .map(|x| x.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&states(&[
            ("a", State::Pending),
            ("b", State::Pending),
            ("c", State::Pending)
        ])),
        ["a", "b"]
    );
    assert_eq!(
        names(&states(&[
            ("a", State::Succeeded),
            ("b", State::Running),
            ("c", State::Pending)
        ])),
        Vec::<String>::new()
    );
    assert_eq!(
        names(&states(&[
            ("a", State::Succeeded),
            ("b", State::Succeeded),
            ("c", State::Pending)
        ])),
        ["c"]
    );
}

#[test]
fn a_failure_blocks_everything_downstream_and_the_run_ends_failed() {
    let d = Definition {
        steps: vec![
            agent("a", &[]),
            agent("b", &["a"]),
            agent("c", &["b"]),
            agent("d", &[]),
        ],
    };
    let st = states(&[
        ("a", State::Failed),
        ("b", State::Pending),
        ("c", State::Pending),
        ("d", State::Running),
    ]);
    assert_eq!(
        blocked(&d, &st),
        ["b", "c"],
        "c is blocked because b will be skipped"
    );
    assert_eq!(outcome(&d, &st), None, "d is still going");
    let done = states(&[
        ("a", State::Failed),
        ("b", State::Skipped),
        ("c", State::Skipped),
        ("d", State::Succeeded),
    ]);
    assert_eq!(outcome(&d, &done), Some(Outcome::Failed));
    let fine = states(&[
        ("a", State::Succeeded),
        ("b", State::Succeeded),
        ("c", State::Succeeded),
        ("d", State::Succeeded),
    ]);
    assert_eq!(outcome(&d, &fine), Some(Outcome::Succeeded));
}

#[test]
fn a_prompt_is_filled_from_the_input_and_the_steps_before_and_a_missing_name_is_an_error() {
    let outputs = BTreeMap::from([("a".to_owned(), "42 trips".to_owned())]);
    assert_eq!(
        render(
            "Summarise {{ steps.a.output }} for {{ input.who }}",
            &json!({"who": "ana"}),
            &outputs
        ),
        Ok("Summarise 42 trips for ana".into())
    );
    assert!(matches!(
        render("{{ steps.zzz.output }}", &json!({}), &outputs),
        Err(Invalid(_))
    ));
    assert!(matches!(
        render("{{ input.missing }}", &json!({}), &outputs),
        Err(Invalid(_))
    ));
}

#[test]
fn a_step_may_use_what_every_step_before_it_said_and_nothing_beside_it() {
    let definition = Definition {
        steps: vec![
            agent("a", &[]),
            agent("b", &["a"]),
            agent("side", &[]),
            approval("c", &["b"]),
            agent("d", &["c", "a"]),
        ],
    };
    let upstream = |id: &str| {
        let step = definition.steps.iter().find(|s| s.id == id).expect("step");
        let found = upstream_steps(&definition, step);
        found.into_iter().map(str::to_owned).collect::<HashSet<_>>()
    };
    let names = |ids: &[&str]| {
        ids.iter()
            .map(|id| (*id).to_owned())
            .collect::<HashSet<_>>()
    };
    assert_eq!(upstream("a"), names(&[]));
    assert_eq!(upstream("d"), names(&["a", "b", "c"]));
    assert_eq!(upstream("c"), names(&["a", "b"]));
}
