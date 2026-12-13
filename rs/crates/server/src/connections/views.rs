//! The response exposes the address only to people allowed to edit the connection.

use super::service::may_change;
use crate::{member::Member, state::Shared};
use loamz_agents_integration::{About, ConnectionKind, Part};
use loamz_agents_kernel::ToolSpec;
use loamz_agents_stores::Connection;
use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

/// A kind of system that a workspace can be connected to, with the words to ask for a connection.
#[derive(Serialize, ToSchema)]
#[schema(as = ConnectionKind)]
#[allow(clippy::struct_excessive_bools)]
pub(super) struct KindView {
    kind: &'static str,
    title: &'static str,
    address_label: &'static str,
    address_hint: &'static str,
    secret_label: &'static str,
    secret_hint: &'static str,
    /// Whether a workspace has at most one of it. Such a connection has no name of its own.
    one_per_workspace: bool,
    /// Whether only the workspace's admins add one.
    only_admins_add: bool,
    /// Whether an agent is given parts of it, such as catalogs.
    has_parts: bool,
    /// Whether knowledge can be imported from its volumes.
    has_files: bool,
}

impl From<&dyn ConnectionKind> for KindView {
    fn from(kind: &dyn ConnectionKind) -> Self {
        let about: &'static About = kind.about();
        Self {
            kind: about.kind,
            title: about.title,
            address_label: about.address_label,
            address_hint: about.address_hint,
            secret_label: about.secret_label,
            secret_hint: about.secret_hint,
            one_per_workspace: about.one_per_workspace,
            only_admins_add: about.only_admins_add,
            has_parts: about.has_parts,
            has_files: kind.files().is_some(),
        }
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = ConnectionKindList)]
pub(super) struct KindList {
    pub(super) items: Vec<KindView>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = Connection)]
pub(super) struct ConnectionView {
    id: String,
    kind: String,
    /// What its tools are named after: `loamz-data.query`, `mcp.<name>.<tool>`.
    name: String,
    /// Only for whoever may change the connection.
    address: Option<String>,
    has_secret: bool,
    owner: String,
    /// Whether the caller may give it another secret or remove it.
    may_change: bool,
    created_ms: i64,
}

#[derive(Serialize, ToSchema)]
pub(super) struct ConnectionList {
    pub(super) items: Vec<ConnectionView>,
}

/// A tool as the system itself names it.
#[derive(Serialize, ToSchema)]
pub(super) struct ConnectionTool {
    name: String,
    description: String,
    input_schema: Value,
}

impl From<ToolSpec> for ConnectionTool {
    fn from(tool: ToolSpec) -> Self {
        Self {
            name: tool.name,
            description: tool.description,
            input_schema: tool.parameters,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct ConnectionToolList {
    pub(super) items: Vec<ConnectionTool>,
}

/// Something in a connection that an agent can be given, such as a catalog.
#[derive(Serialize, ToSchema)]
pub(super) struct ConnectionPart {
    id: String,
    name: String,
}

impl From<Part> for ConnectionPart {
    fn from(part: Part) -> Self {
        Self {
            id: part.id,
            name: part.name,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct ConnectionPartList {
    pub(super) items: Vec<ConnectionPart>,
}

pub(super) fn connection_view(
    app: &Shared,
    member: &Member,
    connection: Connection,
) -> ConnectionView {
    let may_change = may_change(&app.connections, member, &connection);
    ConnectionView {
        id: connection.id,
        kind: connection.kind,
        name: connection.name,
        address: may_change.then_some(connection.address),
        has_secret: !connection.secret_ref.is_empty(),
        owner: connection.owner,
        may_change,
        created_ms: connection.created_ms,
    }
}
