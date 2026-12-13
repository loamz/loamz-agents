//! What an agent does when its server is lost: it goes on from the last step that was saved, and nothing that counts happens twice.
#![allow(clippy::expect_used)]

use std::time::Duration;

use loamz_agents_kernel::{Approval, ModelRequest, Recovery, Role, ToolError, TurnLimits};
use loamz_agents_runtime::State;

use crate::stage::{Doer, Reply, Script, Stage, newest, text, words};

fn brain(request: &ModelRequest) -> Reply {
    let answers = request.messages.iter().filter(|m| m.role == Role::Tool);
    match answers.count() {
        0 => Reply::Calls(vec![("a", "look"), ("b", "look")]),
        2 => Reply::Calls(vec![("c", "write")]),
        _ => text(format!("last: {}", newest(request).text)),
    }
}

/// Runs a turn that reads twice and writes once, losing the server at one point. Gives the conversation, how the writes were made, and
/// whether it got to the point at all.
async fn lose(at: usize, after: bool, recovery: Recovery) -> (Stage, String, Vec<String>) {
    let write = Doer::new("write", recovery, Approval::Never);
    let mut script = Script::new(brain)
        .tool(Doer::new("look", Recovery::Retry, Approval::Never))
        .tool(write.clone());
    script.crash = Some((at, after));
    let stage = Stage::new(script).await;
    let chat = stage.chat().await;
    stage.say(&chat, "m1", "go").await;
    stage.rest(&chat).await;
    (stage, chat, write.made())
}

/// The points of that turn: a look, the model, two reads, the model, the write begins, its answer, the model.
const POINTS: usize = 7;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn it_goes_on_from_every_saved_step() {
    for after in [false, true] {
        for at in 0..POINTS {
            let (stage, chat, made) = lose(at, after, Recovery::RetrySameId).await;
            let (ended, reason) = stage.rest(&chat).await;
            assert_eq!(ended, State::Done, "at {at}, after {after}: {reason}");
            assert_eq!(
                stage.story(&chat).await,
                [
                    "message: go",
                    "assistant: look+look",
                    "tool: done",
                    "tool: done",
                    "assistant: write",
                    "tool: done",
                    "assistant: last: done"
                ],
                "at {at}, after {after}"
            );
            // Made once, or again under the same id: the other side can tell.
            assert!(made.iter().all(|id| *id == made[0]), "{made:?}");
            stage.runtime.close().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_may_have_happened_is_not_run_again_by_itself() {
    // The write was made, and the server was lost before its answer was saved.
    const AFTER_WRITE: usize = 5;
    let (stage, chat, made) = lose(AFTER_WRITE, false, Recovery::Check).await;
    assert_eq!(made.len(), 1);
    assert_eq!(stage.rest(&chat).await.0, State::Done);
    let story = stage.story(&chat).await;
    assert_eq!(
        story.last().expect("said"),
        "assistant: last: it did happen"
    );
    stage.runtime.close().await;

    let (stage, chat, made) = lose(AFTER_WRITE, false, Recovery::Interpreter).await;
    assert_eq!(made.len(), 1);
    assert!(
        stage
            .story(&chat)
            .await
            .iter()
            .any(|s| s.contains("what was in memory")),
        "the agent is told"
    );
    stage.runtime.close().await;

    for yes in [false, true] {
        let (stage, chat, made) = lose(AFTER_WRITE, false, Recovery::Ask).await;
        assert_eq!((made.len(), stage.rest(&chat).await.0), (1, State::Waiting));
        assert_eq!(
            stage.decide(yes).await,
            "It is not known whether write happened. Run it again?"
        );
        assert_eq!(stage.rest(&chat).await.0, State::Done);
        let story = stage.story(&chat).await;
        let told = story.iter().any(|s| s.contains("must not run again"));
        assert_eq!(told, !yes);
        stage.runtime.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_write_that_never_answers_is_a_question_not_a_failure() {
    // It is still at it when its time is over, or it says itself that no answer came.
    for takes in [Duration::from_mins(1), Duration::ZERO] {
        let (recovery, approval) = (Recovery::Ask, Approval::Never);
        let write = Doer::acting("write", recovery, approval, takes, |_, _| {
            Err(ToolError::NoAnswer)
        });
        let script = Script::new(|_| Reply::Calls(vec![("a", "write")]));
        let mut script = script.tool(write.clone());
        script.limits = TurnLimits {
            tool_timeout: Duration::from_millis(50),
            ..TurnLimits::default()
        };
        let stage = Stage::new(script).await;
        let chat = stage.chat().await;
        stage.say(&chat, "m1", "go").await;
        assert_eq!(stage.rest(&chat).await.0, State::Waiting);
        assert_eq!(write.made().len(), 1);
        let waits = stage.sessions.waiting("w1", None).await.expect("waiting");
        assert!(waits[0].question.contains("not known whether"));
        stage.runtime.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_shuts_down_hands_over_after_the_step_it_is_at() {
    let look = Doer::acting(
        "look",
        Recovery::Retry,
        Approval::Never,
        Duration::from_millis(150),
        |_, _| Ok("seen".to_owned().into()),
    );
    let script = || {
        Script::new(|r| match newest(r).role {
            Role::Tool => text("done"),
            _ => Reply::Calls(vec![("a", "look")]),
        })
    };
    let first = Stage::new(script().tool(look.clone())).await;
    let named = first
        .session(loamz_agents_stores::SessionKind::Named, None)
        .await;
    let sent = first
        .sessions
        .send("w1", &named, &words("m1", "go"), None)
        .await;
    assert!(matches!(
        sent.expect("send"),
        loamz_agents_stores::Sent::Accepted(_)
    ));
    while look.made().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    first.runtime.close().await;

    let second = Stage::on(first.db.clone(), script().tool(look.clone())).await;
    assert_eq!(second.rest(&named).await.0, State::Done);
    // The look that was under way was finished and saved: neither it nor the model's first answer was needed again.
    assert_eq!(look.made().len(), 1);
    assert_eq!(second.model.asked.lock().expect("lock").len(), 1);
    second.runtime.close().await;
}
