//! Each model call produces exactly one step, including internal memory updates.

use crate::{
    ModelRequest, Operation, Step,
    context::{self, MemoryUpdate},
};

use super::{Turn, TurnError, streaming::stream_response};

impl Turn<'_> {
    pub(super) async fn generate_response(
        &mut self,
        open: &[Operation],
    ) -> Result<Step, TurnError> {
        if self.model_call_count >= self.agent.limits.max_calls {
            return Err(TurnError::Failed(
                "the agent used all the steps it is allowed without finishing".into(),
            ));
        }
        self.model_call_count += 1;

        if let Some(boundary) = context::summary_boundary(
            &self.conversation.entries,
            self.request_tokens(),
            self.agent.limits.context_tokens,
        ) {
            return self.update_memory(boundary).await;
        }

        let request = ModelRequest {
            conversation: self.conversation.session.id.clone(),
            messages: context::build_messages(&self.agent.instructions, &self.conversation, open),
            tools: self.tools.specs.clone(),
            max_output_tokens: self.agent.limits.max_output_tokens,
        };
        let response = stream_response(
            self.work,
            self.agent.model.as_ref(),
            request,
            &mut self.pending_response,
            Some(self.live),
        )
        .await?;
        self.total_usage = self.total_usage.plus(response.usage);

        let operations = response
            .calls
            .into_iter()
            .map(|call| self.tools.plan_call(call, self.agent.ask_first))
            .collect();
        Ok(Step::Said {
            text: self.pending_response.clone(),
            operations,
            original: response.original,
            usage: response.usage,
            pinned: self.agent.version.clone(),
        })
    }

    async fn update_memory(&mut self, boundary: usize) -> Result<Step, TurnError> {
        let context_limit = self.agent.limits.context_tokens;
        let update = MemoryUpdate::plan(
            &self.conversation.session.summary,
            &self.conversation.entries[..boundary],
            context_limit,
            self.shortening_attempted,
        );
        // If the model fails to shorten its notes, keep appending for this turn.
        if matches!(update, MemoryUpdate::Shorten { .. }) {
            self.shortening_attempted = true;
        }

        let request = ModelRequest {
            conversation: String::new(),
            messages: update.messages(context_limit),
            tools: Vec::new(),
            max_output_tokens: self.agent.limits.max_output_tokens,
        };
        let mut private_notes = String::new();
        let response = stream_response(
            self.work,
            self.agent.model.as_ref(),
            request,
            &mut private_notes,
            None,
        )
        .await?;
        self.total_usage = self.total_usage.plus(response.usage);

        let (text, upto) = update.apply(&private_notes, context_limit);
        Ok(Step::Summary {
            text,
            upto,
            usage: response.usage,
        })
    }
}
