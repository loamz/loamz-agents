//! A person acting in a workspace: signed in, and a member of it. Who says so is a contract (`Membership`) with two answers: Loamz
//! Data, or the server's own members table when it runs without Data. Anyone else is told the workspace does not exist.

use std::collections::HashMap;

use async_trait::async_trait;
use axum::{
    extract::{FromRequestParts, Path},
    http::request::Parts,
};

use crate::{
    auth::Caller,
    error::{Error, Result},
    state::Shared,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Admin,
    Member,
    Viewer,
}

impl Standing {
    #[must_use]
    pub fn parse(role: &str) -> Option<Self> {
        match role {
            "admin" => Some(Self::Admin),
            "member" => Some(Self::Member),
            "viewer" => Some(Self::Viewer),
            _ => None,
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Member => "member",
            Self::Viewer => "viewer",
        }
    }

    /// Making and changing agents.
    #[must_use]
    pub fn may_build(self) -> bool {
        matches!(self, Self::Admin | Self::Member)
    }

    /// Reading the audit trail.
    #[must_use]
    pub fn may_audit(self) -> bool {
        self == Self::Admin
    }
}

#[async_trait]
pub trait Membership: Send + Sync {
    /// The person's standing in a workspace, or `None` when they do not belong to it. `token` is their bearer token, for an
    /// implementation that has to ask elsewhere on their behalf.
    async fn standing(
        &self,
        subject: &str,
        token: &str,
        workspace: &str,
    ) -> Result<Option<Standing>>;
}

/// The server's own table.
#[async_trait]
impl Membership for loamz_agents_stores::Directory {
    async fn standing(
        &self,
        subject: &str,
        _token: &str,
        workspace: &str,
    ) -> Result<Option<Standing>> {
        Ok(self
            .role(workspace, subject)
            .await?
            .as_deref()
            .and_then(Standing::parse))
    }
}

pub struct Member {
    pub caller: Caller,
    pub ws: String,
    pub standing: Standing,
}

impl FromRequestParts<Shared> for Member {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &Shared) -> Result<Self> {
        let caller = Caller::from_request_parts(parts, app).await?;
        let Path(params) = Path::<HashMap<String, String>>::from_request_parts(parts, app)
            .await
            .map_err(|_| Error::NotFound)?;
        let ws = params
            .get("ws")
            .cloned()
            .filter(|w| !w.is_empty() && w.len() <= 128)
            .ok_or(Error::NotFound)?;
        let standing = app
            .membership
            .standing(&caller.subject, &caller.token, &ws)
            .await?
            .ok_or(Error::NotFound)?;
        Ok(Self {
            caller,
            ws,
            standing,
        })
    }
}
