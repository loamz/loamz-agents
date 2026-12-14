//! The HTTP side of the marketplace: reads requests, builds responses.

//! The marketplace: what Loamz ships (skills, tools, connectors, agent templates, plugins) as a read-only catalog, and what each person
//! has switched on from it, with the choice (allow, ask, block) for each group of an item's abilities. Reading may start as allowed;
//! writing and deleting never do unless the person says so. The catalog is data in `catalog/marketplace.json`, so a listing is added
//! by editing that file, not code.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use loamz_agents_stores::Install as Stored;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use utoipa::{IntoParams, OpenApi, ToSchema};

use super::catalog::{Choice, Group, Kind, Listing, data, find, start};
use crate::{
    error::{Error, Result},
    http::{Problem, Routes, Unauthorized},
    member::Member,
    state::Shared,
};

#[derive(Serialize, ToSchema)]
struct Catalog {
    items: Vec<Listing>,
    categories: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct Installed {
    /// The id of the listing.
    pub(super) id: String,
    pub(super) permissions: BTreeMap<Group, Choice>,
    pub(super) enabled: bool,
    pub(super) added_ms: i64,
}

#[derive(Serialize, ToSchema)]
struct InstalledList {
    items: Vec<Installed>,
}

#[derive(Default, Deserialize, ToSchema)]
struct NewInstall {
    /// The person's choices; a group left out starts as the listing says.
    #[serde(default)]
    permissions: BTreeMap<Group, Choice>,
}

#[derive(Deserialize, ToSchema)]
struct InstallChange {
    enabled: Option<bool>,
    /// Groups to change; the others keep their choice.
    permissions: Option<BTreeMap<Group, Choice>>,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct WorkspacePath {
    ws: String,
}

#[derive(IntoParams)]
#[into_params(parameter_in = Path)]
#[allow(dead_code)]
struct ItemPath {
    ws: String,
    /// The id of a listing.
    item: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct Filter {
    kind: Option<Kind>,
    category: Option<String>,
    /// Words in the name, tagline or description.
    q: Option<String>,
    /// `recommended` (the order of the catalog), `newest` or `name`.
    sort: Option<String>,
}

pub(super) fn installed(s: Stored) -> Result<Installed> {
    Ok(Installed {
        id: s.item,
        permissions: serde_json::from_str(&s.permissions).map_err(|_| Error::Internal)?,
        enabled: s.enabled,
        added_ms: s.installed_ms,
    })
}

fn text(choices: &BTreeMap<Group, Choice>) -> Result<String> {
    serde_json::to_string(choices).map_err(|_| Error::Internal)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/marketplace", operation_id = "marketplace_list", tag = "marketplace", params(WorkspacePath, Filter),
    summary = "The catalog, narrowed by kind, category or words. Skills come without their full instructions.",
    responses(
        (status = 200, description = "The listings and the categories of the catalog.", body = Catalog),
        Unauthorized,
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn list(_: Member, Query(f): Query<Filter>) -> Json<Catalog> {
    let words =
        f.q.as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(str::to_lowercase);
    let mut items: Vec<Listing> = data()
        .items
        .iter()
        .filter(|i| f.kind.is_none_or(|k| i.kind == k))
        .filter(|i| f.category.as_deref().is_none_or(|c| i.category == c))
        .filter(|i| {
            words.as_ref().is_none_or(|w| {
                [&i.name, &i.tagline, &i.description]
                    .iter()
                    .any(|t| t.to_lowercase().contains(w))
            })
        })
        .cloned()
        .map(|mut i| {
            if i.kind == Kind::Skill {
                i.instructions.clear();
            }
            i
        })
        .collect();
    match f.sort.as_deref() {
        Some("newest") => items.sort_by(|a, b| b.added_at.cmp(&a.added_at)),
        Some("name") => items.sort_by_key(|i| i.name.to_lowercase()),
        _ => {}
    }
    let mut categories = data().categories.clone();
    for i in &items {
        if !categories.contains(&i.category) {
            categories.push(i.category.clone());
        }
    }
    Json(Catalog { items, categories })
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/marketplace/{item}", operation_id = "marketplace_get", tag = "marketplace", params(ItemPath),
    summary = "One listing, with a skill's full instructions.",
    responses(
        (status = 200, description = "The listing.", body = Listing),
        Unauthorized,
        (status = 404, description = "No such listing, or the workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn get(_: Member, Path((_, item)): Path<(String, String)>) -> Result<Json<Listing>> {
    find(&item).cloned().map(Json).ok_or(Error::NotFound)
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/me/installs", operation_id = "installs_list", tag = "marketplace", params(WorkspacePath),
    summary = "What the person has switched on, in the order they added it.",
    responses(
        (status = 200, description = "The installs.", body = InstalledList),
        Unauthorized,
        (status = 404, description = "The workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn mine(State(app): State<Shared>, m: Member) -> Result<Json<InstalledList>> {
    let items = app.installs.list(&m.ws, &m.caller.subject).await?;
    Ok(Json(InstalledList {
        items: items.into_iter().map(installed).collect::<Result<_>>()?,
    }))
}

#[utoipa::path(
    put, path = "/api/v1/workspaces/{ws}/me/installs/{item}", operation_id = "installs_put", tag = "marketplace", params(ItemPath), request_body(content = NewInstall, description = "Optional."),
    summary = "Switches an item on with the person's choices. A plugin adds what it bundles with the safe starting choices.",
    responses(
        (status = 200, description = "The install.", body = Installed),
        (status = 400, description = "The item needs a connected account first, or the body is not valid.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "No such listing, or the workspace is not one the person belongs to.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn put(
    State(app): State<Shared>,
    m: Member,
    Path((_, item)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Result<Json<Installed>> {
    let listing = find(&item).ok_or(Error::NotFound)?;
    let given: NewInstall = if body.is_empty() {
        NewInstall::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?
    };
    if listing.needs.is_some() {
        return Err(Error::Invalid(format!(
            "{} needs a connected account first, and connecting is not available yet.",
            listing.name
        )));
    }
    let chosen: BTreeMap<Group, Choice> = listing
        .permissions
        .iter()
        .map(|p| {
            (
                p.group,
                given
                    .permissions
                    .get(&p.group)
                    .copied()
                    .unwrap_or(p.default),
            )
        })
        .collect();
    let have: Vec<String> = app
        .installs
        .list(&m.ws, &m.caller.subject)
        .await?
        .into_iter()
        .map(|i| i.item)
        .collect();
    let mut rows = vec![(listing.id.clone(), text(&chosen)?)];
    if listing.kind == Kind::Plugin {
        // What it bundles starts with the safe choices; apps wait for their sign-in, so they are not added here.
        for inner in listing.includes.iter().filter_map(|id| find(id)) {
            if inner.kind != Kind::Connector && !have.contains(&inner.id) {
                rows.push((inner.id.clone(), text(&start(inner))?));
            }
        }
    }
    let rows: Vec<(&str, &str, bool)> = rows
        .iter()
        .map(|(i, p)| (i.as_str(), p.as_str(), true))
        .collect();
    app.installs
        .put(&m.ws, &m.caller.subject, "install.add", &rows)
        .await?;
    one(&app, &m, &item).await
}

#[utoipa::path(
    patch, path = "/api/v1/workspaces/{ws}/me/installs/{item}", operation_id = "installs_change", tag = "marketplace", params(ItemPath), request_body = InstallChange,
    summary = "Switches an added item on or off, or changes what it may do, without adding it again.",
    responses(
        (status = 200, description = "The install now.", body = Installed),
        (status = 400, description = "The body is not valid.", body = Problem, content_type = "application/problem+json"),
        Unauthorized,
        (status = 404, description = "The person has not added that item, or the workspace is not theirs.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn change(
    State(app): State<Shared>,
    m: Member,
    Path((_, item)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Result<Json<Installed>> {
    let req: InstallChange = serde_json::from_slice(&body)
        .map_err(|e| Error::Invalid(format!("the request body is not valid: {e}")))?;
    let mut current = installed(
        app.installs
            .list(&m.ws, &m.caller.subject)
            .await?
            .into_iter()
            .find(|i| i.item == item)
            .ok_or(Error::NotFound)?,
    )?;
    if let Some(enabled) = req.enabled {
        current.enabled = enabled;
    }
    if let Some(new) = req.permissions {
        let allowed: Vec<Group> = find(&item)
            .map(|l| l.permissions.iter().map(|p| p.group).collect())
            .unwrap_or_default();
        current
            .permissions
            .extend(new.into_iter().filter(|(g, _)| allowed.contains(g)));
    }
    app.installs
        .put(
            &m.ws,
            &m.caller.subject,
            "install.change",
            &[(&item, &text(&current.permissions)?, current.enabled)],
        )
        .await?;
    one(&app, &m, &item).await
}

async fn one(app: &Shared, m: &Member, item: &str) -> Result<Json<Installed>> {
    app.installs
        .list(&m.ws, &m.caller.subject)
        .await?
        .into_iter()
        .find(|i| i.item == item)
        .map(installed)
        .transpose()?
        .map(Json)
        .ok_or(Error::NotFound)
}

#[utoipa::path(
    delete, path = "/api/v1/workspaces/{ws}/me/installs/{item}", operation_id = "installs_remove", tag = "marketplace", params(ItemPath),
    summary = "Takes an item away.",
    responses(
        (status = 204, description = "Removed."),
        Unauthorized,
        (status = 404, description = "The person has not added that item, or the workspace is not theirs.", body = Problem, content_type = "application/problem+json")
    )
)]
async fn remove(
    State(app): State<Shared>,
    m: Member,
    Path((_, item)): Path<(String, String)>,
) -> Result<StatusCode> {
    if app.installs.remove(&m.ws, &m.caller.subject, &item).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Error::NotFound)
    }
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new()
        .get("/api/v1/workspaces/{ws}/marketplace", list)
        .get("/api/v1/workspaces/{ws}/marketplace/{item}", get)
        .get("/api/v1/workspaces/{ws}/me/installs", mine)
        .put("/api/v1/workspaces/{ws}/me/installs/{item}", put)
        .patch("/api/v1/workspaces/{ws}/me/installs/{item}", change)
        .delete("/api/v1/workspaces/{ws}/me/installs/{item}", remove)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(
    paths(list, get, mine, put, change, remove),
    components(schemas(Problem))
)]
pub struct Doc;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_catalog_reads_and_never_starts_changes_as_allowed() {
        assert!(data().items.len() > 40);
        for i in &data().items {
            assert!(i.tagline.chars().count() <= 80, "{} tagline", i.id);
            for p in &i.permissions {
                assert!(
                    p.group == Group::Read || p.default != Choice::Allow,
                    "{} {:?}",
                    i.id,
                    p.group
                );
            }
            for inner in &i.includes {
                assert!(find(inner).is_some(), "{} includes {inner}", i.id);
            }
        }
    }

    #[test]
    fn every_tool_shown_is_one_the_engine_has() {
        let mut tools: Vec<_> = data()
            .items
            .iter()
            .filter(|i| i.kind == Kind::Tool)
            .map(|i| i.id.as_str())
            .collect();
        tools.sort_unstable();
        assert_eq!(tools, ["read-page", "web-search"]);
    }
}
