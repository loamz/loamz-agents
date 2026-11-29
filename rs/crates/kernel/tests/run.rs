//! The loop against a model written for the test: what it passes on, how it ends, and how it is bounded.
#![allow(clippy::expect_used)]

use std::time::Duration;

use futures_util::{StreamExt, stream};
use loamz_agents_kernel::{
    Limits, Message, Model, ModelError, ModelEvent, ModelRequest, Role, RunEvent, Usage, run,
};

struct Script {
    events: Vec<Result<ModelEvent, ModelError>>,
    stall: bool,
}

impl Model for Script {
    #[allow(clippy::unnecessary_literal_bound)]
    fn name(&self) -> &str {
        "script"
    }

    fn stream(&self, _: ModelRequest) -> loamz_agents_kernel::model::ModelStream {
        if self.stall {
            return Box::pin(stream::pending());
        }
        Box::pin(stream::iter(self.events.clone()))
    }
}

async fn events(model: &Script, limits: Limits) -> Vec<RunEvent> {
    run(model, vec![Message::new(Role::User, "hi")], limits)
        .collect()
        .await
}

#[tokio::test]
async fn a_run_streams_the_text_and_ends_with_what_was_said() {
    let model = Script {
        events: vec![
            Ok(ModelEvent::Delta("Hel".into())),
            Ok(ModelEvent::Delta("lo".into())),
            Ok(ModelEvent::Done(Usage {
                input_tokens: 3,
                output_tokens: 2,
            })),
        ],
        stall: false,
    };
    let seen = events(&model, Limits::default()).await;
    assert_eq!(
        seen,
        vec![
            RunEvent::Started {
                model: "script".into()
            },
            RunEvent::Delta { text: "Hel".into() },
            RunEvent::Delta { text: "lo".into() },
            RunEvent::Completed {
                text: "Hello".into(),
                usage: Usage {
                    input_tokens: 3,
                    output_tokens: 2
                }
            },
        ]
    );
}

#[tokio::test]
async fn a_model_error_is_an_event_not_a_hang() {
    let model = Script {
        events: vec![
            Ok(ModelEvent::Delta("Hel".into())),
            Err(ModelError::Provider("rate limited".into())),
        ],
        stall: false,
    };
    let seen = events(&model, Limits::default()).await;
    assert_eq!(
        seen.last(),
        Some(&RunEvent::Failed {
            reason: "rate limited".into()
        })
    );
}

#[tokio::test]
async fn a_model_that_stops_without_finishing_fails_the_run() {
    let model = Script {
        events: vec![Ok(ModelEvent::Delta("Hel".into()))],
        stall: false,
    };
    let seen = events(&model, Limits::default()).await;
    assert!(matches!(seen.last(), Some(RunEvent::Failed { .. })));
}

#[tokio::test]
async fn a_stalled_model_runs_into_the_time_limit() {
    let model = Script {
        events: vec![],
        stall: true,
    };
    let limits = Limits {
        timeout: Duration::from_millis(50),
        ..Limits::default()
    };
    let seen = events(&model, limits).await;
    assert_eq!(seen.len(), 2);
    assert!(
        matches!(&seen[1], RunEvent::Failed { reason } if reason.contains("time limit")),
        "{seen:?}"
    );
}
