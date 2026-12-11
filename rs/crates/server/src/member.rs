//! A person acting in a workspace: signed in, and a member of it, as the platform says. Anyone else is told the workspace does
//! not exist.

use std::collections::HashMap;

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
            .platform
            .standing(&caller, &ws)
            .await?
            .ok_or(Error::NotFound)?;
        Ok(Self {
            caller,
            ws,
            standing,
        })
    }
}
