//! Speech by `OpenAI`: `/v1/audio/transcriptions`, `/v1/audio/speech` and `/v1/realtime/client_secrets`.

use std::time::Duration;

use async_trait::async_trait;
use futures_util::StreamExt;
use loamz_agents_kernel::{FORMATS, Hints, Realtime, Say, Speech, Voice, VoiceError};
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use serde_json::json;

/// The most `OpenAI` takes in one recording.
pub const MAX_AUDIO_BYTES: usize = 25 << 20;
/// Speaking a long text takes a while to start.
const DEADLINE: Duration = Duration::from_mins(2);

/// The models and voices used when a request does not name one.
#[derive(Clone, Debug)]
pub struct VoiceModels {
    pub transcribe: String,
    pub speak: String,
    pub voice: String,
    pub realtime: String,
    pub realtime_voice: String,
}

impl Default for VoiceModels {
    fn default() -> Self {
        Self {
            transcribe: "gpt-4o-mini-transcribe".into(),
            speak: "gpt-4o-mini-tts".into(),
            voice: "coral".into(),
            realtime: "gpt-realtime".into(),
            realtime_voice: "marin".into(),
        }
    }
}

pub struct OpenAiVoice {
    http: reqwest::Client,
    base: String,
    key: String,
    /// Where transcription and speech go when they are not `OpenAI`'s (a local server with the same audio routes).
    speech: Option<(String, String)>,
    models: VoiceModels,
}

impl OpenAiVoice {
    /// `base` is the API root without a path.
    #[must_use]
    pub fn new(base: &str, key: String, models: VoiceModels) -> Self {
        Self {
            http: reqwest::Client::new(),
            base: base.trim_end_matches('/').to_owned(),
            key,
            speech: None,
            models,
        }
    }

    /// Sends transcription and speech to another server that speaks the same routes (`/v1/audio/transcriptions`,
    /// `/v1/audio/speech`); live voice keys still come from the first one.
    #[must_use]
    pub fn speech_at(mut self, base: &str, key: String) -> Self {
        self.speech = Some((base.trim_end_matches('/').to_owned(), key));
        self
    }

    fn speech_target(&self) -> (&str, &str) {
        self.speech
            .as_ref()
            .map_or((&self.base, &self.key), |(b, k)| (b, k))
    }
}

#[derive(Deserialize)]
struct Transcript {
    text: String,
}

#[derive(Deserialize)]
struct Secret {
    value: String,
    #[serde(default)]
    expires_at: i64,
}

/// What the vendor said was wrong, in its words, or a plain line when it said nothing readable.
fn refusal(status: u16, body: &str) -> VoiceError {
    #[derive(Deserialize)]
    struct Failure {
        error: Detail,
    }
    #[derive(Deserialize)]
    struct Detail {
        message: String,
    }
    if status == 401 || status == 403 {
        return VoiceError::Unavailable("the speech provider refused the key".into());
    }
    let said = serde_json::from_str::<Failure>(body).map_or_else(
        |_| format!("the speech provider answered {status}"),
        |f| f.error.message,
    );
    if (400..500).contains(&status) && status != 429 {
        VoiceError::Invalid(said)
    } else {
        VoiceError::Unavailable(said)
    }
}

fn unreachable_provider<T>(_: T) -> VoiceError {
    VoiceError::Unavailable("the speech provider could not be reached".into())
}

#[async_trait]
impl Voice for OpenAiVoice {
    async fn transcribe(
        &self,
        audio: Vec<u8>,
        filename: &str,
        hints: &Hints,
    ) -> Result<String, VoiceError> {
        if audio.is_empty() {
            return Err(VoiceError::Invalid("the recording is empty".into()));
        }
        if audio.len() > MAX_AUDIO_BYTES {
            return Err(VoiceError::Invalid("a recording is 25 MiB at most".into()));
        }
        let mut form = Form::new()
            .text(
                "model",
                hints
                    .model
                    .clone()
                    .unwrap_or_else(|| self.models.transcribe.clone()),
            )
            .part(
                "file",
                Part::bytes(audio)
                    .file_name(filename.rsplit('/').next().unwrap_or("audio").to_owned()),
            );
        if let Some(language) = hints.language.as_deref().filter(|l| !l.is_empty()) {
            form = form.text("language", language.to_owned());
        }
        if let Some(prompt) = hints.prompt.as_deref().filter(|p| !p.is_empty()) {
            form = form.text("prompt", prompt.to_owned());
        }
        let response = self
            .http
            .post(format!(
                "{}/v1/audio/transcriptions",
                self.speech_target().0
            ))
            .timeout(DEADLINE)
            .bearer_auth(self.speech_target().1)
            .multipart(form)
            .send()
            .await
            .map_err(unreachable_provider)?;
        let status = response.status().as_u16();
        let body = response.text().await.map_err(unreachable_provider)?;
        if status != 200 {
            return Err(refusal(status, &body));
        }
        serde_json::from_str::<Transcript>(&body)
            .map(|t| t.text)
            .map_err(|_| {
                VoiceError::Unavailable("the speech provider sent something unreadable".into())
            })
    }

    async fn speak(&self, say: &Say) -> Result<Speech, VoiceError> {
        if say.text.trim().is_empty() {
            return Err(VoiceError::Invalid("there is no text to speak".into()));
        }
        let format = say.format.as_deref().unwrap_or("mp3");
        let Some((_, content_type)) = FORMATS.iter().find(|(f, _)| *f == format) else {
            return Err(VoiceError::Invalid(format!(
                "the formats are {}",
                FORMATS.map(|(f, _)| f).join(", ")
            )));
        };
        let mut body = json!({
            "model": say.model.clone().unwrap_or_else(|| self.models.speak.clone()),
            "input": say.text,
            "voice": say.voice.clone().unwrap_or_else(|| self.models.voice.clone()),
            "response_format": format,
        });
        if let Some(style) = say.style.as_deref().filter(|s| !s.is_empty()) {
            body["instructions"] = json!(style);
        }
        let response = self
            .http
            .post(format!("{}/v1/audio/speech", self.speech_target().0))
            .timeout(DEADLINE)
            .bearer_auth(self.speech_target().1)
            .json(&body)
            .send()
            .await
            .map_err(unreachable_provider)?;
        let status = response.status().as_u16();
        if status != 200 {
            let said = response.text().await.unwrap_or_default();
            return Err(refusal(status, &said));
        }
        Ok(Speech {
            content_type: (*content_type).to_owned(),
            chunks: Box::pin(
                response
                    .bytes_stream()
                    .map(|c| c.map(|b| b.to_vec()).map_err(unreachable_provider)),
            ),
        })
    }

    async fn realtime(
        &self,
        model: Option<&str>,
        voice: Option<&str>,
    ) -> Result<Realtime, VoiceError> {
        let model = model.unwrap_or(&self.models.realtime);
        let response = self
            .http
            .post(format!("{}/v1/realtime/client_secrets", self.base))
            .timeout(Duration::from_secs(30))
            .bearer_auth(&self.key)
            .json(&json!({"session": {
                "type": "realtime",
                "model": model,
                "audio": {"output": {"voice": voice.unwrap_or(&self.models.realtime_voice)}},
            }}))
            .send()
            .await
            .map_err(unreachable_provider)?;
        let status = response.status().as_u16();
        let body = response.text().await.map_err(unreachable_provider)?;
        if status != 200 {
            return Err(refusal(status, &body));
        }
        let secret: Secret = serde_json::from_str(&body).map_err(|_| {
            VoiceError::Unavailable("the speech provider sent something unreadable".into())
        })?;
        Ok(Realtime {
            client_secret: secret.value,
            expires_at: secret.expires_at,
            model: model.to_owned(),
        })
    }
}
