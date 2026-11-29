//! A person acting in a workspace: signed in, and a member of it as Data says. Anyone else is told the workspace does not exist.

use std::collections::HashMap;

use axum::{
    extract::{FromRequestParts, Path},
    http::request::Parts,
};

use crate::{auth::Caller, data::Standing, error::Error, state::Shared};

pub struct Member {
    pub caller: Caller,
    pub ws: String,
    pub standing: Standing,
}

impl FromRequestParts<Shared> for Member {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &Shared) -> Result<Self, Error> {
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
            .data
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
