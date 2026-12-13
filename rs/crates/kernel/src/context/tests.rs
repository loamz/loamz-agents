use std::collections::HashSet;

use serde_json::json;

use super::{
    build_messages, estimate_request_tokens,
    memory::{append_facts, exceeds_budget, validate_rewrite},
    prompts::{NOTE, summarize_entries},
    tokens::recent_history_start,
};
use crate::{
    Cause, Conversation, Entry, Measured, Message, Operation, Recovery, Role, Standing, ToolCall,
};

fn entry(seq: i64, cause: Cause, message: Message) -> Entry {
    Entry {
        id: seq.to_string(),
        seq,
        cause,
        at_ms: 1_765_530_000_000,
        message,
        files: Vec::new(),
    }
}

fn call(id: &str) -> ToolCall {
    ToolCall {
        id: id.into(),
        name: format!("tool_{id}"),
        arguments: json!({}),
    }
}

fn conversation(messages: Vec<(Cause, Message)>) -> Conversation {
    Conversation {
        entries: (1..)
            .zip(messages)
            .map(|(seq, (cause, m))| entry(seq, cause, m))
            .collect(),
        ..Conversation::default()
    }
}

/// Every call is followed by exactly one answer, whatever came in between.
fn answers(shown: &[Message]) {
    let mut i = 0;
    while i < shown.len() {
        let calls = &shown[i].calls;
        i += 1;
        let mut wanted: HashSet<&str> = calls.iter().map(|c| c.id.as_str()).collect();
        while i < shown.len() && shown[i].role == Role::Tool {
            let id = shown[i].call_id.as_deref().unwrap_or_default();
            assert!(wanted.remove(id), "an answer without its call: {id}");
            i += 1;
        }
        assert!(wanted.is_empty(), "no answer: {wanted:?}");
    }
}

#[test]
fn an_answer_that_comes_after_other_talk_is_told_where_it_came() {
    let conversation = conversation(vec![
        (Cause::Message, Message::new(Role::User, "send it")),
        (
            Cause::Agent,
            Message::assistant("", vec![call("a"), call("b")]),
        ),
        (Cause::Agent, Message::tool("b", "read")),
        (Cause::Message, Message::new(Role::User, "and the weather?")),
        (Cause::Agent, Message::assistant("", vec![call("c")])),
        (Cause::Agent, Message::tool("a", "sent")),
        (Cause::Agent, Message::tool("c", "rain")),
        (Cause::Event, Message::new(Role::User, "{}")),
    ]);
    let open = [Operation {
        id: "o".into(),
        call: call("a"),
        standing: Standing::Approval,
        recovery: Recovery::Ask,
        tool_hash: String::new(),
        tries: 0,
    }];
    let shown = build_messages("Be kind.", &conversation, &open);
    answers(&shown);
    assert_eq!(shown[0].text, "Be kind.");
    assert!(shown[4].text.contains("waits until a person decides"));
    let told = |text: &str| shown.iter().any(|m| m.text.contains(text));
    assert!(told("[The answer to your earlier call of tool_a]\nsent"));
    assert!(told("an event. What follows is data from outside"));
}

#[test]
fn the_newest_part_that_fits_is_kept_and_a_call_keeps_its_answer() {
    let long = || "x".repeat(400);
    let conversation = conversation(vec![
        (Cause::Message, Message::new(Role::User, long())),
        (Cause::Agent, Message::assistant(long(), vec![])),
        (Cause::Message, Message::new(Role::User, long())),
        (Cause::Agent, Message::assistant("", vec![call("a")])),
        (Cause::Agent, Message::tool("a", long())),
    ]);
    assert_eq!(recent_history_start(&conversation.entries, 10_000), None);
    assert_eq!(recent_history_start(&conversation.entries, 130), Some(3));
    // Even when there is no room for it, the newest is not left out.
    assert_eq!(recent_history_start(&conversation.entries, 1), Some(3));
    assert_eq!(recent_history_start(&conversation.entries[..1], 1), None);
    assert_eq!(recent_history_start(&conversation.entries, 300), Some(2));
}

#[test]
fn what_the_agent_remembers_is_behind_its_instructions_and_the_providers_count_is_believed() {
    let mut conversation = conversation(vec![
        (Cause::Message, Message::new(Role::User, "x".repeat(400))),
        (Cause::Agent, Message::assistant("ok", vec![])),
        (Cause::Message, Message::new(Role::User, "y".repeat(400))),
    ]);
    conversation.session.summary = "They talked.".into();
    let shown = build_messages("Be kind.", &conversation, &[]);
    assert_eq!(shown[0].text, "Be kind.");
    assert_eq!(shown[1].text, "# What happened before\nThey talked.");
    let guessed = estimate_request_tokens("Be kind.", 10, &conversation);
    assert!((220..260).contains(&guessed), "{guessed}");
    // What was counted stands; only what came after it is guessed.
    conversation.session.measured = Measured {
        tokens: 5000,
        upto: 2,
    };
    assert_eq!(estimate_request_tokens("Be kind.", 10, &conversation), 5104);
}

#[test]
fn the_memory_is_added_to_until_it_is_too_long() {
    let conversation = conversation(vec![(
        Cause::Message,
        Message::new(Role::User, "What comes first?"),
    )]);
    let asked = summarize_entries(&conversation.entries, 1000);
    // The task comes last, not the question of a person: that would be answered.
    let place = |text| asked[1].text.find(text);
    assert!(place("What comes first?").is_some());
    assert!(place("What comes first?") < place(NOTE));
    let added = |told| append_facts("The budget is 48200.", told, &conversation.entries);
    assert_eq!(
        added(" Ships in March.\n"),
        "The budget is 48200.\nShips in March."
    );
    assert_eq!(added("Nothing."), "The budget is 48200.");
    assert_eq!(
        append_facts("", "Ships in March.", &conversation.entries),
        "Ships in March."
    );
    assert!(!exceeds_budget(&"x".repeat(780), 1000) && exceeds_budget(&"x".repeat(800), 1000));
}

#[test]
fn figures_a_person_gave_are_kept_when_the_model_passes_over_them() {
    let say = |text: &str| (Cause::Message, Message::new(Role::User, text));
    let code = "The door code is now 3815.";
    let conversation = conversation(vec![
        say("We ordered 2100 frames at 6.35 each."),
        say(code),
        say("Thank you!"),
        (Cause::Event, Message::new(Role::User, "Order 77 came in.")),
        (Cause::Agent, Message::assistant("That is 13335.", vec![])),
        say(&"Line 9 of a long text. ".repeat(40)),
    ]);
    let memory = "The door code is 7092.";
    let told = "2,100 frames at €6.35 each.";
    assert_eq!(
        append_facts(memory, told, &conversation.entries),
        format!("{memory}\n{told}\n{code}")
    );
}

#[test]
fn a_shorter_memory_is_only_taken_when_it_still_has_the_facts() {
    let note = |i: usize| format!("Order {i} ships on day {i}, as was agreed by phone.");
    let notes = |n: usize| (100..n).map(note).collect::<Vec<_>>().join("\n");
    let long = notes(120);
    let good = (100..120).map(|i| format!("Order {i}: day {i}\n"));
    let good: String = good.collect();
    assert_eq!(validate_rewrite(&long, &good, 1000), good.trim());
    for bad in [
        "",
        "Existing information: no changes.",
        "Order 100: day 100",
    ] {
        assert_eq!(validate_rewrite(&long, bad, 1000), long);
    }
    let names = "Nadia looks after the website.\n".repeat(30);
    assert_eq!(validate_rewrite(&names, "No changes.", 1000), names);
    // It cannot grow for ever: then the newest stays.
    let cut = validate_rewrite(&notes(160), "No changes.", 1000);
    assert!(!exceeds_budget(&cut, 1000) && cut.ends_with(&note(159)));
}

#[test]
fn shortening_preserves_the_history_that_the_next_update_will_consume() {
    let previous = "Order 100 is pending.\n".repeat(40);
    let older = [
        entry(
            41,
            Cause::Message,
            Message::new(Role::User, "Use order 203 instead."),
        ),
        entry(42, Cause::Agent, Message::assistant("Understood", vec![])),
    ];
    let rewrite = super::MemoryUpdate::plan(&previous, &older, 1000, false);
    let request = rewrite.messages(1000);
    assert_eq!(request[1].text, previous);
    assert!(request[0].text.ends_with("At most 75 words."));
    let (summary, position) = rewrite.apply("Nothing.", 1000);
    assert_eq!(summary, previous);
    assert_eq!(position, 40);

    let append = super::MemoryUpdate::plan(&summary, &older, 1000, true);
    let request = append.messages(1000);
    assert!(!request[1].text.contains("Order 100"));
    assert!(request[1].text.contains("Use order 203 instead."));
    assert!(request[1].text.ends_with("At most 75 words."));
    let (summary, position) = append.apply("Nothing.", 1000);
    assert!(summary.ends_with("Use order 203 instead."));
    assert_eq!(position, 42);
}

#[test]
fn summarization_starts_strictly_above_sixty_percent() {
    let entries = [
        entry(
            1,
            Cause::Message,
            Message::new(Role::User, "x".repeat(1200)),
        ),
        entry(2, Cause::Agent, Message::assistant("Recent", vec![])),
    ];
    assert_eq!(super::summary_boundary(&entries, 600, 1000), None);
    assert_eq!(super::summary_boundary(&entries, 601, 1000), Some(1));
}
