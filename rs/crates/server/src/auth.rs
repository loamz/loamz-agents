//! Who is calling: a token of the configured `OpenID` provider (Keycloak, or any that signs RS256 access tokens for our audience),
//! checked against its published keys. Exactly RS256 (never the algorithm a token asks for, which is how
//! forged tokens get accepted), the issuer and this service's audience, and an expiry.

use std::{
    collections::HashMap,
    sync::RwLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{extract::FromRequestParts, http::request::Parts};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use loamz_agents_integration::ActingAs;
use serde::Deserialize;

use crate::{error::Error, state::Shared};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    pub subject: String,
    pub name: String,
    /// Their address, in small letters, when the provider says it verified it; otherwise empty.
    pub email: String,
    /// The bearer token itself, with which a connection can act for the person.
    pub token: String,
    /// When the token is over.
    pub expires: SystemTime,
}

impl From<&Caller> for ActingAs {
    fn from(caller: &Caller) -> Self {
        Self::Person {
            sign_in: caller.token.clone(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum AuthError {
    Invalid,
    UnknownKey,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    exp: u64,
    name: Option<String>,
    preferred_username: Option<String>,
    email: Option<String>,
    #[serde(default)]
    email_verified: serde_json::Value, // Some providers write it as text
}

/// An email address in the form it is kept and compared in.
pub(crate) fn as_address(email: &str) -> String {
    email.trim().to_lowercase()
}

#[derive(Deserialize)]
struct RawSet {
    keys: Vec<RawKey>,
}

#[derive(Deserialize)]
struct RawKey {
    kid: Option<String>,
    kty: String,
    #[serde(rename = "use")]
    usage: Option<String>,
    n: Option<String>,
    e: Option<String>,
}

#[derive(Deserialize)]
struct Discovery {
    jwks_uri: String,
}

/// Why the realm's keys could not be fetched.
#[derive(Debug, thiserror::Error)]
pub enum KeysError {
    #[error("{0}")]
    Unreachable(#[from] reqwest::Error),
    #[error("the realm's keys are not readable")]
    Unreadable,
}

pub struct Verifier {
    issuer: String,
    /// Where this server fetches the provider's discovery document from: the issuer's address unless it reaches it another way.
    discovery: String,
    audience: String,
    http: reqwest::Client,
    keys: RwLock<HashMap<String, (String, String)>>,
}

impl Verifier {
    #[must_use]
    pub fn new(issuer: &str, audience: &str) -> Self {
        Self {
            // Compared with a token's `iss` exactly as given: some providers end theirs with a slash.
            issuer: issuer.to_owned(),
            discovery: issuer.to_owned(),
            audience: audience.to_owned(),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap_or_default(),
            keys: RwLock::new(HashMap::new()),
        }
    }

    /// Fetches the keys from `base` instead: a provider that people reach at one address and this server at another (an internal
    /// network). Tokens are still checked against the issuer as people see it.
    #[must_use]
    pub fn discovering_at(mut self, base: &str) -> Self {
        base.clone_into(&mut self.discovery);
        self
    }

    /// Takes the realm's signing keys from a JWKS document.
    pub fn set_keys(&self, json: &str) -> Result<(), AuthError> {
        let set: RawSet = serde_json::from_str(json).map_err(|_| AuthError::Invalid)?;
        let mut keys = HashMap::new();
        for k in set.keys {
            if k.kty == "RSA"
                && k.usage.as_deref().is_none_or(|u| u == "sig")
                && let (Some(kid), Some(n), Some(e)) = (k.kid, k.n, k.e)
            {
                keys.insert(kid, (n, e));
            }
        }
        *self.keys.write().map_err(|_| AuthError::Invalid)? = keys;
        Ok(())
    }

    /// Fetches the realm's keys (its discovery document names where).
    pub async fn refresh(&self) -> Result<(), KeysError> {
        let found: Discovery = self
            .http
            .get(format!(
                "{}/.well-known/openid-configuration",
                self.discovery.trim_end_matches('/')
            ))
            .send()
            .await?
            .json()
            .await?;
        let text = self.http.get(found.jwks_uri).send().await?.text().await?;
        self.set_keys(&text).map_err(|_| KeysError::Unreadable)
    }

    fn key(&self, kid: &str) -> Option<DecodingKey> {
        let keys = self.keys.read().ok()?;
        let (n, e) = keys.get(kid)?;
        DecodingKey::from_rsa_components(n, e).ok()
    }

    /// The caller a token names, or why it is refused.
    pub fn verify(&self, token: &str) -> Result<Caller, AuthError> {
        let header = decode_header(token).map_err(|_| AuthError::Invalid)?;
        if header.alg != Algorithm::RS256 {
            return Err(AuthError::Invalid);
        }
        let key = self
            .key(&header.kid.ok_or(AuthError::Invalid)?)
            .ok_or(AuthError::UnknownKey)?;
        let mut rules = Validation::new(Algorithm::RS256);
        rules.set_issuer(&[&self.issuer]);
        rules.set_audience(&[&self.audience]);
        rules.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        let c = decode::<Claims>(token, &key, &rules)
            .map_err(|_| AuthError::Invalid)?
            .claims;
        // The customers of deployments are named so; no person signs in under such a name.
        if c.sub.is_empty()
            || c.sub.len() > 128
            || c.sub.starts_with(loamz_agents_stores::OWNER_PREFIX)
        {
            return Err(AuthError::Invalid);
        }
        Ok(Caller {
            name: c.name.or(c.preferred_username).unwrap_or_default(),
            email: c
                .email
                .filter(|_| c.email_verified == true || c.email_verified == "true")
                .map(|email| as_address(&email))
                .unwrap_or_default(),
            subject: c.sub,
            token: token.to_owned(),
            expires: UNIX_EPOCH + Duration::from_secs(c.exp),
        })
    }
}

impl FromRequestParts<Shared> for Caller {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &Shared) -> Result<Self, Error> {
        let token = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(Error::Unauthorized)?;
        match app.verifier.verify(token) {
            Ok(caller) => Ok(caller),
            Err(AuthError::UnknownKey) => {
                // A key may have been rotated: look again, once, then decide.
                if app.verifier.refresh().await.is_ok() {
                    app.verifier.verify(token).map_err(|_| Error::Unauthorized)
                } else {
                    Err(Error::Unauthorized)
                }
            }
            Err(AuthError::Invalid) => Err(Error::Unauthorized),
        }
    }
}
