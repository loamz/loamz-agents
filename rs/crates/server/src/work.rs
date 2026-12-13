//! What this server does besides answering requests: it takes the tasks that are due, each kind with its own executor.

use std::{collections::HashMap, sync::Arc};

use loamz_agents_runtime::{Executor, Kind};

use crate::{knowledge::ImportFileExecutor, sessions::AgentTurnExecutor, state::Shared};

/// Starts this server's work: from here on it takes outcome is due.
pub async fn start(app: &Shared) {
    let executors = HashMap::from([
        (
            Kind::Agent,
            Arc::new(AgentTurnExecutor::new(app)) as Arc<dyn Executor>,
        ),
        (Kind::Import, Arc::new(ImportFileExecutor(app.clone()))),
    ]);
    app.runtime.start(executors).await;
}
