//! `GET` and `PUT /me/travel-profile`: docs/contract/travel-profile.md. The caller is always
//! the token's `sub`; there is no user id on the path or in the body.

use axum::{
    body::Body,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use uuid::Uuid;

use super::posts::{json_response, read_object, validation};
use crate::{
    AppState,
    auth::AuthUser,
    posts::model::field_error,
    problem::{Problem, ProblemType},
    travel_profile::{
        model::{TravelProfileView, parse_travel_profile},
        store::StoreError,
    },
};

fn to_problem(err: StoreError) -> Problem {
    match err {
        StoreError::ProfileNotFound => Problem::new(
            ProblemType::ProfileNotFound,
            "This account has no profile yet. Sign out and sign in again.",
        ),
        // Bad client input is never a 500, even when it is the database that noticed.
        StoreError::Rejected => validation(vec![field_error(
            "",
            "contains a value the server cannot store",
        )]),
        StoreError::Unavailable => Problem::new(
            ProblemType::DatabaseUnavailable,
            "The database is not available right now. Try again later.",
        ),
        StoreError::Internal(msg) => {
            tracing::error!(error = %msg, "a travel profile request failed");
            Problem::internal()
        }
    }
}

/// 4.1 `GET /me/travel-profile`
pub async fn read(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    match state.travel_profiles.get(user).await {
        Ok(profile) => json_response(StatusCode::OK, &TravelProfileView::new(&profile)),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.2 `PUT /me/travel-profile`
pub async fn replace(
    State(state): State<AppState>,
    // 1. Sign-in: `AuthUser` is extracted before the body is looked at.
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_replace(state, user, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_replace(
    state: AppState,
    user: Uuid,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2. Content-Type, 3. size, 4. JSON.
    let obj = read_object(&headers, body).await?;
    // 5. The four members.
    let input = parse_travel_profile(&obj).map_err(validation)?;
    // 6. The account has a `profiles` row: the store finds out when it writes.
    let saved = state
        .travel_profiles
        .put(user, input)
        .await
        .map_err(to_problem)?;
    Ok(json_response(
        StatusCode::OK,
        &TravelProfileView::new(&saved),
    ))
}
