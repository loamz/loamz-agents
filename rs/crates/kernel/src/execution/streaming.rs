//! Decode one provider stream. Public responses publish deltas, while memory
//! updates use a private buffer and never appear in the live conversation.

use std::time::Duration;

use futures_util::StreamExt as _;
use loamz_agents_runtime::{Live, Work};
use tokio::time::{Instant, sleep_until};

use crate::{
    Event, Model, ModelEvent, ModelRequest, Original, ToolCall, Usage, model::ModelStream,
};

use super::{TurnError, within_deadline};

const DELTA_INTERVAL: Duration = Duration::from_millis(40);

#[derive(Default)]
pub(super) struct ModelResponse {
    pub calls: Vec<ToolCall>,
    pub original: Option<Original>,
    pub usage: Usage,
}

/// The caller owns the buffer so a stopped stream retains its partial response.
pub(super) async fn stream_response(
    work: &Work,
    model: &dyn Model,
    request: ModelRequest,
    text: &mut String,
    live: Option<&Live>,
) -> Result<ModelResponse, TurnError> {
    // Start the provider request only after the cancellation check.
    let generate = async {
        let stream = model.stream(request);
        read_response(stream, text, live).await
    };
    within_deadline(work, generate).await?
}

async fn read_response(
    mut stream: ModelStream,
    text: &mut String,
    live: Option<&Live>,
) -> Result<ModelResponse, TurnError> {
    let mut response = ModelResponse::default();
    let mut published_bytes = 0;
    let mut next_publish = Instant::now();

    loop {
        let pending = live.filter(|_| published_bytes < text.len());
        let event = if let Some(live) = pending {
            tokio::select! {
                event = stream.next() => event,
                () = sleep_until(next_publish) => {
                    Event::Delta { text: &text[published_bytes..] }.publish(live);
                    published_bytes = text.len();
                    next_publish = Instant::now() + DELTA_INTERVAL;
                    continue;
                }
            }
        } else {
            stream.next().await
        };

        match event {
            Some(Ok(ModelEvent::Delta(chunk))) => text.push_str(&chunk),
            Some(Ok(ModelEvent::Call(call))) => response.calls.push(call),
            Some(Ok(ModelEvent::Original(original))) => response.original = Some(original),
            Some(Ok(ModelEvent::Done(usage))) => {
                if let Some(live) = pending {
                    Event::Delta {
                        text: &text[published_bytes..],
                    }
                    .publish(live);
                }
                response.usage = usage;
                return Ok(response);
            }
            Some(Err(error)) => return Err(TurnError::Failed(error.to_string())),
            None => {
                return Err(TurnError::Failed(
                    "the model stopped without finishing".into(),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_util::{FutureExt as _, stream};
    use loamz_agents_runtime::{Lives, Seen};
    use serde_json::Value;

    use super::*;

    #[tokio::test]
    async fn completion_flushes_all_unicode_text_once_and_keeps_cached_usage() {
        let live = Lives::default().of("session");
        let mut watcher = live.watch(0);
        let usage = Usage {
            input_tokens: 12,
            cached_tokens: 6,
            output_tokens: 2,
        };
        let events = stream::iter([
            Ok(ModelEvent::Delta("東京".into())),
            Ok(ModelEvent::Delta(" 👋".into())),
            Ok(ModelEvent::Done(usage)),
        ]);
        let mut text = String::new();
        let result = read_response(Box::pin(events), &mut text, Some(&live)).await;
        assert_eq!(text, "東京 👋");
        assert!(matches!(result, Ok(response) if response.usage == usage));
        let Some(Seen::Parts(parts)) = watcher.next().now_or_never() else {
            panic!("missing deltas")
        };
        let mut displayed = String::new();
        for part in parts {
            assert_eq!(part.kind, "message.delta");
            let data: Value = serde_json::from_str(&part.data).unwrap_or_default();
            displayed.push_str(data["text"].as_str().unwrap_or_default());
        }
        assert_eq!(displayed, text);
    }

    #[tokio::test]
    async fn a_truncated_stream_leaves_partial_text_without_reporting_success() {
        let events = stream::iter([Ok(ModelEvent::Delta("partial".into()))]);
        let mut text = String::new();
        let result = read_response(Box::pin(events), &mut text, None).await;
        assert!(matches!(result, Err(TurnError::Failed(_))));
        assert_eq!(text, "partial");
    }
}
