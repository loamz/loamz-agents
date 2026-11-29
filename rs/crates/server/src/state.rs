use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use loamz_agents_kernel::{Limits, Model};
use loamz_agents_stores::Threads;
use tokio_util::sync::CancellationToken;

use crate::auth::Verifier;

pub struct App {
    pub threads: Threads,
    pub model: Arc<dyn Model>,
    pub verifier: Verifier,
    pub limits: Limits,
    /// The runs going now, by thread, so that one can be stopped.
    pub running: Mutex<HashMap<String, CancellationToken>>,
}

pub type Shared = Arc<App>;
