//! `/trips`: docs/contract/trips.md. The caller is always the token's `sub`; a `{userId}` on
//! the path or a `userId` in the body only names whose cap it is, who goes or who takes over,
//! and never grants anything.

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
    auth::AuthUser,
    posts::model::field_error,
    problem::{Problem, ProblemType},
    trips::{
        model::{
            Trip, TripListView, TripView, parse_cap, parse_join_token, parse_new_trip, parse_owner,
            parse_patch,
        },
        store::StoreError,
    },
};

fn to_problem(err: StoreError) -> Problem {
    match err {
        // A stranger and a missing trip get the same body (contract section 2).
        StoreError::TripNotFound => Problem::new(
            ProblemType::TripNotFound,
            "No trip with this id among your trips.",
        ),
        StoreError::NotOwner => Problem::new(
            ProblemType::NotTripOwner,
            "Only the person who created the trip can do this.",
        ),
        StoreError::NotOwnCap => {
            Problem::new(ProblemType::NotOwnCap, "You can only set your own cap.")
        }
        StoreError::ProfileNotFound => Problem::new(
            ProblemType::ProfileNotFound,
            "This account has no profile yet. Sign out and sign in again.",
        ),
        StoreError::InviteNotFound => Problem::new(
            ProblemType::InviteNotFound,
            "This invite link is not valid. Ask for a new one.",
        ),
        StoreError::InviteExpired => Problem::new(
            ProblemType::InviteExpired,
            "This invite link has expired. Ask for a new one.",
        ),
        StoreError::TripFull => {
            Problem::new(ProblemType::TripFull, "This trip already has 8 members.")
        }
        StoreError::MemberNotFound => Problem::new(
            ProblemType::MemberNotFound,
            "This person is not a member of the trip.",
        ),
        StoreError::OwnerCannotLeave => Problem::new(
            ProblemType::OwnerCannotLeave,
            "Hand the trip over to another member, or delete it, before leaving.",
        ),
        StoreError::Unavailable => Problem::new(
            ProblemType::DatabaseUnavailable,
            "The database is not available right now. Try again later.",
        ),
        StoreError::Internal(msg) => {
            tracing::error!(error = %msg, "a trips request failed");
            Problem::internal()
        }
    }
}

/// The hyphenated 36-character form only; anything else is `validation` with pointer `""`.
fn parse_uuid(raw: &str) -> Result<Uuid, Problem> {
    Some(raw)
        .filter(|id| id.len() == 36)
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(|| validation(vec![field_error("", "the path id is not a UUID")]))
}

fn one_id(path: Result<Path<String>, PathRejection>) -> Result<Uuid, Problem> {
    let Ok(Path(raw)) = path else {
        return Err(validation(vec![field_error(
            "",
            "the path id is not a UUID",
        )]));
    };
    parse_uuid(&raw)
}

/// `{tripId}` and `{userId}`, both hyphenated UUIDs.
fn two_ids(path: Result<Path<(String, String)>, PathRejection>) -> Result<(Uuid, Uuid), Problem> {
    let Ok(Path((trip_raw, user_raw))) = path else {
        return Err(validation(vec![field_error(
            "",
            "the path ids are not UUIDs",
        )]));
    };
    Ok((parse_uuid(&trip_raw)?, parse_uuid(&user_raw)?))
}

fn view(trip: &Trip, user: Uuid, status: StatusCode) -> Response {
    json_response(status, &TripView::new(trip, user))
}

fn respond(result: Result<Response, Problem>) -> Response {
    result.unwrap_or_else(IntoResponse::into_response)
}

/// 4.1 `POST /trips`
pub async fn create(
    State(state): State<AppState>,
    // 1. Sign-in: `AuthUser` is extracted before the body is looked at.
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    respond(
        async {
            // 2. Content-Type, 3. size, 4. JSON.
            let obj = read_object(&headers, body).await?;
            // 5. Fields.
            let input = parse_new_trip(&obj).map_err(validation)?;
            // 6. Profile: the store finds out when it inserts.
            let trip = state.trips.create(user, input).await.map_err(to_problem)?;
            Ok(view(&trip, user, StatusCode::CREATED))
        }
        .await,
    )
}

/// 4.2 `GET /trips`
pub async fn list(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    match state.trips.list(user).await {
        Ok(trips) => json_response(StatusCode::OK, &TripListView::new(&trips, user)),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.3 `GET /trips/{tripId}`
pub async fn read(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    respond(
        async {
            // 2. Trip id, 3. membership.
            let trip_id = one_id(path)?;
            let trip = state.trips.get(user, trip_id).await.map_err(to_problem)?;
            Ok(view(&trip, user, StatusCode::OK))
        }
        .await,
    )
}

/// 4.4 `PATCH /trips/{tripId}`
pub async fn update(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<String>, PathRejection>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    respond(
        async {
            // 2. Trip id.
            let trip_id = one_id(path)?;
            // 3. Content-Type, 4. size, 5. JSON, 6. fields.
            let obj = read_object(&headers, body).await?;
            let patch = parse_patch(&obj).map_err(validation)?;
            // 7. Membership, 8. owner: in the store, in that order.
            let trip = state
                .trips
                .update(user, trip_id, patch)
                .await
                .map_err(to_problem)?;
            Ok(view(&trip, user, StatusCode::OK))
        }
        .await,
    )
}

/// 4.5 `PUT /trips/{tripId}/members/{userId}/cap`
pub async fn set_cap(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    respond(
        async {
            // 2. Trip id and user id.
            let (trip_id, target) = two_ids(path)?;
            // 3. Content-Type, 4. size, 5. JSON, 6. fields.
            let obj = read_object(&headers, body).await?;
            let cap = parse_cap(&obj).map_err(validation)?;
            // 7. Membership, 8. own cap: in the store, in that order.
            let trip = state
                .trips
                .set_cap(user, trip_id, target, cap)
                .await
                .map_err(to_problem)?;
            Ok(view(&trip, user, StatusCode::OK))
        }
        .await,
    )
}

/// 4.6 `POST /trips/{tripId}/invite`. A body, if any, is ignored.
pub async fn new_invite(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    respond(
        async {
            // 2. Trip id, 3. membership, 4. owner.
            let trip_id = one_id(path)?;
            let trip = state
                .trips
                .new_invite(user, trip_id)
                .await
                .map_err(to_problem)?;
            Ok(view(&trip, user, StatusCode::OK))
        }
        .await,
    )
}

/// 4.7 `POST /trips/join`
pub async fn join(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    respond(
        async {
            // 2. Content-Type, 3. size, 4. JSON, 5. fields.
            let obj = read_object(&headers, body).await?;
            let token = parse_join_token(&obj).map_err(validation)?;
            // 6-10. Profile, token, expiry, already in, room: in the store.
            let trip = state.trips.join(user, token).await.map_err(to_problem)?;
            Ok(view(&trip, user, StatusCode::OK))
        }
        .await,
    )
}

/// 4.8 `DELETE /trips/{tripId}/members/{userId}`: leave, or remove a member. A body is ignored.
pub async fn remove_member(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Response {
    respond(
        async {
            // 2. Trip id and user id.
            let (trip_id, target) = two_ids(path)?;
            // 3. Membership, then owner and member checks: in the store, in that order.
            let after = state
                .trips
                .remove(user, trip_id, target)
                .await
                .map_err(to_problem)?;
            Ok(match after {
                Some(trip) => view(&trip, user, StatusCode::OK),
                // The caller left and can no longer read the trip.
                None => StatusCode::NO_CONTENT.into_response(),
            })
        }
        .await,
    )
}

/// 4.9 `PUT /trips/{tripId}/owner`
pub async fn transfer(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<String>, PathRejection>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    respond(
        async {
            // 2. Trip id.
            let trip_id = one_id(path)?;
            // 3. Content-Type, 4. size, 5. JSON, 6. fields.
            let obj = read_object(&headers, body).await?;
            let target = parse_owner(&obj).map_err(validation)?;
            // 7. Membership, 8. owner, 9. target is a member: in the store, in that order.
            let trip = state
                .trips
                .transfer(user, trip_id, target)
                .await
                .map_err(to_problem)?;
            Ok(view(&trip, user, StatusCode::OK))
        }
        .await,
    )
}

/// 4.10 `DELETE /trips/{tripId}`. A body is ignored.
pub async fn delete(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    respond(
        async {
            // 2. Trip id, 3. membership, 4. owner.
            let trip_id = one_id(path)?;
            state
                .trips
                .delete(user, trip_id)
                .await
                .map_err(to_problem)?;
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        .await,
    )
}
