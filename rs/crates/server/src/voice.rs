//! Speech: a recording to text, text to audio, and a short-lived key for a browser's live voice session. Anyone in the workspace may use
//! it; the recording and the text go to the speech provider and nowhere else, and nothing of them is kept.

use axum::{
    Json,
    body::Body,
    extract::{DefaultBodyLimit, Query, State},
    handler::Handler as _,
    http::header,
    response::Response,
};
use loamz_agents_kernel::{Hints, Say, VoiceError};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::{
    error::{Error, Result},
    http::{Problem, Routes},
    member::Member,
    state::Shared,
};

/// The most a recording may be (the provider's own limit).
const MAX_AUDIO: usize = 25 << 20;
const MAX_TEXT: usize = 4096;

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct Recording {
    /// The recording's file name; its extension tells the provider the format (`webm`, `mp3`, `wav`, `m4a`).
    filename: Option<String>,
    /// A speech-to-text model of the provider, instead of the server's default.
    model: Option<String>,
    /// The language spoken, as a two-letter code.
    language: Option<String>,
    /// Words likely to be said, so names and terms are spelled right.
    prompt: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct Transcript {
    text: String,
}

#[derive(Deserialize, ToSchema)]
struct Speak {
    /// What to say, at most 4096 characters.
    text: String,
    model: Option<String>,
    voice: Option<String>,
    /// `mp3` (the default), `opus`, `aac`, `flac`, `wav` or `pcm`.
    format: Option<String>,
    /// A style to speak in, for models that take one.
    style: Option<String>,
}

#[derive(Default, Deserialize, ToSchema)]
struct NewSession {
    model: Option<String>,
    voice: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct RealtimeSession {
    /// Used once by the browser to open its live voice session with the provider; it expires soon.
    client_secret: String,
    /// When the secret expires, in seconds since 1970.
    expires_at: i64,
    model: String,
}

fn failed(e: VoiceError) -> Error {
    match e {
        VoiceError::Invalid(m) => Error::Invalid(m),
        VoiceError::Unavailable(m) => Error::Unavailable(m),
    }
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/audio/transcriptions", operation_id = "audio_transcribe", tag = "audio", params(WorkspacePath, Recording),
    request_body(content = crate::http::Binary, content_type = "application/octet-stream", description = "The recording's bytes, at most 25 MiB."),
    summary = "Turns a recording into text.",
    responses(
        (status = 200, description = "What was said.", body = Transcript),
        (status = 400, description = "The recording is empty, too large or not a format the provider reads.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The speech provider refused or could not be reached.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn transcribe(
    State(app): State<Shared>,
    _: Member,
    Query(q): Query<Recording>,
    audio: axum::body::Bytes,
) -> Result<Json<Transcript>> {
    let hints = Hints {
        model: q.model,
        language: q.language,
        prompt: q.prompt,
    };
    let text = app
        .voice
        .transcribe(
            audio.to_vec(),
            q.filename.as_deref().unwrap_or("audio.webm"),
            &hints,
        )
        .await
        .map_err(failed)?;
    Ok(Json(Transcript { text }))
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/audio/speech", operation_id = "audio_speak", tag = "audio", params(WorkspacePath), request_body = Speak,
    summary = "Speaks a text, streamed back as audio.",
    responses(
        (status = 200, description = "The audio, in the format asked for.", body = crate::http::Binary, content_type = "application/octet-stream"),
        (status = 400, description = "No text, too long, or an unknown format.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The speech provider refused or could not be reached.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn speak(State(app): State<Shared>, _: Member, body: axum::body::Bytes) -> Result<Response> {
    let req: Speak = serde_json::from_slice(&body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    if req.text.chars().count() > MAX_TEXT {
        return Err(Error::Invalid(format!(
            "a text is {MAX_TEXT} characters at most"
        )));
    }
    let speech = app
        .voice
        .speak(&Say {
            text: req.text,
            model: req.model,
            voice: req.voice,
            format: req.format,
            style: req.style,
        })
        .await
        .map_err(failed)?;
    Response::builder()
        .header(header::CONTENT_TYPE, speech.content_type)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Body::from_stream(speech.chunks))
        .map_err(|_| Error::Internal)
}

#[utoipa::path(
    post, path = "/api/v1/workspaces/{ws}/audio/realtime-sessions", operation_id = "audio_realtime_session", tag = "audio", params(WorkspacePath), request_body(content = NewSession, description = "Optional."),
    summary = "A short-lived key for the browser's own live voice session with the provider, so it never holds the server's key.",
    responses(
        (status = 200, description = "The key.", body = RealtimeSession),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        (status = 401, description = "No valid token.", body = Problem, content_type = "application/problem+json"),
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json"),
        (status = 503, description = "The speech provider refused or could not be reached.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn realtime(
    State(app): State<Shared>,
    _: Member,
    body: axum::body::Bytes,
) -> Result<Json<RealtimeSession>> {
    let req: NewSession = if body.is_empty() {
        NewSession::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?
    };
    let made = app
        .voice
        .realtime(req.model.as_deref(), req.voice.as_deref())
        .await
        .map_err(failed)?;
    Ok(Json(RealtimeSession {
        client_secret: made.client_secret,
        expires_at: made.expires_at,
        model: made.model,
    }))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .post(
            "/api/v1/workspaces/{ws}/audio/transcriptions",
            transcribe.layer(DefaultBodyLimit::max(MAX_AUDIO)),
        )
        .post("/api/v1/workspaces/{ws}/audio/speech", speak)
        .post("/api/v1/workspaces/{ws}/audio/realtime-sessions", realtime)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(transcribe, speak, realtime), components(schemas(Problem)))]
pub struct Doc;
