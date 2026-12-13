//! What was added to this server. It is filled once, at start.

use std::sync::Arc;

use loamz_agents_kernel::web::SearchProvider;
use loamz_agents_knowledge::DocumentReader;

use crate::ConnectionKind;

#[derive(Clone, Default)]
pub struct Registry {
    connection_kinds: Vec<Arc<dyn ConnectionKind>>,
    document_readers: Vec<Arc<dyn DocumentReader>>,
    web_search: Option<Arc<dyn SearchProvider>>,
}

impl Registry {
    /// Lets workspaces connect to this kind of system.
    pub fn add_connection_kind(&mut self, kind: Arc<dyn ConnectionKind>) {
        self.connection_kinds.push(kind);
    }

    /// Reads files that the server cannot read itself.
    pub fn add_document_reader(&mut self, reader: Arc<dyn DocumentReader>) {
        self.document_readers.push(reader);
    }

    /// Gives agents web search. There is one engine for the whole server.
    pub fn set_web_search(&mut self, engine: Arc<dyn SearchProvider>) {
        self.web_search = Some(engine);
    }

    #[must_use]
    pub fn connection_kinds(&self) -> &[Arc<dyn ConnectionKind>] {
        &self.connection_kinds
    }

    #[must_use]
    pub fn document_readers(&self) -> &[Arc<dyn DocumentReader>] {
        &self.document_readers
    }

    #[must_use]
    pub fn web_search(&self) -> Option<Arc<dyn SearchProvider>> {
        self.web_search.clone()
    }
}
