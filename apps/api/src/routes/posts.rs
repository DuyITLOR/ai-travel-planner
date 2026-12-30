//! Posts, likes, comments and `/me`: docs/contract/posts.md. Checks run in the order of
//! its section 2: sign-in, Content-Type, size, JSON, fields, then path id, existence, permission.

use axum::{
    body::{Body, to_bytes},
    extract::{Path, Query, State, rejection::PathRejection, rejection::QueryRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, SecondsFormat};
use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    AppState,
    auth::{AuthUser, MaybeUser},
    posts::{
        model::{field_error, parse_comment, parse_new_post, parse_profile_update},
        store::{FeedQuery, Filter, StoreError},
    },
    problem::{Problem, ProblemType},
};

/// Section 1: a request body is one small object.
pub const MAX_BODY_BYTES: usize = 16 * 1024;
pub const FEED_DEFAULT: u32 = 20;
pub const FEED_MAX: u32 = 50;
pub const MENTIONED_DEFAULT: u32 = 5;
pub const MENTIONED_MAX: u32 = 20;

pub(super) type Params = Result<Query<Vec<(String, String)>>, QueryRejection>;

// ---------- helpers ----------

pub(super) fn json_response<T: Serialize>(status: StatusCode, body: &T) -> Response {
    match serde_json::to_string(body) {
        Ok(text) => (status, [(header::CONTENT_TYPE, "application/json")], text).into_response(),
        Err(err) => {
            tracing::error!(%err, "serializing a response failed");
            Problem::internal().into_response()
        }
    }
}

pub(super) fn validation(errors: Vec<Value>) -> Problem {
    let detail = if errors.len() == 1 {
        "1 field is invalid.".to_string()
    } else {
        format!("{} fields are invalid.", errors.len())
    };
    Problem::new(ProblemType::Validation, detail).with("errors", Value::Array(errors))
}

pub(super) fn post_not_found() -> Problem {
    Problem::new(ProblemType::PostNotFound, "No post with this id.")
}

fn comment_not_found() -> Problem {
    Problem::new(ProblemType::CommentNotFound, "No comment with this id.")
}

/// The hyphenated 36-character form only.
pub(super) fn parse_id(path: Result<Path<String>, PathRejection>) -> Option<Uuid> {
    path.ok()
        .map(|Path(id)| id)
        .filter(|id| id.len() == 36)
        .and_then(|id| Uuid::parse_str(&id).ok())
}

fn to_problem(err: StoreError) -> Problem {
    match err {
        StoreError::PostNotFound => post_not_found(),
        StoreError::CommentNotFound => comment_not_found(),
        StoreError::ProfileNotFound => Problem::new(
            ProblemType::ProfileNotFound,
            "This account has no profile yet. Sign out and sign in again.",
        ),
        StoreError::PlaceNotFound => {
            validation(vec![field_error("/placeId", "no place with this id")])
        }
        StoreError::PlaceNotVisited => validation(vec![field_error(
            "/journeyPlaceIds",
            "every place must be one you have checked in at",
        )]),
        StoreError::NotPostAuthor => Problem::new(
            ProblemType::NotPostAuthor,
            "Only the author can delete this post.",
        ),
        StoreError::NotCommentAuthor => Problem::new(
            ProblemType::NotCommentAuthor,
            "Only the author can delete this comment.",
        ),
        StoreError::NotVerifiedBusiness => Problem::new(
            ProblemType::NotVerifiedBusiness,
            "Only verified business accounts can publish promo posts.",
        ),
        StoreError::Unavailable => Problem::new(
            ProblemType::DatabaseUnavailable,
            "The database is not available right now. Try again later.",
        ),
        StoreError::Internal(msg) => {
            tracing::error!(error = %msg, "a posts request failed");
            Problem::internal()
        }
    }
}

/// Content-Type, size and JSON of a request body (section 1); the body must be an object.
pub(super) async fn read_object(
    headers: &HeaderMap,
    body: Body,
) -> Result<Map<String, Value>, Problem> {
    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|essence| essence.trim().eq_ignore_ascii_case("application/json"));
    if !is_json {
        return Err(Problem::new(
            ProblemType::UnsupportedMediaType,
            "Send the body as Content-Type: application/json.",
        ));
    }
    let bytes = to_bytes(body, MAX_BODY_BYTES).await.map_err(|_| {
        Problem::new(
            ProblemType::BodyTooLarge,
            "The request body is larger than 16 KiB.",
        )
    })?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
        Problem::new(
            ProblemType::InvalidJson,
            "The request body is not valid JSON.",
        )
    })?;
    match value {
        Value::Object(obj) => Ok(obj),
        _ => Err(validation(vec![field_error("", "must be a JSON object")])),
    }
}

/// The last value of each known parameter; unknown ones are ignored (section 4.1).
pub(super) fn param<'a>(params: &'a [(String, String)], name: &str) -> Option<&'a str> {
    params
        .iter()
        .rev()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

pub(super) fn parse_limit(
    raw: Option<&str>,
    default: u32,
    max: u32,
    errors: &mut Vec<Value>,
) -> u32 {
    match raw {
        None => default,
        Some(v) => match v.parse::<u32>() {
            Ok(n) if (1..=max).contains(&n) => n,
            _ => {
                errors.push(field_error(
                    "?limit",
                    &format!("must be an integer from 1 to {max}"),
                ));
                default
            }
        },
    }
}

/// `?before`: an RFC 3339 instant with a time zone, as UTC with microseconds.
pub(super) fn parse_before(raw: Option<&str>, errors: &mut Vec<Value>) -> Option<String> {
    raw.and_then(|v| match DateTime::parse_from_rfc3339(v) {
        Ok(t) => Some(t.to_utc().to_rfc3339_opts(SecondsFormat::Micros, true)),
        Err(_) => {
            errors.push(field_error(
                "?before",
                "must be an RFC 3339 timestamp with a time zone",
            ));
            None
        }
    })
}

pub async fn method_not_allowed(allow: &'static str) -> Response {
    let mut res = Problem::new(
        ProblemType::MethodNotAllowed,
        format!("This path only accepts {allow}."),
    )
    .into_response();
    res.headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static(allow));
    res
}

// ---------- handlers ----------

/// 4.1 `GET /posts`
pub async fn list(
    State(state): State<AppState>,
    MaybeUser(viewer): MaybeUser,
    params: Params,
) -> Response {
    let Ok(Query(params)) = params else {
        return validation(vec![field_error("", "the query string is malformed")]).into_response();
    };
    let mut errors = Vec::new();

    let filter = match param(&params, "filter") {
        None => Filter::All,
        Some(v) => Filter::parse(v).unwrap_or_else(|| {
            errors.push(field_error(
                "?filter",
                "must be one of all, photos, promo, mine",
            ));
            Filter::All
        }),
    };
    let before = parse_before(param(&params, "before"), &mut errors);
    let limit = parse_limit(param(&params, "limit"), FEED_DEFAULT, FEED_MAX, &mut errors);

    if !errors.is_empty() {
        return validation(errors).into_response();
    }
    if filter == Filter::Mine && viewer.is_none() {
        return Problem::new(
            ProblemType::Unauthenticated,
            "Sign in to see your own posts.",
        )
        .into_response();
    }

    let query = FeedQuery {
        filter,
        before,
        limit: limit + 1,
    };
    match state.posts.feed(viewer, query).await {
        Ok(mut posts) => {
            let more = posts.len() > limit as usize;
            posts.truncate(limit as usize);
            let next_before = more
                .then(|| posts.last().map(|p| p.created_at.clone()))
                .flatten();
            json_response(
                StatusCode::OK,
                &json!({ "posts": posts, "nextBefore": next_before }),
            )
        }
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.2 `POST /posts`
pub async fn create(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let obj = match read_object(&headers, body).await {
        Ok(obj) => obj,
        Err(p) => return p.into_response(),
    };
    let new_post = match parse_new_post(user, &obj) {
        Ok(p) => p,
        Err(errors) => return validation(errors).into_response(),
    };
    match state.posts.create_post(user, new_post).await {
        Ok(post) => json_response(StatusCode::CREATED, &post),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.3 `DELETE /posts/{postId}`
pub async fn delete(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    let Some(post_id) = parse_id(path) else {
        return post_not_found().into_response();
    };
    match state.posts.delete_post(user, post_id).await {
        Ok(image_paths) => json_response(
            StatusCode::OK,
            &json!({ "imagePath": image_paths.first(), "imagePaths": image_paths }),
        ),
        Err(e) => to_problem(e).into_response(),
    }
}

async fn set_like(
    state: AppState,
    user: Uuid,
    path: Result<Path<String>, PathRejection>,
    liked: bool,
) -> Response {
    let Some(post_id) = parse_id(path) else {
        return post_not_found().into_response();
    };
    match state.posts.set_like(user, post_id, liked).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.4 `PUT /posts/{postId}/like`
pub async fn like(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    set_like(state, user, path, true).await
}

/// 4.4 `DELETE /posts/{postId}/like`
pub async fn unlike(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    set_like(state, user, path, false).await
}

/// 4.5 `POST /posts/{postId}/comments`
pub async fn comment(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<String>, PathRejection>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let obj = match read_object(&headers, body).await {
        Ok(obj) => obj,
        Err(p) => return p.into_response(),
    };
    let text = match parse_comment(&obj) {
        Ok(t) => t,
        Err(errors) => return validation(errors).into_response(),
    };
    let Some(post_id) = parse_id(path) else {
        return post_not_found().into_response();
    };
    match state.posts.add_comment(user, post_id, text).await {
        Ok(c) => json_response(StatusCode::CREATED, &c),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.6 `DELETE /comments/{commentId}`
pub async fn delete_comment(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    let Some(comment_id) = parse_id(path) else {
        return comment_not_found().into_response();
    };
    match state.posts.delete_comment(user, comment_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.7 `GET /posts/mentioned-places`
pub async fn mentioned_places(State(state): State<AppState>, params: Params) -> Response {
    let Ok(Query(params)) = params else {
        return validation(vec![field_error("", "the query string is malformed")]).into_response();
    };
    let mut errors = Vec::new();
    let limit = parse_limit(
        param(&params, "limit"),
        MENTIONED_DEFAULT,
        MENTIONED_MAX,
        &mut errors,
    );
    if !errors.is_empty() {
        return validation(errors).into_response();
    }
    match state.posts.mentioned_places(limit).await {
        Ok(places) => json_response(StatusCode::OK, &json!({ "places": places })),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.8 `GET /me`
pub async fn me(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    match state.posts.profile(user).await {
        Ok(p) => json_response(StatusCode::OK, &p),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.9 `PATCH /me`
pub async fn update_me(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let obj = match read_object(&headers, body).await {
        Ok(obj) => obj,
        Err(p) => return p.into_response(),
    };
    let update = match parse_profile_update(user, &obj) {
        Ok(u) => u,
        Err(errors) => return validation(errors).into_response(),
    };
    match state.posts.update_profile(user, update).await {
        Ok(p) => json_response(StatusCode::OK, &p),
        Err(e) => to_problem(e).into_response(),
    }
}
