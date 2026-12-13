//! Who may come in: the app's server, with a key of this deployment, for one of its customers. A person's sign-in does not open this
//! door, and a key opens no other.

use axum::http::HeaderMap;
use loamz_agents_stores::{Deployment, customer};

use crate::{
    error::{Error, Result},
    state::Shared,
};

/// The header in which the app's server names its customer.
pub(super) const CUSTOMER_HEADER: &str = "loamz-user";
const MAX_USER_BYTES: usize = 128;

/// A deployment's customer, let in by a key of that deployment.
pub(super) struct Customer {
    pub deployment: Deployment,
    /// The key it came with: a stream opened with it ends when it is revoked.
    pub key: String,
    pub user: String,
    /// The owner of the customer's conversations.
    pub owner: String,
}

impl Customer {
    pub fn workspace(&self) -> &str {
        &self.deployment.workspace
    }
}

/// Lets the request in, or says why not: 404 no such deployment, 401 no key of it, 403 switched off, 400 no customer named.
pub(super) async fn admit(app: &Shared, id: &str, headers: &HeaderMap) -> Result<Customer> {
    if app.deployments.find(id).await?.is_none() {
        return Err(Error::NotFound);
    }
    let key = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(Error::Unauthorized)?;
    let (deployment, key) = app
        .deployments
        .by_key(key)
        .await?
        .ok_or(Error::Unauthorized)?;
    if deployment.id != id {
        return Err(Error::Unauthorized);
    }
    if !deployment.on || deployment.access.is_none() {
        return Err(Error::Forbidden("this deployment is switched off".into()));
    }
    let user = headers
        .get(CUSTOMER_HEADER)
        .and_then(|v| v.to_str().ok())
        .filter(|user| {
            !user.is_empty() && user.len() <= MAX_USER_BYTES && !user.chars().any(char::is_control)
        })
        .ok_or_else(|| {
            Error::Invalid(format!(
                "name the customer in Loamz-User, 1 to {MAX_USER_BYTES} bytes"
            ))
        })?
        .to_owned();
    Ok(Customer {
        owner: customer(&deployment.id, &user),
        deployment,
        key,
        user,
    })
}
