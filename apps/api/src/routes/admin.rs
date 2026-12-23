//! Admin review and business applications: docs/contract/admin.md. Checks run in the order of
//! its section 2: sign-in, admin (`/admin/*` only), Content-Type, size, JSON, fields and query,
//! path id and existence, state.
//!
//! A review is logged as `event = "admin.review"` with ids and the decision only: never a name,
//! an email or an application's `contact` (section 1).

use axum::{
    body::Body,
    extract::{Path, Query, State, rejection::PathRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::posts::{
    FEED_DEFAULT, FEED_MAX, Params, json_response, param, parse_before, parse_id, parse_limit,
    post_not_found, read_object, validation,
};
use crate::{
    AppState,
    admin::{
        model::{
            parse_application, parse_business_flag, parse_hidden_flag, parse_place_report,
            parse_place_report_review, parse_report_review, parse_review,
        },
        store::{PostQuery, StoreError},
    },
    auth::AuthUser,
    companions::model::ReportStatus,
    posts::model::{ReviewStatus, field_error, is_place_id},
    problem::{Problem, ProblemType},
};

type IdPath = Result<Path<String>, PathRejection>;

fn application_not_found() -> Problem {
    Problem::new(
        ProblemType::ApplicationNotFound,
        "No business application with this id.",
    )
}

fn report_not_found() -> Problem {
    Problem::new(ProblemType::ReportNotFound, "No report with this id.")
}

fn place_not_found() -> Problem {
    Problem::new(ProblemType::PlaceNotFound, "No place with this id.")
}

fn profile_not_found() -> Problem {
    Problem::new(
        ProblemType::ProfileNotFound,
        "No account with this id, or this account has no profile yet.",
    )
}

fn to_problem(err: StoreError) -> Problem {
    match err {
        StoreError::PostNotFound => post_not_found(),
        StoreError::ApplicationNotFound => application_not_found(),
        StoreError::ReportNotFound => report_not_found(),
        StoreError::ProfileNotFound => profile_not_found(),
        StoreError::PlaceNotFound => {
            validation(vec![field_error("/placeId", "no place with this id")])
        }
        StoreError::AlreadyReviewed => Problem::new(
            ProblemType::AlreadyReviewed,
            "This has already been reviewed; a decision cannot be changed.",
        ),
        StoreError::ApplicationPending => Problem::new(
            ProblemType::ApplicationPending,
            "You already have an application waiting for review.",
        ),
        StoreError::AlreadyVerifiedBusiness => Problem::new(
            ProblemType::AlreadyVerifiedBusiness,
            "This account is already a verified business.",
        ),
        StoreError::Unavailable => Problem::new(
            ProblemType::DatabaseUnavailable,
            "The database is not available right now. Try again later.",
        ),
        StoreError::Internal(msg) => {
            tracing::error!(error = %msg, "an admin request failed");
            Problem::internal()
        }
    }
}

/// Section 2 step 2: before the body, the query and the path id, so a caller who is not an
/// admin never learns whether an id exists.
async fn require_admin(state: &AppState, user: Uuid) -> Result<(), Problem> {
    match state.admin.is_admin(user).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(Problem::new(
            ProblemType::NotAdmin,
            "Only an admin can use this endpoint.",
        )),
        Err(e) => Err(to_problem(e)),
    }
}

fn query_params(params: Params) -> Result<Vec<(String, String)>, Problem> {
    params
        .map(|Query(p)| p)
        .map_err(|_| validation(vec![field_error("", "the query string is malformed")]))
}

/// `?status` of 5.4: `pending` when absent.
fn review_status(params: &[(String, String)], errors: &mut Vec<Value>) -> ReviewStatus {
    match param(params, "status") {
        None => ReviewStatus::Pending,
        Some(v) => ReviewStatus::parse(v).unwrap_or_else(|| {
            errors.push(field_error(
                "?status",
                "must be one of pending, approved, rejected",
            ));
            ReviewStatus::Pending
        }),
    }
}

/// `?status` of 5.8 and 5.11: `open` when absent.
fn report_status(params: &[(String, String)]) -> Result<ReportStatus, Problem> {
    match param(params, "status") {
        None => Ok(ReportStatus::Open),
        Some(v) => ReportStatus::parse(v).ok_or_else(|| {
            validation(vec![field_error(
                "?status",
                "must be one of open, resolved, dismissed",
            )])
        }),
    }
}

fn log_review(kind: &'static str, target: Uuid, decision: &'static str, admin: Uuid) {
    tracing::info!(
        event = "admin.review",
        target_kind = kind,
        target_id = %target,
        decision,
        admin_id = %admin
    );
}

fn finish(result: Result<Response, Problem>) -> Response {
    result.unwrap_or_else(IntoResponse::into_response)
}

// ---------- 4. the caller ----------

/// 4.1 `GET /me/business-application`
pub async fn my_application(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    match state.admin.my_application(user).await {
        Ok(application) => json_response(StatusCode::OK, &json!({ "application": application })),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.2 `POST /me/business-application`
pub async fn apply(
    State(state): State<AppState>,
    // 1. Sign-in: `AuthUser` is extracted before the body is read.
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    finish(handle_apply(state, user, headers, body).await)
}

async fn handle_apply(
    state: AppState,
    user: Uuid,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 3.–5. Content-Type, size, JSON object.
    let obj = read_object(&headers, body).await?;
    // 6. Fields.
    let application = parse_application(&obj).map_err(validation)?;
    // 6. (the place exists), then profile, business and pending checks in the store.
    let created = state
        .admin
        .apply(user, application)
        .await
        .map_err(to_problem)?;
    Ok(json_response(StatusCode::CREATED, &created))
}

/// 4.3 `POST /places/{placeId}/reports`
pub async fn report_place(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    finish(handle_report_place(state, user, path, headers, body).await)
}

async fn handle_report_place(
    state: AppState,
    user: Uuid,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 3.–5. Content-Type, size, JSON object.
    let obj = read_object(&headers, body).await?;
    // 6. Fields.
    let report = parse_place_report(&obj).map_err(validation)?;
    // 7. Path id; existence in the store.
    let place_id = path
        .ok()
        .map(|Path(id)| id)
        .filter(|id| is_place_id(id))
        .ok_or_else(place_not_found)?;
    let stored = state
        .admin
        .report_place(user, place_id, report)
        .await
        .map_err(|e| match e {
            // The place is in the path here, not a field as in 4.2.
            StoreError::PlaceNotFound => place_not_found(),
            other => to_problem(other),
        })?;
    Ok(json_response(StatusCode::CREATED, &stored))
}

// ---------- 5. admin ----------

/// 5.1 `GET /admin/overview`
pub async fn overview(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    finish(handle_overview(state, user).await)
}

async fn handle_overview(state: AppState, user: Uuid) -> Result<Response, Problem> {
    // 2. Admin.
    require_admin(&state, user).await?;
    let overview = state.admin.overview().await.map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &overview))
}

/// 5.2 `GET /admin/posts`
pub async fn posts(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    params: Params,
) -> Response {
    finish(handle_posts(state, user, params).await)
}

async fn handle_posts(state: AppState, user: Uuid, params: Params) -> Result<Response, Problem> {
    // 2. Admin.
    require_admin(&state, user).await?;
    // 6. Query.
    let params = query_params(params)?;
    let mut errors = Vec::new();
    let status = review_status(&params, &mut errors);
    let before = parse_before(param(&params, "before"), &mut errors);
    let limit = parse_limit(param(&params, "limit"), FEED_DEFAULT, FEED_MAX, &mut errors);
    if !errors.is_empty() {
        return Err(validation(errors));
    }
    let query = PostQuery {
        status,
        before,
        limit: limit + 1,
    };
    let mut posts = state.admin.posts(user, query).await.map_err(to_problem)?;
    let page = usize::try_from(limit).unwrap_or(usize::MAX);
    let more = posts.len() > page;
    posts.truncate(page);
    let next_before = more
        .then(|| posts.last().map(|p| p.post.created_at.clone()))
        .flatten();
    Ok(json_response(
        StatusCode::OK,
        &json!({ "posts": posts, "nextBefore": next_before }),
    ))
}

/// 5.3 `POST /admin/posts/{postId}/review`
pub async fn review_post(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    finish(handle_review_post(state, user, path, headers, body).await)
}

async fn handle_review_post(
    state: AppState,
    user: Uuid,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2. Admin.
    require_admin(&state, user).await?;
    // 3.–5. Content-Type, size, JSON object.
    let obj = read_object(&headers, body).await?;
    // 6. Fields.
    let review = parse_review(&obj).map_err(validation)?;
    // 7. Path id; existence and 8. state in the store.
    let post_id = parse_id(path).ok_or_else(post_not_found)?;
    let decision = review.decision.as_str();
    let post = state
        .admin
        .review_post(user, post_id, review)
        .await
        .map_err(to_problem)?;
    log_review("post", post_id, decision, user);
    Ok(json_response(StatusCode::OK, &post))
}

/// 5.4 `GET /admin/business-applications`
pub async fn applications(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    params: Params,
) -> Response {
    finish(handle_applications(state, user, params).await)
}

async fn handle_applications(
    state: AppState,
    user: Uuid,
    params: Params,
) -> Result<Response, Problem> {
    // 2. Admin.
    require_admin(&state, user).await?;
    // 6. Query.
    let params = query_params(params)?;
    let mut errors = Vec::new();
    let status = review_status(&params, &mut errors);
    if !errors.is_empty() {
        return Err(validation(errors));
    }
    let list = state.admin.applications(status).await.map_err(to_problem)?;
    Ok(json_response(
        StatusCode::OK,
        &json!({ "applications": list }),
    ))
}

/// 5.5 `POST /admin/business-applications/{applicationId}/review`
pub async fn review_application(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    finish(handle_review_application(state, user, path, headers, body).await)
}

async fn handle_review_application(
    state: AppState,
    user: Uuid,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2. Admin.
    require_admin(&state, user).await?;
    // 3.–5. Content-Type, size, JSON object.
    let obj = read_object(&headers, body).await?;
    // 6. Fields.
    let review = parse_review(&obj).map_err(validation)?;
    // 7. Path id; existence and 8. state in the store.
    let id = parse_id(path).ok_or_else(application_not_found)?;
    let decision = review.decision.as_str();
    let application = state
        .admin
        .review_application(user, id, review)
        .await
        .map_err(to_problem)?;
    log_review("business_application", id, decision, user);
    Ok(json_response(StatusCode::OK, &application))
}

/// 5.6 `GET /admin/businesses`
pub async fn businesses(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    finish(handle_businesses(state, user).await)
}

async fn handle_businesses(state: AppState, user: Uuid) -> Result<Response, Problem> {
    // 2. Admin.
    require_admin(&state, user).await?;
    let list = state.admin.businesses().await.map_err(to_problem)?;
    Ok(json_response(
        StatusCode::OK,
        &json!({ "businesses": list }),
    ))
}

/// 5.7 `PUT /admin/users/{userId}/business`
pub async fn set_business(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    finish(handle_set_business(state, user, path, headers, body).await)
}

async fn handle_set_business(
    state: AppState,
    user: Uuid,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2. Admin.
    require_admin(&state, user).await?;
    // 3.–5. Content-Type, size, JSON object.
    let obj = read_object(&headers, body).await?;
    // 6. Fields.
    let verified = parse_business_flag(&obj).map_err(validation)?;
    // 7. Path id; existence in the store.
    let target = parse_id(path).ok_or_else(profile_not_found)?;
    let flag = state
        .admin
        .set_business(target, verified)
        .await
        .map_err(to_problem)?;
    let decision = if verified { "grant" } else { "revoke" };
    log_review("business", target, decision, user);
    Ok(json_response(StatusCode::OK, &flag))
}

/// 5.8 `GET /admin/reports`
pub async fn reports(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    params: Params,
) -> Response {
    finish(handle_reports(state, user, params).await)
}

async fn handle_reports(state: AppState, user: Uuid, params: Params) -> Result<Response, Problem> {
    // 2. Admin.
    require_admin(&state, user).await?;
    // 6. Query.
    let params = query_params(params)?;
    let status = report_status(&params)?;
    let list = state.admin.reports(status).await.map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &json!({ "reports": list })))
}

/// 5.9 `POST /admin/reports/{reportId}/review`
pub async fn review_report(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    finish(handle_review_report(state, user, path, headers, body).await)
}

async fn handle_review_report(
    state: AppState,
    user: Uuid,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2. Admin.
    require_admin(&state, user).await?;
    // 3.–5. Content-Type, size, JSON object.
    let obj = read_object(&headers, body).await?;
    // 6. Fields.
    let review = parse_report_review(&obj).map_err(validation)?;
    // 7. Path id; existence and 8. state in the store.
    let id = parse_id(path).ok_or_else(report_not_found)?;
    let decision = review.decision.as_str();
    let report = state
        .admin
        .review_report(user, id, review)
        .await
        .map_err(to_problem)?;
    log_review("report", id, decision, user);
    Ok(json_response(StatusCode::OK, &report))
}

/// 5.10 `PUT /admin/users/{userId}/companion-visibility`
pub async fn set_companion_visibility(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    finish(handle_set_companion_visibility(state, user, path, headers, body).await)
}

async fn handle_set_companion_visibility(
    state: AppState,
    user: Uuid,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2. Admin.
    require_admin(&state, user).await?;
    // 3.–5. Content-Type, size, JSON object.
    let obj = read_object(&headers, body).await?;
    // 6. Fields.
    let hidden = parse_hidden_flag(&obj).map_err(validation)?;
    // 7. Path id; existence in the store.
    let target = parse_id(path).ok_or_else(profile_not_found)?;
    let visibility = state
        .admin
        .set_companion_visibility(target, hidden)
        .await
        .map_err(to_problem)?;
    let decision = if hidden { "hide" } else { "unhide" };
    log_review("companion_visibility", target, decision, user);
    Ok(json_response(StatusCode::OK, &visibility))
}

/// 5.11 `GET /admin/place-reports`
pub async fn place_reports(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    params: Params,
) -> Response {
    finish(handle_place_reports(state, user, params).await)
}

async fn handle_place_reports(
    state: AppState,
    user: Uuid,
    params: Params,
) -> Result<Response, Problem> {
    // 2. Admin.
    require_admin(&state, user).await?;
    // 6. Query.
    let status = report_status(&query_params(params)?)?;
    let list = state
        .admin
        .place_reports(status)
        .await
        .map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &json!({ "reports": list })))
}

/// 5.12 `POST /admin/place-reports/{reportId}/review`
pub async fn review_place_report(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    finish(handle_review_place_report(state, user, path, headers, body).await)
}

async fn handle_review_place_report(
    state: AppState,
    user: Uuid,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2. Admin.
    require_admin(&state, user).await?;
    // 3.–5. Content-Type, size, JSON object.
    let obj = read_object(&headers, body).await?;
    // 6. Fields.
    let review = parse_place_report_review(&obj).map_err(validation)?;
    // 7. Path id; existence and 8. state in the store.
    let id = parse_id(path).ok_or_else(report_not_found)?;
    let decision = review.decision.as_str();
    let report = state
        .admin
        .review_place_report(user, id, review)
        .await
        .map_err(to_problem)?;
    log_review("place_report", id, decision, user);
    Ok(json_response(StatusCode::OK, &report))
}
