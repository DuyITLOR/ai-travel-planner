//! Travel companions: docs/contract/companions.md. Checks run in the order of its section 4:
//! sign-in, `{userId}` shape, not the caller, Content-Type, size, JSON, fields or `?q`, write.

use axum::{
    body::Body,
    extract::{Path, Query, State, rejection::PathRejection},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
};
use uuid::Uuid;

use super::posts::{Params, json_response, param, read_object, validation};
use crate::{
    AppState,
    auth::AuthUser,
    companions::{
        self, Scorer,
        model::{
            BlockView, BlocksView, ReportView, SearchView, SettingsView, Standing, SuggestionState,
            SuggestionsView, parse_report, parse_search, parse_settings,
        },
        store::StoreError,
    },
    posts::model::field_error,
    problem::{Problem, ProblemType},
};

type UserPath = Result<Path<String>, PathRejection>;

fn to_problem(err: StoreError) -> Problem {
    match err {
        StoreError::TravelProfileNotFound => Problem::new(
            ProblemType::ProfileNotFound,
            "Save a travel profile before making it public.",
        ),
        StoreError::ProfileNotFound => Problem::new(
            ProblemType::ProfileNotFound,
            "No account with this id, or this account has no profile yet.",
        ),
        StoreError::Unavailable => Problem::new(
            ProblemType::DatabaseUnavailable,
            "The database is not available right now. Try again later.",
        ),
        StoreError::Internal(msg) => {
            tracing::error!(error = %msg, "a companions request failed");
            Problem::internal()
        }
    }
}

/// 2. The hyphenated 36-character form only, and 3. not the caller.
fn other_user(user: Uuid, path: UserPath) -> Result<Uuid, Problem> {
    let target = path
        .ok()
        .map(|Path(raw)| raw)
        .filter(|raw| raw.len() == 36)
        .and_then(|raw| Uuid::parse_str(&raw).ok())
        .ok_or_else(|| validation(vec![field_error("", "the path id is not a UUID")]))?;
    if target == user {
        return Err(validation(vec![field_error(
            "",
            "the path id is the caller's own",
        )]));
    }
    Ok(target)
}

/// 4.1 `PUT /me/companion`
pub async fn set_public(
    State(state): State<AppState>,
    // 1. Sign-in: `AuthUser` is extracted before the body is read.
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_set_public(state, user, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_set_public(
    state: AppState,
    user: Uuid,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 4. Content-Type, 5. size, 6. JSON.
    let obj = read_object(&headers, body).await?;
    // 7. The fields.
    let is_public = parse_settings(&obj).map_err(validation)?;
    // 8. Write; no travel profile is `profile-not-found`.
    let is_public = state
        .companions
        .set_public(user, is_public)
        .await
        .map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &SettingsView { is_public }))
}

/// 4.2 `GET /companions/suggestions`. `HEAD` sends no body, so it is answered without the
/// model (section 4.2).
pub async fn suggestions(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    method: Method,
) -> Response {
    let lookup = match state.companions.lookup(user).await {
        Ok(lookup) => lookup,
        Err(e) => return to_problem(e).into_response(),
    };
    let view = match lookup.standing {
        Standing::NoTravelProfile => SuggestionsView::empty(SuggestionState::NeedsTravelProfile),
        Standing::NotPublic => SuggestionsView::empty(SuggestionState::NotPublic),
        Standing::Public(me) => {
            let scorer = state
                .model
                .as_deref()
                .filter(|_| method != Method::HEAD)
                .map(|model| Scorer {
                    model,
                    cache: &state.companion_scores,
                    user,
                });
            let (items, scored_by) = companions::suggest(scorer, &me, lookup.candidates).await;
            SuggestionsView::ok(&items, scored_by)
        }
    };
    json_response(StatusCode::OK, &view)
}

/// 4.6 `GET /companions/search?q=`. Never scored, so the model is not called.
pub async fn search(
    State(state): State<AppState>,
    // 1. Sign-in: `AuthUser` is extracted before the query is read.
    AuthUser(user): AuthUser,
    params: Params,
) -> Response {
    handle_search(state, user, params)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_search(state: AppState, user: Uuid, params: Params) -> Result<Response, Problem> {
    // 7. `q`; a query string that cannot be read has none.
    let params = params.map(|Query(p)| p).unwrap_or_default();
    let q = parse_search(param(&params, "q")).map_err(validation)?;
    let lookup = state.companions.search(user, q).await.map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &SearchView::new(&lookup)))
}

/// 4.3 `GET /me/blocks`
pub async fn blocks(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    match state.companions.blocks(user).await {
        Ok(blocks) => json_response(StatusCode::OK, &BlocksView::new(&blocks)),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.4 `PUT /me/blocks/{userId}`
pub async fn block(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: UserPath,
) -> Response {
    handle_block(state, user, path)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_block(state: AppState, user: Uuid, path: UserPath) -> Result<Response, Problem> {
    // 2, 3. The other user.
    let target = other_user(user, path)?;
    // 8. Write; no such account is `profile-not-found`.
    let block = state
        .companions
        .block(user, target)
        .await
        .map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &BlockView::new(&block)))
}

/// 4.4 `DELETE /me/blocks/{userId}`
pub async fn unblock(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: UserPath,
) -> Response {
    handle_unblock(state, user, path)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_unblock(state: AppState, user: Uuid, path: UserPath) -> Result<Response, Problem> {
    // 2, 3. The other user.
    let target = other_user(user, path)?;
    // 8. Write.
    state
        .companions
        .unblock(user, target)
        .await
        .map_err(to_problem)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// 4.5 `PUT /me/reports/{userId}`
pub async fn report(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: UserPath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_report(state, user, path, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_report(
    state: AppState,
    user: Uuid,
    path: UserPath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2, 3. The other user.
    let target = other_user(user, path)?;
    // 4. Content-Type, 5. size, 6. JSON.
    let obj = read_object(&headers, body).await?;
    // 7. The fields.
    let input = parse_report(&obj).map_err(validation)?;
    // 8. Write; no such account is `profile-not-found`.
    let report = state
        .companions
        .report(user, target, input)
        .await
        .map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &ReportView::new(&report)))
}
