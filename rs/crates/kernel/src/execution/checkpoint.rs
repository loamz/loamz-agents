//! Keep a local transcript for the next request without reloading it after each save.

use loamz_agents_runtime::{Live, Owned};

use crate::{Cause, Conversation, Entry, Event, Measured, Message, Saved, Step, Then, context};

use super::{Turn, TurnError, within_deadline};

impl Turn<'_> {
    pub(super) async fn save_checkpoint(&mut self, step: Step) -> Result<Then, TurnError> {
        // Apply locally first so the reservation includes the result we are saving.
        // A failed save ends this turn and discards the local copy.
        self.conversation.apply_step(&step, self.position);
        let reserve = self.request_tokens() + self.agent.limits.max_output_tokens as usize;
        let reserve = i64::try_from(reserve).unwrap_or(i64::MAX);
        let owned = &self.work.task.owned;
        let mut saved = self.executor.store.save(owned, &step, reserve).await?;

        if let Step::Said { text, .. } = step {
            self.pending_response.clear();
            self.last_saved_response = text;
        }
        self.position = saved.position;
        publish_incoming(self.live, owned, &saved);

        if !saved.taken.is_empty() {
            let attach = self
                .executor
                .prepare
                .attach(&self.work.task, &mut saved.taken);
            within_deadline(self.work, attach)
                .await?
                .map_err(TurnError::Failed)?;
            self.conversation.entries.extend(saved.taken);
        }
        Ok(saved.then)
    }

    pub(super) fn request_tokens(&self) -> usize {
        context::estimate_request_tokens(
            &self.agent.instructions,
            self.tools.schema_tokens,
            &self.conversation,
        )
    }
}

/// Use the previous position for incoming events. A client that just loaded the
/// committed position already has these messages and must skip their events.
pub(super) fn publish_incoming(live: &Live, owned: &Owned, saved: &Saved) {
    live.at(saved.position_before_incoming(), owned.generation);
    for entry in &saved.taken {
        Event::Taken(entry).publish(live);
    }
    live.at(saved.position, owned.generation);
}

impl Conversation {
    fn apply_step(&mut self, step: &Step, mut position: i64) {
        match step {
            Step::Look | Step::Ask(_) => {}
            Step::Summary { text, upto, .. } => {
                self.session.summary.clone_from(text);
                self.session.measured = Measured::default();
                self.entries.retain(|entry| entry.seq > *upto);
            }
            Step::Said {
                text,
                operations,
                original,
                usage,
                ..
            } => {
                let calls = operations
                    .iter()
                    .map(|operation| operation.call.clone())
                    .collect();
                let mut message = Message::assistant(text.clone(), calls);
                message.original.clone_from(original);
                self.session.measured = Measured {
                    tokens: usage.input_tokens + usage.output_tokens,
                    upto: position + 1,
                };
                self.append_message(position + 1, message);
            }
            Step::Answered(answers) => {
                for answer in answers {
                    if let Some(notes) = &answer.notes {
                        self.session.notes.clone_from(notes);
                    }
                    position += 1;
                    self.append_message(position, answer.message());
                }
            }
        }
    }

    fn append_message(&mut self, seq: i64, message: Message) {
        self.entries.push(Entry {
            id: String::new(),
            seq,
            cause: Cause::Agent,
            at_ms: 0,
            message,
            files: Vec::new(),
        });
    }
}
