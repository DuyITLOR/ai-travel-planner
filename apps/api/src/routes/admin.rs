//! Admin review and business applications: docs/contract/admin.md. Checks run in the order of
//! its section 2: sign-in, admin (`/admin/*` only; an observer also passes every `GET`),
//! Content-Type, size, JSON, fields and query, path id and existence, state. 5.18 searches the
//! stored api log lines.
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
            AgentConversationSummaryView, AgentConversationView, AgentMetricsView, AlertView,
            NewPlaceReport, PlanSessionsView, parse_application, parse_business_flag,
            parse_hidden_flag, parse_place_report, parse_place_report_review, parse_report_review,
            parse_review,
        },
        store::{PostQuery, StoreError},
    },
    agent::{
        model::parse_conversation_id,
        trace_store::{
            ALERTS_MAX, LIST_DEFAULT as TRACE_LIST_DEFAULT, LIST_MAX as TRACE_LIST_MAX, TraceError,
            WINDOW_RUNS_MAX,
        },
    },
    auth::AuthUser,
    companions::model::ReportStatus,
    itineraries::store::StoreError as ItineraryError,
    logs::{
        model::{BY_ID_MAX, LATEST_MAX, LogQuery, LogSearchView, MinLevel},
        store::LogError,
    },
    observe::metrics::{self, Context, Window, month_start},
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

/// Section 2 step 2 for every `GET /admin/*` (5.1, 5.2, 5.4, 5.6, 5.8, 5.11, 5.13-5.18): an
/// admin or an observer. Same refusal as `require_admin`, before the query and the path id.
/// Every write (5.3, 5.5, 5.7, 5.9, 5.10, 5.12) keeps `require_admin`.
async fn require_observer(state: &AppState, user: Uuid) -> Result<(), Problem> {
    match state.admin.can_observe(user).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(Problem::new(
            ProblemType::NotAdmin,
            "Only an admin or an observer can use this endpoint.",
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
    // "Báo từ một lịch": after the path id, before the place lookup.
    let report = linked_to_itinerary(&state, user, &place_id, report).await?;
    let (itinerary_id, conversation_id) = (report.itinerary_id, report.conversation_id);
    let reason = report.reason.as_str();
    let stored = state
        .admin
        .report_place(user, place_id.clone(), report)
        .await
        .map_err(|e| match e {
            // The place is in the path here, not a field as in 4.2.
            StoreError::PlaceNotFound => place_not_found(),
            other => to_problem(other),
        })?;
    let itinerary_text = itinerary_id.map(|id| id.to_string());
    let conversation_text = conversation_id.map(|id| id.to_string());
    tracing::info!(
        report_id = %stored.id,
        place_id = %place_id,
        reason,
        itinerary_id = itinerary_text.as_deref(),
        conversation_id = conversation_text.as_deref(),
        "place report filed"
    );
    Ok(json_response(StatusCode::CREATED, &stored))
}

/// 4.3 "Báo từ một lịch": the caller reads the itinerary (itineraries.md 4.4) and the place is
/// one of its stops; the conversation is the itinerary's, never one the client sent.
async fn linked_to_itinerary(
    state: &AppState,
    user: Uuid,
    place_id: &str,
    mut report: NewPlaceReport,
) -> Result<NewPlaceReport, Problem> {
    let Some(id) = report.itinerary_id else {
        return Ok(report);
    };
    let not_linked = || {
        validation(vec![field_error(
            "/itineraryId",
            "no itinerary you can read with this place among its stops",
        )])
    };
    let itinerary = match state.itineraries.get(user, id).await {
        Ok(it) => it,
        Err(ItineraryError::NotFound) => return Err(not_linked()),
        Err(ItineraryError::Unavailable) => return Err(to_problem(StoreError::Unavailable)),
        Err(e) => {
            tracing::error!(error = ?e, "reading the itinerary of a place report failed");
            return Err(Problem::internal());
        }
    };
    if !itinerary.input.stops.iter().any(|s| s.place_id == place_id) {
        return Err(not_linked());
    }
    report.conversation_id = itinerary.input.conversation_id;
    Ok(report)
}

// ---------- 5. admin ----------

/// 5.1 `GET /admin/overview`
pub async fn overview(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    finish(handle_overview(state, user).await)
}

async fn handle_overview(state: AppState, user: Uuid) -> Result<Response, Problem> {
    // 2. Admin or observer (read-only).
    require_observer(&state, user).await?;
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
    // 2. Admin or observer (read-only).
    require_observer(&state, user).await?;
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
    // 2. Admin or observer (read-only).
    require_observer(&state, user).await?;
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
    // 2. Admin or observer (read-only).
    require_observer(&state, user).await?;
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
    // 2. Admin or observer (read-only).
    require_observer(&state, user).await?;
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

// ---------- 5.13, 5.14: the agent's conversations and traces ----------

fn conversation_not_found() -> Problem {
    Problem::new(
        ProblemType::ConversationNotFound,
        "No agent conversation with this id.",
    )
}

fn trace_problem(err: TraceError) -> Problem {
    match err {
        TraceError::NotFound => conversation_not_found(),
        TraceError::Unavailable => to_problem(StoreError::Unavailable),
        TraceError::Internal(msg) => {
            tracing::error!(error = %msg, "reading agent traces failed");
            Problem::internal()
        }
    }
}

/// 5.13 `GET /admin/agent-conversations`
pub async fn agent_conversations(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    params: Params,
) -> Response {
    finish(handle_agent_conversations(state, user, params).await)
}

async fn handle_agent_conversations(
    state: AppState,
    user: Uuid,
    params: Params,
) -> Result<Response, Problem> {
    // 2. Admin or observer, before any check of the query.
    require_observer(&state, user).await?;
    // 6. Query.
    let params = query_params(params)?;
    let mut errors = Vec::new();
    let limit = parse_limit(
        param(&params, "limit"),
        TRACE_LIST_DEFAULT,
        TRACE_LIST_MAX,
        &mut errors,
    );
    let id = param(&params, "id").and_then(|v| {
        let id = parse_conversation_id(v);
        if id.is_none() {
            errors.push(field_error(
                "?id",
                "must be a UUID in its 36-character hyphenated form",
            ));
        }
        id
    });
    if !errors.is_empty() {
        return Err(validation(errors));
    }
    let list = state.traces.list(limit, id).await.map_err(trace_problem)?;
    let views: Vec<AgentConversationSummaryView> =
        list.iter().map(AgentConversationSummaryView::new).collect();
    Ok(json_response(
        StatusCode::OK,
        &json!({ "conversations": views }),
    ))
}

/// 5.14 `GET /admin/agent-conversations/{conversationId}`
pub async fn agent_conversation(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: IdPath,
) -> Response {
    finish(handle_agent_conversation(state, user, path).await)
}

async fn handle_agent_conversation(
    state: AppState,
    user: Uuid,
    path: IdPath,
) -> Result<Response, Problem> {
    // 2. Admin or observer.
    require_observer(&state, user).await?;
    // 7. Path id, then existence.
    let id = parse_id(path).ok_or_else(conversation_not_found)?;
    let conversation = state.traces.get(id).await.map_err(trace_problem)?;
    Ok(json_response(
        StatusCode::OK,
        &AgentConversationView::new(&conversation),
    ))
}

// ---------- 5.15, 5.16: the agent dashboard and the SLO's alerts ----------

/// admin.md 5.15 `hours`: 1–168 (a week), 24 when absent.
const HOURS_DEFAULT: u32 = 24;
const HOURS_MAX: u32 = 168;

fn parse_hours(raw: Option<&str>, errors: &mut Vec<Value>) -> u32 {
    parse_hours_or(raw, HOURS_DEFAULT, errors)
}

/// `hours` of 1–168, `default` when absent.
fn parse_hours_or(raw: Option<&str>, default: u32, errors: &mut Vec<Value>) -> u32 {
    match raw {
        None => default,
        Some(v) => match v.parse::<u32>() {
            Ok(n) if (1..=HOURS_MAX).contains(&n) => n,
            _ => {
                errors.push(field_error(
                    "?hours",
                    &format!("must be an integer from 1 to {HOURS_MAX}"),
                ));
                default
            }
        },
    }
}

/// 5.15 `GET /admin/agent-metrics`
pub async fn agent_metrics(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    params: Params,
) -> Response {
    finish(handle_agent_metrics(state, user, params).await)
}

async fn handle_agent_metrics(
    state: AppState,
    user: Uuid,
    params: Params,
) -> Result<Response, Problem> {
    // 2. Admin or observer, before any check of the query.
    require_observer(&state, user).await?;
    // 6. Query.
    let params = query_params(params)?;
    let mut errors = Vec::new();
    let hours = parse_hours(param(&params, "hours"), &mut errors);
    if !errors.is_empty() {
        return Err(validation(errors));
    }
    let to = (state.clock)();
    let from = to - chrono::TimeDelta::hours(i64::from(hours));
    let runs = state.traces.window(from, to).await.map_err(trace_problem)?;
    if runs.len() >= WINDOW_RUNS_MAX {
        tracing::warn!(hours, max = WINDOW_RUNS_MAX, "the dashboard window was cut");
    }
    let month_tokens = state
        .traces
        .tokens(month_start(to), to)
        .await
        .map_err(trace_problem)?;
    let slo_durations = state
        .traces
        .durations(state.slo.window_from(to), to)
        .await
        .map_err(trace_problem)?;
    let computed = metrics::compute(
        &runs,
        Window { from, to, hours },
        Context {
            pricing: state.pricing,
            month_tokens,
            slo: state.slo,
            slo_durations: &slo_durations,
        },
    );
    Ok(json_response(
        StatusCode::OK,
        &AgentMetricsView::new(&computed),
    ))
}

/// 5.16 `GET /admin/alerts`
pub async fn alerts(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    finish(handle_alerts(state, user).await)
}

async fn handle_alerts(state: AppState, user: Uuid) -> Result<Response, Problem> {
    // 2. Admin or observer.
    require_observer(&state, user).await?;
    let list = state
        .traces
        .alerts(ALERTS_MAX)
        .await
        .map_err(trace_problem)?;
    let views: Vec<AlertView> = list.iter().map(AlertView::new).collect();
    Ok(json_response(StatusCode::OK, &json!({ "alerts": views })))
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
    // 2. Admin or observer (read-only).
    require_observer(&state, user).await?;
    // 6. Query.
    let params = query_params(params)?;
    let mut errors = Vec::new();
    let status = param(&params, "status").and_then(|v| {
        let status = ReportStatus::parse(v);
        if status.is_none() {
            errors.push(field_error(
                "?status",
                "must be one of open, resolved, dismissed",
            ));
        }
        status
    });
    let conversation = param(&params, "conversationId").and_then(|v| {
        let id = parse_conversation_id(v);
        if id.is_none() {
            errors.push(field_error(
                "?conversationId",
                "must be a UUID in its 36-character hyphenated form",
            ));
        }
        id
    });
    if !errors.is_empty() {
        return Err(validation(errors));
    }
    // Absent `status` is `open`, except with `conversationId`: every status.
    let list = match conversation {
        None => {
            let status = status.unwrap_or(ReportStatus::Open);
            state.admin.place_reports(status).await
        }
        Some(id) => state.admin.conversation_place_reports(id, status).await,
    }
    .map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &json!({ "reports": list })))
}

/// 5.17 `GET /admin/plan-sessions`
pub async fn plan_sessions(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    params: Params,
) -> Response {
    finish(handle_plan_sessions(state, user, params).await)
}

/// 5.17: at most this many sessions, newest `openedAt` first.
const PLAN_SESSIONS_MAX: i64 = 500;

async fn handle_plan_sessions(
    state: AppState,
    user: Uuid,
    params: Params,
) -> Result<Response, Problem> {
    // 2. Admin or observer, before any check of the query.
    require_observer(&state, user).await?;
    // 6. Query.
    let params = query_params(params)?;
    let mut errors = Vec::new();
    let hours = parse_hours(param(&params, "hours"), &mut errors);
    if !errors.is_empty() {
        return Err(validation(errors));
    }
    let to = (state.clock)();
    let from = to - chrono::TimeDelta::hours(i64::from(hours));
    let list = state
        .sessions
        .list(from, to, PLAN_SESSIONS_MAX)
        .await
        .map_err(|e| match e {
            crate::sessions::store::SessionError::Unavailable => {
                to_problem(StoreError::Unavailable)
            }
            other => {
                tracing::error!(error = ?other, "listing plan sessions failed");
                Problem::internal()
            }
        })?;
    Ok(json_response(
        StatusCode::OK,
        &PlanSessionsView::new(from, to, hours, &list),
    ))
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

// ---------- 5.18: the api's stored log lines ----------

/// admin.md 5.18 `hours`: the whole week of stored lines when absent.
const LOGS_HOURS_DEFAULT: u32 = HOURS_MAX;

fn log_problem(err: LogError) -> Problem {
    match err {
        LogError::Unavailable => to_problem(StoreError::Unavailable),
        LogError::Internal(msg) => {
            tracing::error!(error = %msg, "reading the api log lines failed");
            Problem::internal()
        }
    }
}

/// 5.18 `GET /admin/logs`
pub async fn logs(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    params: Params,
) -> Response {
    finish(handle_logs(state, user, params).await)
}

async fn handle_logs(state: AppState, user: Uuid, params: Params) -> Result<Response, Problem> {
    // 2. Admin or observer, before any check of the query.
    require_observer(&state, user).await?;
    // 6. Query.
    let params = query_params(params)?;
    let mut errors = Vec::new();
    let id = param(&params, "id").and_then(|v| {
        let id = parse_conversation_id(v);
        if id.is_none() {
            errors.push(field_error(
                "?id",
                "must be a UUID in its 36-character hyphenated form",
            ));
        }
        id
    });
    let level = param(&params, "level").and_then(|v| {
        let level = MinLevel::parse(v);
        if level.is_none() {
            errors.push(field_error("?level", "must be WARN or ERROR"));
        }
        level
    });
    let hours = parse_hours_or(param(&params, "hours"), LOGS_HOURS_DEFAULT, &mut errors);
    if !errors.is_empty() {
        return Err(validation(errors));
    }
    let to = (state.clock)();
    let query = LogQuery {
        id,
        level,
        from: to - chrono::TimeDelta::hours(i64::from(hours)),
        to,
        limit: if id.is_some() { BY_ID_MAX } else { LATEST_MAX },
    };
    let lines = state
        .logs
        .search(query.clone())
        .await
        .map_err(log_problem)?;
    Ok(json_response(
        StatusCode::OK,
        &LogSearchView::new(&query, hours, &lines),
    ))
}
