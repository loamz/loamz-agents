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
    #[error("{0}")]
    Invalid(String), // Input or format needs correction
    #[error("{0}")]
    Unavailable(String), // Provider refused or could not be reached
}

/// Optional hints for speech transcription.
#[derive(Clone, Debug, Default)]
pub struct Hints {
    pub model: Option<String>,    // Override the default transcription model
    pub language: Option<String>, // Two-letter language code
    pub prompt: Option<String>,   // Expected words, names and terms
}

/// Text to speak.
#[derive(Clone, Debug, Default)]
pub struct Say {
    pub text: String,
    pub model: Option<String>,
    pub voice: Option<String>,
    pub format: Option<String>, // Defaults to mp3
    pub style: Option<String>,  // Speaking style, if supported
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
