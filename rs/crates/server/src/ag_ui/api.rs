//! The HTTP side of AG-UI: one run per request, answered as a stream of AG-UI events, and stopping an answer.

use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{StatusCode, request::Parts},
    response::{
        IntoResponse, Response,
        sse::{KeepAlive, Sse},
    },
};
use futures_util::StreamExt as _;
use loamz_agents_runtime::saved_id;
use loamz_agents_stores::{MAX_WAITING, NewMessage, Sent};
use serde::Deserialize;
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::{
    door::{Customer, admit},
    input::{self, RunInput},
    resume::{self, Answer, Refusal},
    stream::{self, Followed, Start},
};
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    sessions::{elsewhere_for, stop_answer},
    state::Shared,
};

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct DeploymentPath {
    /// The deployment's id.
    deployment: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct StopInput {
    thread_id: String,
}

/// Refuses a new message the deployment or the workspace has no room for.
async fn within_limits(app: &Shared, customer: &Customer) -> Result<()> {
    let deployment = &customer.deployment;
    if let Some(window) = app.budgets.exhausted(customer.workspace()).await? {
        return Err(Error::Exhausted(window.used_up()));
    }
    if let Some(limit) = deployment.limits.tokens_per_day
        && app.deployments.tokens_today(&deployment.id).await? >= limit
    {
        return Err(Error::Exhausted(
            "the deployment has used its tokens for today".into(),
        ));
    }
    if let Some(limit) = deployment.limits.messages_per_user_per_hour
        && app
            .deployments
            .messages_last_hour(&deployment.id, &customer.owner)
            .await?
            >= limit
    {
        return Err(Error::Exhausted(format!(
            "a customer may send {limit} messages an hour"
        )));
    }
    Ok(())
}

/// Where the run begins: after the customer's new message, after answers to the agent's questions, or again from what was saved.
async fn begin(
    app: &Shared,
    customer: &Customer,
    session: &str,
    input: &RunInput,
) -> Result<std::result::Result<Start, Refusal>> {
    let workspace = customer.workspace();
    let open = app.approvals.waiting_in(workspace, session).await?;
    if !input.resume.is_empty() {
        return Ok(
            match resume::answer(app, customer, session, &open, &input.resume).await? {
                Answer::Decided => Ok(Start::Turn),
                Answer::Repeated => Ok(Start::Rejoin),
                Answer::Refused(refusal) => Err(refusal),
            },
        );
    }
    let Some(message) = input.newest_user_message()? else {
        return Ok(Ok(Start::Rejoin));
    };
    if app.sessions.has_message(session, &message.id).await? {
        return Ok(Ok(Start::Rejoin));
    }
    if !open.is_empty() {
        return Ok(Err(Refusal::InterruptOpen));
    }
    within_limits(app, customer).await?;
    let new = NewMessage {
        id: &message.id,
        text: &message.text,
        files: &[],
    };
    let follows = Some((customer.owner.as_str(), app.runtime.server()));
    match app.sessions.send(workspace, session, &new, follows).await? {
        Sent::Accepted(id) => Ok(Ok(Start::Message(id))),
        Sent::Already(_) => Ok(Ok(Start::Rejoin)),
        Sent::Full => Err(Error::Exhausted(format!(
            "{MAX_WAITING} messages already wait in this thread"
        ))),
        Sent::NoSession => Err(Error::NotFound),
    }
}

#[utoipa::path(
    post, path = "/api/v1/ag-ui/{deployment}", operation_id = "ag_ui_run", tag = "ag-ui", params(DeploymentPath), request_body = RunInput,
    summary = "One AG-UI run, for a customer of the developer's app.",
    description = "Called by the app's server with a key of the deployment (`Authorization: Bearer`) and the customer's id in `Loamz-User`; the key never goes to a browser. Only the newest user message is read. A run without a new message reads the thread again. Answers to the agent's questions go in `resume`. See docs/design/deployments.md.",
    responses(
        (status = 200, description = "AG-UI events (protocol 1.0), each as the data of a server-sent event.", body = String, content_type = "text/event-stream"),
        (status = 400, description = "Not a RunAgentInput, not text, or no customer named.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 403, description = "The deployment is switched off.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such deployment.", body = Problem, content_type = "application/problem+json"),
        (status = 429, description = "The workspace's budget, the deployment's tokens for the day, or the customer's messages for the hour are used up.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn run(
    State(app): State<Shared>,
    Path(id): Path<String>,
    parts: Parts,
    body: Bytes,
) -> Result<Response> {
    let customer = admit(&app, &id, &parts.headers).await?;
    let input = input::parse(&body)?;
    let d = &customer.deployment;
    let thread = (customer.user.as_str(), input.thread_id.as_str());
    let session = app
        .deployments
        .conversation(&d.workspace, &d.id, &d.agent, thread)
        .await?;
    if let Some(there) = elsewhere_for(&app, &customer.owner, &session, &parts, body).await? {
        return Ok(there);
    }
    // In this order nothing falls between what was saved and what comes.
    let live = app.lives.of(&session);
    let position = app.sessions.position(&session).await?;
    live.at(position, 0);
    let watch = live.watch(saved_id(position));
    let sse = |events| {
        Sse::new(events)
            .keep_alive(KeepAlive::default())
            .into_response()
    };
    Ok(match begin(&app, &customer, &session, &input).await? {
        Err(refusal) => sse(stream::refused(&input.thread_id, &input.run_id, refusal).boxed()),
        Ok(start) => {
            let run = Followed {
                app: app.clone(),
                workspace: d.workspace.clone(),
                session,
                key: customer.key.clone(),
                thread: input.thread_id.clone(),
                run_id: input.run_id.clone(),
            };
            sse(stream::events(run, watch, start).boxed())
        }
    })
}

#[utoipa::path(
    post, path = "/api/v1/ag-ui/{deployment}/stop", operation_id = "ag_ui_stop", tag = "ag-ui", params(DeploymentPath), request_body = StopInput,
    summary = "Stop the answer being written in a customer's thread. What was said so far is kept; stopping again changes nothing.",
    responses(
        (status = 204, description = "Stopped, or nothing was being answered."),
        (status = 400, description = "No thread, or no customer named.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 403, description = "The deployment is switched off.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "No such deployment.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn stop(
    State(app): State<Shared>,
    Path(id): Path<String>,
    parts: Parts,
    body: Bytes,
) -> Result<Response> {
    let customer = admit(&app, &id, &parts.headers).await?;
    let asked: StopInput = serde_json::from_slice(&body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    let d = &customer.deployment;
    let thread = (customer.user.as_str(), asked.thread_id.as_str());
    let Some(session) = app
        .deployments
        .find_conversation(&d.id, &d.agent, thread)
        .await?
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    if let Some(there) = elsewhere_for(&app, &customer.owner, &session, &parts, body).await? {
        return Ok(there);
    }
    stop_answer(&app, &d.workspace, &session).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub(super) fn routes() -> Routes {
    Routes::new()
        .post("/api/v1/ag-ui/{deployment}", run)
        .post("/api/v1/ag-ui/{deployment}/stop", stop)
}

#[derive(OpenApi)]
#[openapi(paths(run, stop), components(schemas(Problem)))]
pub(super) struct Doc;
