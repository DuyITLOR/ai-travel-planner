//! Direct messages: docs/contract/messages.md. Checks run in the order of its section 4:
//! sign-in, `{userId}` shape, not the caller, `?before`, Content-Type, size, JSON, fields, then
//! the store (profile, recipient, trip).

use axum::{
    body::Body,
    extract::{Path, Query, State, rejection::PathRejection, rejection::QueryRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use uuid::Uuid;

use super::posts::{json_response, read_object, validation};
use crate::{
    AppState,
    auth::AuthUser,
    messages::{
        model::{
            ConversationsView, MessageView, ThreadView, parse_before, parse_invite, parse_text,
        },
        store::StoreError,
    },
    posts::model::field_error,
    problem::{Problem, ProblemType},
};

type UserPath = Result<Path<String>, PathRejection>;
type Params = Result<Query<Vec<(String, String)>>, QueryRejection>;

fn to_problem(err: StoreError) -> Problem {
    match err {
        StoreError::ProfileNotFound => Problem::new(
            ProblemType::ProfileNotFound,
            "This account has no profile yet. Sign out and sign in again.",
        ),
        // Section 1: the same answer whether there is no account, a block or no permission.
        StoreError::RecipientNotFound => Problem::new(
            ProblemType::RecipientNotFound,
            "You cannot message this user.",
        ),
        StoreError::TripNotFound => Problem::new(
            ProblemType::TripNotFound,
            "No trip with this id among your trips.",
        ),
        StoreError::InviteExpired => Problem::new(
            ProblemType::InviteExpired,
            "The trip's invite link has expired. Ask its owner for a new link.",
        ),
        StoreError::TripFull => {
            Problem::new(ProblemType::TripFull, "The trip already has 8 members.")
        }
        StoreError::Unavailable => Problem::new(
            ProblemType::DatabaseUnavailable,
            "The database is not available right now. Try again later.",
        ),
        StoreError::Internal(msg) => {
            tracing::error!(error = %msg, "a messages request failed");
            Problem::internal()
        }
    }
}

/// 2. The hyphenated 36-character form only, and 3. not the caller.
fn other_user(user: Uuid, path: UserPath) -> Result<Uuid, Problem> {
    let other = path
        .ok()
        .map(|Path(raw)| raw)
        .filter(|raw| raw.len() == 36)
        .and_then(|raw| Uuid::parse_str(&raw).ok())
        .ok_or_else(|| validation(vec![field_error("", "the path id is not a UUID")]))?;
    if other == user {
        return Err(validation(vec![field_error(
            "",
            "the path id is the caller's own",
        )]));
    }
    Ok(other)
}

/// 4.1 `GET /messages`
pub async fn conversations(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    match state.messages.conversations(user).await {
        Ok(list) => json_response(StatusCode::OK, &ConversationsView::new(&list, user)),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.2 `GET /messages/{userId}`
pub async fn thread(
    State(state): State<AppState>,
    // 1. Sign-in.
    AuthUser(user): AuthUser,
    path: UserPath,
    params: Params,
) -> Response {
    handle_thread(state, user, path, params)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_thread(
    state: AppState,
    user: Uuid,
    path: UserPath,
    params: Params,
) -> Result<Response, Problem> {
    // 2, 3. The other user.
    let other = other_user(user, path)?;
    // 4. `?before`; the last value wins, unknown parameters are ignored.
    let Ok(Query(params)) = params else {
        return Err(validation(vec![field_error(
            "",
            "the query string is malformed",
        )]));
    };
    let raw = params
        .iter()
        .rev()
        .find(|(k, _)| k == "before")
        .map(|(_, v)| v.as_str());
    let before = parse_before(raw).map_err(validation)?;
    // 10. The recipient.
    let thread = state
        .messages
        .thread(user, other, before)
        .await
        .map_err(to_problem)?;
    Ok(json_response(
        StatusCode::OK,
        &ThreadView::new(&thread, user),
    ))
}

/// 4.3 `POST /messages/{userId}`
pub async fn send(
    State(state): State<AppState>,
    // 1. Sign-in: `AuthUser` is extracted before the body is read.
    AuthUser(user): AuthUser,
    path: UserPath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_send(state, user, path, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_send(
    state: AppState,
    user: Uuid,
    path: UserPath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2, 3. The other user.
    let other = other_user(user, path)?;
    // 5. Content-Type, 6. size, 7. JSON.
    let obj = read_object(&headers, body).await?;
    // 8. The fields.
    let text = parse_text(&obj).map_err(validation)?;
    // 9. Profile, 10. recipient, then the write.
    let message = state
        .messages
        .send_text(user, other, text)
        .await
        .map_err(to_problem)?;
    Ok(json_response(
        StatusCode::CREATED,
        &MessageView::new(&message, user),
    ))
}

/// 4.4 `POST /messages/{userId}/trip-invite`
pub async fn invite(
    State(state): State<AppState>,
    // 1. Sign-in.
    AuthUser(user): AuthUser,
    path: UserPath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_invite(state, user, path, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_invite(
    state: AppState,
    user: Uuid,
    path: UserPath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2, 3. The other user.
    let other = other_user(user, path)?;
    // 5. Content-Type, 6. size, 7. JSON.
    let obj = read_object(&headers, body).await?;
    // 8. The fields.
    let trip = parse_invite(&obj).map_err(validation)?;
    // 9. Profile, 10. recipient, 11. membership, link, room, then the write.
    let message = state
        .messages
        .send_invite(user, other, trip)
        .await
        .map_err(to_problem)?;
    Ok(json_response(
        StatusCode::CREATED,
        &MessageView::new(&message, user),
    ))
}
