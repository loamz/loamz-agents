//! The server's `OpenAPI` document, put together from each area's own annotations. `specs/agents/v1/openapi.yaml` is its output:
//! `loamz-agents openapi > specs/agents/v1/openapi.yaml`, and a test holds the two equal.

use utoipa::OpenApi as _;

/// The committed document.
pub const COMMITTED: &str = include_str!("../../../../specs/agents/v1/openapi.yaml");

#[must_use]
pub fn generated() -> utoipa::openapi::OpenApi {
    let mut doc = crate::sessions::openapi();
    doc.merge(crate::agents::Doc::openapi());
    doc.merge(crate::workflows::doc());
    doc.merge(crate::approvals::Doc::openapi());
    doc.merge(crate::audit::Doc::openapi());
    doc.merge(crate::budget::Doc::openapi());
    doc.merge(crate::files::Doc::openapi());
    doc.merge(crate::spaces::Doc::openapi());
    doc.merge(crate::invitations::Doc::openapi());
    doc.merge(crate::skills::Doc::openapi());
    doc.merge(crate::erase::Doc::openapi());
    doc.merge(crate::topics::Doc::openapi());
    doc.merge(crate::triggers::Doc::openapi());
    doc.merge(crate::knowledge::doc());
    doc.merge(crate::connections::Doc::openapi());
    doc.merge(crate::marketplace::Doc::openapi());
    doc.merge(crate::voice::Doc::openapi());
    doc.merge(crate::deployments::doc());
    doc.merge(crate::ag_ui::doc());
    doc.info = utoipa::openapi::InfoBuilder::new()
        .title("Loamz Agents")
        .description(Some("Agents that act for a person. Every call carries a Keycloak bearer token for the audience `loamz-agents`. Errors are RFC 9457 problem documents. A caller who may not see a thing is told it does not exist (404)."))
        .version("1.0.0")
        .build();
    doc
}

/// The document as YAML.
pub fn yaml() -> Result<String, yaml_serde::Error> {
    generated().to_yaml()
}
