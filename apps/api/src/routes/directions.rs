//! `GET /directions`, docs/contract/directions.md section 4.1. Checks run in its order:
//! method (the route's fallback), sign-in, `places`, the places exist, cache or OSRM.

use axum::{
    extract::{RawQuery, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

use super::posts::{json_response, validation};
use crate::{
    AppState,
    auth::AuthUser,
    directions::{DirectionsFailure, parse_places},
    problem::{Problem, ProblemType},
};

/// The longest raw `places` value read. Twelve ids with encoded commas are under 100 bytes;
/// anything far longer is refused before it is decoded. Only `places` is measured: other
/// parameters are ignored, however long (contract section 4.1).
const MAX_PLACES_BYTES: usize = 2048;

fn to_problem(failure: DirectionsFailure) -> Problem {
    match failure {
        DirectionsFailure::PlaceNotFound(id) => Problem::new(
            ProblemType::PlaceNotFound,
            format!("No place with id {id}."),
        ),
        DirectionsFailure::DatabaseUnavailable => Problem::new(
            ProblemType::DatabaseUnavailable,
            "The database is not available right now. Try again later.",
        ),
        DirectionsFailure::Unavailable(why) => {
            tracing::warn!(error = %why, "no route to serve");
            Problem::new(
                ProblemType::DirectionsUnavailable,
                "The road route cannot be fetched right now. Try again later.",
            )
        }
        DirectionsFailure::Internal(msg) => {
            tracing::error!(error = %msg, "a directions request failed");
            Problem::internal()
        }
    }
}

fn invalid_places(detail: &str) -> Problem {
    validation(vec![json!({ "pointer": "/places", "detail": detail })])
}

/// `%XX` and `+` of a query string, decoded; `None` for a bad escape or bytes that are not
/// UTF-8.
fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'%' => {
                let hex = bytes.get(i + 1..i + 3)?;
                // `from_str_radix` alone would take a sign: `%+5` must fail, not decode to 0x05.
                if !hex.iter().all(u8::is_ascii_hexdigit) {
                    return None;
                }
                let text = std::str::from_utf8(hex).ok()?;
                out.push(u8::from_str_radix(text, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            _ => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// The first `places` of the query string, decoded. Other parameters are ignored
/// (contract section 4.1).
fn places_param(query: Option<&str>) -> Result<String, Problem> {
    let missing = || invalid_places("Give the place ids in `places`.");
    let query = query.ok_or_else(missing)?;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(key).as_deref() == Some("places") {
            if value.len() > MAX_PLACES_BYTES {
                return Err(invalid_places("`places` is too long."));
            }
            return percent_decode(value)
                .ok_or_else(|| invalid_places("`places` is not valid percent-encoded text."));
        }
    }
    Err(missing())
}

/// 4.1 `GET /directions?places=<id>,<id>,...`
pub async fn directions(
    State(state): State<AppState>,
    // 1. Sign-in: `AuthUser` is extracted before the query is looked at.
    AuthUser(_): AuthUser,
    RawQuery(query): RawQuery,
) -> Response {
    handle(state, query)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle(state: AppState, query: Option<String>) -> Result<Response, Problem> {
    // 2. `places` is there and follows the rules.
    let value = places_param(query.as_deref())?;
    let ids = parse_places(&value).map_err(invalid_places)?;
    // 3. Every id is a place, then 4. the cache or OSRM.
    let view = state.directions.get(&ids).await.map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &view))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commas_may_be_encoded_and_the_first_places_wins() {
        let value = |q: &str| places_param(Some(q)).ok();
        assert_eq!(value("places=p001%2Cp004").as_deref(), Some("p001,p004"));
        assert_eq!(
            value("x=1&places=p001,p004&places=p009,p010").as_deref(),
            Some("p001,p004")
        );
        assert_eq!(value("pl%61ces=p001,p002").as_deref(), Some("p001,p002"));
        assert!(value("places=p001%2").is_none());
        assert!(value("place=p001,p002").is_none());
    }

    #[test]
    fn only_the_length_of_places_counts_and_escapes_are_hex_only() {
        let long_other = format!("x={}&places=p001,p004", "a".repeat(5000));
        assert_eq!(
            places_param(Some(&long_other)).ok().as_deref(),
            Some("p001,p004")
        );
        let long_places = format!("places={}", "p".repeat(MAX_PLACES_BYTES + 1));
        assert!(places_param(Some(&long_places)).is_err());
        assert!(percent_decode("%+5").is_none());
        assert!(percent_decode("%-1").is_none());
        assert_eq!(percent_decode("%2c").as_deref(), Some(","));
    }
}
