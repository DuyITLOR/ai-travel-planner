//! `GET /plans/{planId}` and the retired `POST /plans/{planId}/save` —
//! docs/contract/save-plan.md. The save is retired as of PA#3 (section 0): saving into a group is
//! `POST /itineraries` with a `tripId` (docs/contract/itineraries.md section 3.2).

use axum::{
    extract::{Path, State, rejection::PathRejection},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    AppState,
    auth::AuthUser,
    plans::store::ReadFailure,
    problem::{Problem, ProblemType},
};

/// `POST /plans/{planId}/save`, retired (contract section 0). `AuthUser` is the only extractor,
/// so step 1 (the token) still runs first and an anonymous caller gets `401`; after it every
/// request is `410 endpoint-retired`, whatever its headers, body or plan id. Nothing is read,
/// stored or replayed.
pub async fn save_plan(AuthUser(_): AuthUser) -> Response {
    // 2. Retired
    Problem::new(
        ProblemType::EndpointRetired,
        "POST /plans/{planId}/save is retired; save with POST /itineraries and a tripId \
         (docs/contract/itineraries.md section 3.2).",
    )
    .into_response()
}

/// Any method other than POST on the save path (contract section 0, step 0).
pub async fn method_not_allowed() -> Response {
    not_allowed("This path only accepts POST.", "POST")
}

/// Any method other than GET (or HEAD) on the plan path (contract section 4.8).
pub async fn read_method_not_allowed() -> Response {
    not_allowed("This path only accepts GET.", "GET, HEAD")
}

fn not_allowed(detail: &'static str, allow: &'static str) -> Response {
    let mut res = Problem::new(ProblemType::MethodNotAllowed, detail).into_response();
    res.headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static(allow));
    res
}

/// `GET /plans/{planId}`: the plan's current content (contract section 4.8).
pub async fn get_plan(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    // A segment axum cannot decode (e.g. `%FF`) is a plan that does not exist (step 2).
    let raw_id = path.map(|Path(id)| id).unwrap_or_default();
    let Some(plan_id) = parse_plan_id(&raw_id) else {
        return not_found().into_response();
    };
    match state.plans.read(user, plan_id) {
        Ok(body) => json_response(body),
        Err(ReadFailure::NotFound) => not_found().into_response(),
        Err(ReadFailure::NotOwner) => Problem::new(
            ProblemType::NotPlanOwner,
            "This plan is a draft; only the member who created it can see it before it is saved.",
        )
        .into_response(),
        Err(ReadFailure::Internal(msg)) => {
            tracing::error!(error = %msg, "reading a plan failed");
            Problem::internal().into_response()
        }
    }
}

/// Only the hyphenated 36-character form; `Uuid::parse_str` also takes braces, `urn:uuid:`
/// and the simple form, which the contract does not allow.
fn parse_plan_id(raw: &str) -> Option<Uuid> {
    Some(raw)
        .filter(|id| id.len() == 36)
        .and_then(|id| Uuid::parse_str(id).ok())
}

fn not_found() -> Problem {
    Problem::new(
        ProblemType::PlanNotFound,
        "No plan with this id in a trip you belong to.",
    )
}

fn json_response(body: Value) -> Response {
    (
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}
