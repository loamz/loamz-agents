//! The loop against a model and tools written for the test: what it passes on, how it ends, and how it is bounded.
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

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use futures_util::{StreamExt, stream};
use loamz_agents_kernel::{
    Limits, Message, Model, ModelError, ModelEvent, ModelRequest, Role, RunEvent, Tool, ToolCall,
    ToolError, ToolSpec, Usage, model::ModelStream, run,
};
use serde_json::{Value, json};

/// Answers each call with the next scripted turn; a turn of `None` never answers.
struct Turns {
    turns: Mutex<Vec<Option<Vec<Result<ModelEvent, ModelError>>>>>,
    seen: Mutex<Vec<Vec<Message>>>,
}

impl Turns {
    fn new(turns: Vec<Option<Vec<Result<ModelEvent, ModelError>>>>) -> Arc<Self> {
        Arc::new(Self {
            turns: Mutex::new(turns),
            seen: Mutex::new(vec![]),
        })
    }
}

impl Model for Turns {
    #[allow(clippy::unnecessary_literal_bound)]
    fn name(&self) -> &str {
        "script"
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        self.seen.lock().expect("lock").push(request.messages);
        let mut turns = self.turns.lock().expect("lock");
        let next = if turns.is_empty() {
            Some(vec![])
        } else {
            turns.remove(0)
        };
        match next {
            None => Box::pin(stream::pending()),
            Some(events) => Box::pin(stream::iter(events)),
        }
    }
}

fn done(i: u64, o: u64) -> Result<ModelEvent, ModelError> {
    Ok(ModelEvent::Done(Usage {
        input_tokens: i,
        output_tokens: o,
        cached_tokens: 0,
    }))
}

fn text(t: &str) -> Result<ModelEvent, ModelError> {
    Ok(ModelEvent::Delta(t.into()))
}

fn call(id: &str, name: &str, args: &Value) -> Result<ModelEvent, ModelError> {
    Ok(ModelEvent::Call(ToolCall {
        id: id.into(),
        name: name.into(),
        arguments: args.clone(),
    }))
}

struct Add;

#[async_trait]
impl Tool for Add {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "add".into(),
            description: "Adds two numbers.".into(),
            parameters: json!({"type": "object"}),
        }
    }

    async fn call(
        &self,
        _: &str,
        arguments: Value,
    ) -> Result<loamz_agents_kernel::Answer, ToolError> {
        let (a, b) = (arguments["a"].as_i64(), arguments["b"].as_i64());
        match (a, b) {
            (Some(a), Some(b)) => Ok((a + b).to_string().into()),
            _ => Err(ToolError::Failed("a and b must be integers".into())),
        }
    }
}

struct Slow;

#[async_trait]
impl Tool for Slow {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "slow".into(),
            description: "Never answers in time.".into(),
            parameters: json!({"type": "object"}),
        }
    }

    async fn call(&self, _: &str, _: Value) -> Result<loamz_agents_kernel::Answer, ToolError> {
        tokio::time::sleep(Duration::from_secs(30)).await;
        Ok(String::from("late").into())
    }
}

async fn events(model: &Arc<Turns>, tools: Vec<Arc<dyn Tool>>, limits: Limits) -> Vec<RunEvent> {
    let model: Arc<dyn Model> = model.clone();
    run(model, tools, vec![Message::new(Role::User, "hi")], limits)
        .collect()
        .await
}

#[tokio::test]
async fn a_run_streams_the_text_and_ends_with_what_was_said() {
    let model = Turns::new(vec![Some(vec![text("Hel"), text("lo"), done(3, 2)])]);
    let seen = events(&model, vec![], Limits::default()).await;
    assert_eq!(
        seen[0],
        RunEvent::Started {
            model: "script".into()
        }
    );
    assert_eq!(seen[1], RunEvent::Delta { text: "Hel".into() });
    assert_eq!(seen[2], RunEvent::Delta { text: "lo".into() });
    let RunEvent::Completed {
        text,
        usage,
        transcript,
    } = &seen[3]
    else {
        panic!("{seen:?}")
    };
    assert_eq!(text, "Hello");
    assert_eq!(
        *usage,
        Usage {
            input_tokens: 3,
            output_tokens: 2,
            cached_tokens: 0,
        }
    );
    assert_eq!(transcript, &vec![Message::assistant("Hello", vec![])]);
}

#[tokio::test]
async fn the_model_asks_for_a_tool_and_is_asked_again_with_its_answer() {
    let model = Turns::new(vec![
        Some(vec![
            call("c1", "add", &json!({"a": 2, "b": 3})),
            done(10, 5),
        ]),
        Some(vec![text("It is 5."), done(20, 4)]),
    ]);
    let tools: Vec<Arc<dyn Tool>> = vec![Arc::new(Add)];
    let seen = events(&model, tools, Limits::default()).await;
    assert!(seen.contains(&RunEvent::ToolStarted {
        id: "c1".into(),
        name: "add".into(),
        arguments: json!({"a": 2, "b": 3})
    }));
    assert!(seen.contains(&RunEvent::ToolFinished {
        id: "c1".into(),
        name: "add".into(),
        ok: true,
        output: "5".into()
    }));
    let RunEvent::Completed {
        text,
        usage,
        transcript,
    } = seen.last().expect("last")
    else {
        panic!("{seen:?}")
    };
    assert_eq!(text, "It is 5.");
    assert_eq!(
        *usage,
        Usage {
            input_tokens: 30,
            output_tokens: 9,
            cached_tokens: 0,
        },
        "usage adds up over the steps"
    );
    assert_eq!(
        transcript.len(),
        3,
        "the call, its answer, the final answer"
    );
    assert_eq!(transcript[1], Message::tool("c1", "5"));
    // The second call to the model carried the first turn and the tool's answer.
    let second = model.seen.lock().expect("lock")[1].clone();
    assert_eq!(second.len(), 3);
    assert_eq!(second[1].calls[0].name, "add");
    assert_eq!(second[2], Message::tool("c1", "5"));
}

#[tokio::test]
async fn a_tool_that_fails_or_is_unknown_tells_the_model_and_the_run_goes_on() {
    let model = Turns::new(vec![
        Some(vec![
            call("c1", "add", &json!({"a": "x"})),
            call("c2", "nope", &json!({})),
            done(1, 1),
        ]),
        Some(vec![text("sorry"), done(1, 1)]),
    ]);
    let tools: Vec<Arc<dyn Tool>> = vec![Arc::new(Add)];
    let seen = events(&model, tools, Limits::default()).await;
    assert!(seen.contains(&RunEvent::ToolFinished {
        id: "c1".into(),
        name: "add".into(),
        ok: false,
        output: "a and b must be integers".into()
    }));
    assert!(seen.contains(&RunEvent::ToolFinished {
        id: "c2".into(),
        name: "nope".into(),
        ok: false,
        output: "there is no tool named nope".into()
    }));
    assert!(matches!(seen.last(), Some(RunEvent::Completed { .. })));
}

#[tokio::test]
async fn a_slow_tool_runs_into_its_time_limit() {
    let model = Turns::new(vec![
        Some(vec![call("c1", "slow", &json!({})), done(1, 1)]),
        Some(vec![text("ok"), done(1, 1)]),
    ]);
    let tools: Vec<Arc<dyn Tool>> = vec![Arc::new(Slow)];
    let limits = Limits {
        tool_timeout: Duration::from_millis(30),
        ..Limits::default()
    };
    let seen = events(&model, tools, limits).await;
    assert!(seen.iter().any(|e| matches!(e, RunEvent::ToolFinished { ok: false, output, .. } if output.contains("time limit"))), "{seen:?}");
}

#[tokio::test]
async fn a_loop_of_tool_calls_ends_at_the_step_limit() {
    let again = || Some(vec![call("c", "add", &json!({"a": 1, "b": 1})), done(1, 1)]);
    let model = Turns::new(vec![again(), again(), again(), again()]);
    let tools: Vec<Arc<dyn Tool>> = vec![Arc::new(Add)];
    let limits = Limits {
        max_steps: 3,
        ..Limits::default()
    };
    let seen = events(&model, tools, limits).await;
    assert!(
        matches!(seen.last(), Some(RunEvent::Failed { reason }) if reason.contains("steps")),
        "{seen:?}"
    );
    assert_eq!(model.seen.lock().expect("lock").len(), 3);
}

#[tokio::test]
async fn a_model_error_is_an_event_not_a_hang() {
    let model = Turns::new(vec![Some(vec![
        text("Hel"),
        Err(ModelError::Provider("rate limited".into())),
    ])]);
    let seen = events(&model, vec![], Limits::default()).await;
    assert_eq!(
        seen.last(),
        Some(&RunEvent::Failed {
            reason: "rate limited".into()
        })
    );
}

#[tokio::test]
async fn a_model_that_stops_without_finishing_fails_the_run() {
    let model = Turns::new(vec![Some(vec![text("Hel")])]);
    let seen = events(&model, vec![], Limits::default()).await;
    assert!(matches!(seen.last(), Some(RunEvent::Failed { .. })));
}

#[tokio::test]
async fn a_stalled_model_runs_into_the_time_limit() {
    let model = Turns::new(vec![None]);
    let limits = Limits {
        timeout: Duration::from_millis(50),
        ..Limits::default()
    };
    let seen = events(&model, vec![], limits).await;
    assert_eq!(seen.len(), 2);
    assert!(
        matches!(&seen[1], RunEvent::Failed { reason } if reason.contains("time limit")),
        "{seen:?}"
    );
}
