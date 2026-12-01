//! Bearer token check for Supabase Auth access tokens. The caller's id is the token's `sub`.
//!
//! Two kinds of token are accepted:
//! - asymmetric (ES256 / RS256), checked against the project's public keys
//!   (`<SUPABASE_URL>/auth/v1/.well-known/jwks.json`, fetched on demand and cached);
//! - HS256, signed with the legacy JWT secret (`SUPABASE_JWT_SECRET`), for projects that
//!   still use it.

use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

use axum::{extract::FromRequestParts, http::request::Parts};
use jsonwebtoken::{
    Algorithm, DecodingKey, Validation, decode, decode_header,
    jwk::{JwkSet, KeyAlgorithm},
};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    AppState,
    problem::{Problem, ProblemType},
};

/// Audience Supabase puts in tokens of signed-in users.
pub const AUDIENCE: &str = "authenticated";

/// A token signed by a key we do not know triggers at most one JWKS fetch per this interval,
/// so a flood of forged tokens cannot turn into a flood of requests to Supabase.
const REFRESH_EVERY: Duration = Duration::from_secs(30);
const FETCH_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct JwtVerifier {
    secret: Option<DecodingKey>,
    jwks: Option<Arc<Jwks>>,
}

#[derive(Debug, Deserialize)]
struct Claims {
    sub: String,
}

/// Public keys by `kid`, plus where to fetch them again when a new `kid` shows up.
struct Jwks {
    url: Option<String>,
    keys: RwLock<HashMap<String, (DecodingKey, Algorithm)>>,
    last_fetch: tokio::sync::Mutex<Option<Instant>>,
}

impl JwtVerifier {
    /// HS256 only. `None` or an empty secret: such tokens are rejected (the api still starts).
    pub fn new(secret: Option<&str>) -> Self {
        let secret = secret
            .filter(|s| !s.is_empty())
            .and_then(|s| DecodingKey::from_secret(s.as_bytes()).ok());
        Self { secret, jwks: None }
    }

    /// Fixed public keys, never fetched again. Tests use this.
    pub fn with_jwks(mut self, set: &JwkSet) -> Self {
        self.jwks = Some(Arc::new(Jwks::new(None, keys_of(set))));
        self
    }

    /// Public keys fetched from `url` the first time a token needs them.
    pub fn with_jwks_url(mut self, url: String) -> Self {
        self.jwks = Some(Arc::new(Jwks::new(Some(url), HashMap::new())));
        self
    }

    /// `SUPABASE_URL` (public keys) and/or `SUPABASE_JWT_SECRET` (legacy HS256).
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        let mut verifier = Self::new(var("SUPABASE_JWT_SECRET").as_deref());
        match var("SUPABASE_URL") {
            Some(url) => {
                let url = format!(
                    "{}/auth/v1/.well-known/jwks.json",
                    url.trim().trim_end_matches('/')
                );
                verifier = verifier.with_jwks_url(url);
            }
            None if verifier.secret.is_none() => tracing::warn!(
                "neither SUPABASE_URL nor SUPABASE_JWT_SECRET is set: every authenticated request gets 401"
            ),
            None => {}
        }
        verifier
    }

    pub async fn verify(&self, token: &str) -> Option<Uuid> {
        let header = decode_header(token).ok()?;
        let key = match header.alg {
            Algorithm::HS256 => self.secret.clone()?,
            Algorithm::ES256 | Algorithm::RS256 => {
                let (key, alg) = self.jwks.as_ref()?.key(header.kid.as_deref()?).await?;
                // The key decides the algorithm, never the token alone.
                if alg != header.alg {
                    return None;
                }
                key
            }
            _ => return None,
        };
        let mut validation = Validation::new(header.alg);
        validation.set_audience(&[AUDIENCE]);
        validation.set_required_spec_claims(&["exp", "sub", "aud"]);
        validation.leeway = 0;
        let data = decode::<Claims>(token, &key, &validation).ok()?;
        Uuid::parse_str(&data.claims.sub).ok()
    }
}

impl Jwks {
    fn new(url: Option<String>, keys: HashMap<String, (DecodingKey, Algorithm)>) -> Self {
        Self {
            url,
            keys: RwLock::new(keys),
            last_fetch: tokio::sync::Mutex::new(None),
        }
    }

    fn cached(&self, kid: &str) -> Option<(DecodingKey, Algorithm)> {
        self.keys.read().ok()?.get(kid).cloned()
    }

    async fn key(&self, kid: &str) -> Option<(DecodingKey, Algorithm)> {
        if let Some(found) = self.cached(kid) {
            return Some(found);
        }
        let url = self.url.as_deref()?;
        {
            // One fetch at a time; whoever waited re-reads the cache first.
            let mut last = self.last_fetch.lock().await;
            if let Some(found) = self.cached(kid) {
                return Some(found);
            }
            if last.is_some_and(|t| t.elapsed() < REFRESH_EVERY) {
                return None;
            }
            *last = Some(Instant::now());
            match fetch(url).await {
                Ok(set) => {
                    if let Ok(mut keys) = self.keys.write() {
                        *keys = keys_of(&set);
                    }
                }
                Err(err) => tracing::error!(%err, "fetching the Supabase JWKS failed"),
            }
        }
        self.cached(kid)
    }
}

async fn fetch(url: &str) -> anyhow::Result<JwkSet> {
    // reqwest is built without a bundled crypto provider: use ring, like sqlx. Installing
    // twice is harmless (the second call returns Err), so no need to remember it.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let res = reqwest::Client::builder()
        .timeout(FETCH_TIMEOUT)
        .build()?
        .get(url)
        .send()
        .await?
        .error_for_status()?;
    Ok(serde_json::from_slice(&res.bytes().await?)?)
}

/// Signing keys we can use: ES256 and RS256 with a `kid`. Anything else is skipped.
fn keys_of(set: &JwkSet) -> HashMap<String, (DecodingKey, Algorithm)> {
    set.keys
        .iter()
        .filter_map(|jwk| {
            let kid = jwk.common.key_id.clone()?;
            let alg = match jwk.common.key_algorithm? {
                KeyAlgorithm::ES256 => Algorithm::ES256,
                KeyAlgorithm::RS256 => Algorithm::RS256,
                _ => return None,
            };
            Some((kid, (DecodingKey::from_jwk(jwk).ok()?, alg)))
        })
        .collect()
}

fn bearer(parts: &Parts) -> Result<Option<&str>, Problem> {
    let Some(value) = parts.headers.get(axum::http::header::AUTHORIZATION) else {
        return Ok(None);
    };
    value
        .to_str()
        .ok()
        // The scheme name is case-insensitive (RFC 9110, section 11.1).
        .and_then(|v| v.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token.trim())
        .filter(|t| !t.is_empty())
        .map(Some)
        .ok_or_else(missing)
}

fn missing() -> Problem {
    Problem::new(
        ProblemType::Unauthenticated,
        "Send a Supabase access token as `Authorization: Bearer <token>`.",
    )
}

async fn check(state: &AppState, token: &str) -> Result<Uuid, Problem> {
    state.auth.verify(token).await.ok_or_else(|| {
        Problem::new(
            ProblemType::Unauthenticated,
            "The access token is invalid or expired. Sign in again.",
        )
    })
}

/// The signed-in caller. Extracting it answers `401 unauthenticated` on any failure.
#[derive(Debug, Clone, Copy)]
pub struct AuthUser(pub Uuid);

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Problem> {
        let token = bearer(parts)?.ok_or_else(missing)?;
        check(state, token).await.map(AuthUser)
    }
}

/// A caller who may be a guest: no `Authorization` header is `None`, but a header with a bad
/// token is still `401` (a client that sent a token expects to be treated as signed in).
#[derive(Debug, Clone, Copy)]
pub struct MaybeUser(pub Option<Uuid>);

impl FromRequestParts<AppState> for MaybeUser {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Problem> {
        match bearer(parts)? {
            None => Ok(MaybeUser(None)),
            Some(token) => check(state, token).await.map(|u| MaybeUser(Some(u))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_unreachable_jwks_url_rejects_the_token_without_panicking() {
        // Port 9 on loopback refuses the connection: no request leaves the machine.
        let verifier = JwtVerifier::new(None).with_jwks_url("http://127.0.0.1:9/jwks.json".into());
        // Header {"alg":"ES256","kid":"nope"}, so the verifier must try to fetch the keys.
        let token = "eyJhbGciOiJFUzI1NiIsImtpZCI6Im5vcGUifQ.e30.c2ln";
        assert_eq!(verifier.verify(token).await, None);
        // A second unknown key within REFRESH_EVERY does not fetch again.
        assert_eq!(verifier.verify(token).await, None);
    }
}
