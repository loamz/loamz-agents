//! Speech: a recording to text, text to audio, and a short-lived key for a browser's live voice session. One contract; each vendor is an
//! adapter in the providers crate, so nothing else names one.

use std::pin::Pin;

use async_trait::async_trait;
use futures_util::Stream;

/// The audio formats text can be spoken in.
pub const FORMATS: [(&str, &str); 6] = [
    ("mp3", "audio/mpeg"),
    ("opus", "audio/ogg; codecs=opus"),
    ("aac", "audio/aac"),
    ("flac", "audio/flac"),
    ("wav", "audio/wav"),
    ("pcm", "audio/pcm"),
];

#[derive(Debug, thiserror::Error)]
pub enum VoiceError {
    /// What was asked cannot be done as asked (an empty recording, an unknown format); the person can change it.
    #[error("{0}")]
    Invalid(String),
    /// The speech service refused or could not be reached.
    #[error("{0}")]
    Unavailable(String),
}

/// What helps a transcription: all optional.
#[derive(Clone, Debug, Default)]
pub struct Hints {
    /// A model of the vendor's, instead of the server's default.
    pub model: Option<String>,
    /// The language spoken, as a two-letter code.
    pub language: Option<String>,
    /// Words that are likely to be said, so names and terms are spelled right.
    pub prompt: Option<String>,
}

/// Text to speak.
#[derive(Clone, Debug, Default)]
pub struct Say {
    pub text: String,
    pub model: Option<String>,
    pub voice: Option<String>,
    /// One of `FORMATS`; `mp3` when absent.
    pub format: Option<String>,
    /// A style to speak in, for models that take one.
    pub style: Option<String>,
}

pub type Chunks = Pin<Box<dyn Stream<Item = Result<Vec<u8>, VoiceError>> + Send>>;

/// Audio that is already coming: the vendor has accepted the request, so a refusal is an error before this exists.
pub struct Speech {
    pub content_type: String,
    pub chunks: Chunks,
}

/// A key a browser may use for one live voice session, so it never holds the server's own key.
#[derive(Clone, Debug)]
pub struct Realtime {
    pub client_secret: String,
    pub expires_at: i64,
    pub model: String,
}

#[async_trait]
pub trait Voice: Send + Sync {
    async fn transcribe(
        &self,
        audio: Vec<u8>,
        filename: &str,
        hints: &Hints,
    ) -> Result<String, VoiceError>;

    async fn speak(&self, say: &Say) -> Result<Speech, VoiceError>;

    async fn realtime(
        &self,
        model: Option<&str>,
        voice: Option<&str>,
    ) -> Result<Realtime, VoiceError>;
}
