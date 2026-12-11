//! The place notebook: docs/contract/notebook.md. Checks run in the order of its section 4:
//! sign-in, place id, Content-Type, size, JSON, fields, check-in, write.

use axum::{
    body::Body,
    extract::{Path, State, rejection::PathRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use uuid::Uuid;

use super::posts::{json_response, read_object, validation};
use crate::{
    AppState,
    agent::store::StoreError as PlaceStoreError,
    auth::{AuthUser, MaybeUser},
    notebook::{
        model::{
            NotebookView, PlaceReviewsView, ReviewView, VisitView, is_place_id, parse_review,
            parse_visit,
        },
        store::StoreError,
    },
    problem::{Problem, ProblemType},
};

type PlacePath = Result<Path<String>, PathRejection>;

fn unavailable() -> Problem {
    Problem::new(
        ProblemType::DatabaseUnavailable,
        "The database is not available right now. Try again later.",
    )
}

fn to_problem(err: StoreError) -> Problem {
    match err {
        StoreError::CheckinRequired => Problem::new(
            ProblemType::CheckinRequired,
            "Check in at this place before reviewing it.",
        ),
        StoreError::ProfileNotFound => Problem::new(
            ProblemType::ProfileNotFound,
            "This account has no profile yet. Sign out and sign in again.",
        ),
        StoreError::Unavailable => unavailable(),
        StoreError::Internal(msg) => {
            tracing::error!(error = %msg, "a notebook request failed");
            Problem::internal()
        }
    }
}

/// 2. `p` and three digits, and a place with that id exists in `state.places`.
async fn place_id(state: &AppState, path: PlacePath) -> Result<String, Problem> {
    let not_found = || Problem::new(ProblemType::PlaceNotFound, "No place with this id.");
    let id = path
        .ok()
        .map(|Path(id)| id)
        .filter(|id| is_place_id(id))
        .ok_or_else(not_found)?;
    let found = state
        .places
        .places(std::slice::from_ref(&id))
        .await
        .map_err(|e| match e {
            PlaceStoreError::Unavailable => unavailable(),
            PlaceStoreError::Internal(msg) => {
                tracing::error!(error = %msg, "reading a place for the notebook failed");
                Problem::internal()
            }
        })?;
    if found.iter().any(|p| p.id == id) {
        Ok(id)
    } else {
        Err(not_found())
    }
}

/// 4.1 `GET /me/notebook`
pub async fn read(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    match state.notebook.notebook(user).await {
        Ok(notebook) => json_response(StatusCode::OK, &NotebookView::new(&notebook)),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.2 `PUT /me/saved-places/{placeId}`
pub async fn save(
    State(state): State<AppState>,
    // 1. Sign-in: `AuthUser` is extracted before the path is looked at.
    AuthUser(user): AuthUser,
    path: PlacePath,
) -> Response {
    handle_saved(state, user, path, true)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

/// 4.2 `DELETE /me/saved-places/{placeId}`
pub async fn unsave(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: PlacePath,
) -> Response {
    handle_saved(state, user, path, false)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_saved(
    state: AppState,
    user: Uuid,
    path: PlacePath,
    saved: bool,
) -> Result<Response, Problem> {
    // 2. The place.
    let place = place_id(&state, path).await?;
    // 8. Write.
    if saved {
        state.notebook.save(user, place).await
    } else {
        state.notebook.unsave(user, place).await
    }
    .map_err(to_problem)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// 4.3 `PUT /me/visits/{placeId}`
pub async fn check_in(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: PlacePath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_check_in(state, user, path, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_check_in(
    state: AppState,
    user: Uuid,
    path: PlacePath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2. The place.
    let place = place_id(&state, path).await?;
    // 3. Content-Type, 4. size, 5. JSON: the body is required, `{}` is enough.
    let obj = read_object(&headers, body).await?;
    // 6. The fields.
    let note = parse_visit(&obj).map_err(validation)?;
    // 8. Write; the store finds out whether the account has a `profiles` row.
    let visit = state
        .notebook
        .check_in(user, place, note)
        .await
        .map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &VisitView::new(&visit)))
}

/// 4.4 `PUT /me/visits/{placeId}/review`
pub async fn review(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: PlacePath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_review(state, user, path, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_review(
    state: AppState,
    user: Uuid,
    path: PlacePath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2. The place.
    let place = place_id(&state, path).await?;
    // 3. Content-Type, 4. size, 5. JSON.
    let obj = read_object(&headers, body).await?;
    // 6. The fields.
    let input = parse_review(&obj).map_err(validation)?;
    // 7. Checked in, and 8. write, in the store's one transaction.
    let review = state
        .notebook
        .review(user, place, input)
        .await
        .map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &ReviewView::new(&review)))
}

/// 4.5 `GET /places/{placeId}/reviews`
pub async fn place_reviews(
    State(state): State<AppState>,
    MaybeUser(viewer): MaybeUser,
    path: PlacePath,
) -> Response {
    handle_place_reviews(state, viewer, path)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_place_reviews(
    state: AppState,
    viewer: Option<Uuid>,
    path: PlacePath,
) -> Result<Response, Problem> {
    // 2. The place.
    let place = place_id(&state, path).await?;
    let reviews = state
        .notebook
        .place_reviews(viewer, place)
        .await
        .map_err(to_problem)?;
    Ok(json_response(
        StatusCode::OK,
        &PlaceReviewsView::new(&reviews),
    ))
}
