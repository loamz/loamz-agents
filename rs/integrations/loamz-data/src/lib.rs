//! Loamz Data as something a workspace can be connected to. An admin names a Data workspace; from then on agents can be given its
//! catalogs, knowledge can import its volumes, and what happens there can wake agents.
//!
//! Data decides who may see what, on every single read. A person who talks to an agent is asked for as themselves, a workflow or an
//! always-on agent as the service principal whose token the admin gave the connection.

mod client;
mod events;
mod files;
mod query_result;
mod settings;
mod tools;

use std::sync::Arc;

use async_trait::async_trait;
use loamz_agents_integration::{
    About, ActingAs, ConnectionKind, Error, EventSource, Files, Link, NewAddress, Part, Result,
    TurnConnection,
};
use loamz_agents_kernel::{Tool, ToolSpec};

pub use client::{Data, Exchange};
use client::{Session, workspace_id};
pub use settings::Settings;

static ABOUT: About = About {
    kind: "loamz-data",
    title: "Loamz Data",
    address_label: "Data workspace",
    address_hint: "The id of the workspace in Loamz Data",
    secret_label: "Service principal token",
    secret_hint: "It starts with lsp_. Workflows and always-on agents read with it; people read as themselves.",
    one_per_workspace: true,
    only_admins_add: true,
    has_parts: true,
};

const SERVICE_TOKEN_PREFIX: &str = "lsp_";

pub struct LoamzData(Arc<Data>);

impl LoamzData {
    #[must_use]
    pub fn new(data: Data) -> Self {
        Self(Arc::new(data))
    }

    /// Whether whoever the session stands for may see its workspace.
    async fn check_workspace(&self, session: &Session, refused: &str) -> Result<()> {
        match self.0.get(session, "").await {
            Ok(_) => Ok(()),
            Err(Error::Unavailable(why)) => Err(Error::Unavailable(why)),
            Err(_) => Err(Error::Invalid(refused.into())),
        }
    }
}

#[async_trait]
impl ConnectionKind for LoamzData {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    fn claims(&self, address: &str) -> bool {
        self.0.serves(address)
    }

    async fn check(&self, new: &NewAddress<'_>) -> Result<String> {
        let workspace = new.address.trim();
        if !workspace_id(workspace) {
            return Err(Error::Invalid("that is not the id of a workspace".into()));
        }

        let person = Session {
            workspace: workspace.to_owned(),
            token: self.0.token_for(new.person, None).await?,
            catalogs: None,
        };
        self.check_workspace(
            &person,
            "Loamz Data has no such workspace, or you do not belong to it",
        )
        .await?;

        if let Some(secret) = new.secret {
            if !secret.starts_with(SERVICE_TOKEN_PREFIX) {
                return Err(Error::Invalid(
                    "the token is a Data service principal's (lsp_…)".into(),
                ));
            }
            let service = Session {
                token: secret.to_owned(),
                ..person
            };
            self.check_workspace(
                &service,
                "Loamz Data does not accept that token for this workspace",
            )
            .await?;
        }
        Ok(workspace.to_owned())
    }

    async fn offers(&self, _link: &dyn Link) -> Result<Vec<ToolSpec>> {
        Ok(tools::offers())
    }

    async fn tools(
        &self,
        connection: &TurnConnection,
        names: &[&str],
    ) -> Result<Vec<Arc<dyn Tool>>> {
        Ok(tools::build(&self.0, connection, names))
    }

    /// The catalogs of the workspace.
    async fn parts(&self, link: &dyn Link, acting: &ActingAs) -> Result<Vec<Part>> {
        let session = self.0.session(link, acting, None).await?;
        let found = self.0.get(&session, "/securables").await?;
        let catalogs = found["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| item["kind"] == "catalog");
        Ok(catalogs
            .filter_map(|catalog| {
                Some(Part {
                    id: catalog["id"].as_str()?.to_owned(),
                    name: catalog["name"].as_str()?.to_owned(),
                })
            })
            .collect())
    }

    fn files(&self) -> Option<&dyn Files> {
        Some(self.0.as_ref())
    }

    fn events(&self) -> Option<&dyn EventSource> {
        Some(self.0.as_ref())
    }
}
