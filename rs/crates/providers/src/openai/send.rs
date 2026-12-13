//! Getting a request through: not too many at once, and once more when the vendor is busy or stumbles.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use loamz_agents_kernel::ModelError;
use serde::Deserialize;
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::{Instant, sleep, sleep_until},
};

/// The calls that are under way at once from this server.
const AT_ONCE: usize = 256;
/// The longest the vendor can make us wait before we try again.
const MAX_WAIT: Duration = Duration::from_secs(20);

/// Everybody who asks the same vendor goes through the same one.
#[derive(Clone)]
pub(super) struct Gate {
    places: Arc<Semaphore>,
    /// The vendor said that it is too much: nobody asks before this.
    quiet: Arc<Mutex<Option<Instant>>>,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            places: Arc::new(Semaphore::new(AT_ONCE)),
            quiet: Arc::default(),
        }
    }
}

/// An answer that has begun. While it is read, it takes one of the places.
pub(super) struct Begun {
    pub response: reqwest::Response,
    _place: OwnedSemaphorePermit,
}

/// Why there is no answer.
pub(super) struct Refused {
    pub error: ModelError,
    /// The vendor says that something in the request is wrong.
    pub invalid: bool,
}

impl From<Refused> for ModelError {
    fn from(refused: Refused) -> Self {
        refused.error
    }
}

enum Failed {
    /// It may go better in a while.
    Busy(Duration, ModelError),
    Final(Refused),
}

impl From<Failed> for Refused {
    fn from(failed: Failed) -> Self {
        match failed {
            Failed::Final(refused) => refused,
            Failed::Busy(_, error) => Self {
                error,
                invalid: false,
            },
        }
    }
}

fn unreachable() -> ModelError {
    ModelError::Transport("the model provider could not be reached".into())
}

impl Gate {
    /// Sends the request. Nothing of an answer was shown yet, so asking a second time does no harm.
    pub(super) async fn send(&self, request: reqwest::RequestBuilder) -> Result<Begun, Refused> {
        let place = self.places.clone().acquire_owned().await;
        let place = place.map_err(|_| Failed::Busy(Duration::ZERO, unreachable()))?;
        let again = request.try_clone();
        let response = match self.attempt(request).await {
            Ok(response) => response,
            Err(Failed::Busy(wait, error)) => {
                let Some(again) = again else {
                    return Err(Failed::Busy(wait, error).into());
                };
                sleep(wait).await;
                self.attempt(again).await?
            }
            Err(failed) => return Err(failed.into()),
        };
        Ok(Begun {
            response,
            _place: place,
        })
    }

    async fn attempt(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response, Failed> {
        let quiet = *self.quiet.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(until) = quiet {
            sleep_until(until).await;
        }
        let Ok(response) = request.send().await else {
            return Err(Failed::Busy(Duration::from_secs(1), unreachable()));
        };
        let status = response.status().as_u16();
        if status == 200 {
            return Ok(response);
        }
        let wait = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()?.parse().ok())
            .map_or(Duration::from_secs(1), Duration::from_secs)
            .min(MAX_WAIT);
        let body = response.text().await.unwrap_or_default();
        let error = ModelError::Provider(refusal(status, &body));
        // A bill that was not paid is also "too many requests"; waiting does not help there.
        let busy = status == 429 && !body.contains("insufficient_quota");
        if busy {
            let mut quiet = self.quiet.lock().unwrap_or_else(PoisonError::into_inner);
            *quiet = Some(Instant::now() + wait);
        }
        Err(if busy || status >= 500 {
            Failed::Busy(wait, error)
        } else {
            Failed::Final(Refused {
                error,
                invalid: status == 400,
            })
        })
    }
}

#[derive(Deserialize)]
struct Failure {
    error: FailureBody,
}

#[derive(Deserialize)]
pub(super) struct FailureBody {
    pub message: String,
}

/// What a person may be told of a refusal: the vendor's words, except for a refused key (its message quotes part of the key).
pub(super) fn refusal(status: u16, body: &str) -> String {
    if status == 401 || status == 403 {
        return "the model provider refused the key".into();
    }
    serde_json::from_str::<Failure>(body).map_or_else(
        |_| format!("the model provider answered {status}"),
        |f| f.error.message,
    )
}
