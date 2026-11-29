use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use loamz_agents_kernel::{Limits, Model};
use loamz_agents_stores::{Agents, Threads};
use tokio_util::sync::CancellationToken;

use crate::{auth::Verifier, data::Data};

pub struct App {
    pub threads: Threads,
    pub agents: Agents,
    pub model: Arc<dyn Model>,
    pub verifier: Verifier,
    pub data: Arc<Data>,
    pub limits: Limits,
    /// The runs going now, by thread, so that one can be stopped.
    pub running: Mutex<HashMap<String, CancellationToken>>,
}

pub type Shared = Arc<App>;
