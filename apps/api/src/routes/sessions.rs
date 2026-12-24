//! `POST /plan-sessions` (docs/contract/itineraries.md 4.8) and what the itinerary endpoints do
//! with a body's `session` (section 3.2 "Phiên lập lịch"): count a check or a rejected save, and
//! close the session on a save. A session never makes a save fail: its own errors are logged
//! and dropped. Each step is one JSON log line with ids and counts only.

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
    itineraries::model::{Itinerary, SessionRef, Source},
    problem::{Problem, ProblemType},
    sessions::{Closing, Mode, OpenedView, parse_open, store::SessionError},
};

fn to_problem(err: SessionError) -> Problem {
    match err {
        SessionError::ProfileNotFound => Problem::new(
            ProblemType::ProfileNotFound,
            "This account has no profile yet. Sign out and sign in again.",
        ),
        SessionError::Unavailable => Problem::new(
            ProblemType::DatabaseUnavailable,
            "The database is not available right now. Try again later.",
        ),
        SessionError::Internal(msg) => {
            tracing::error!(error = %msg, "a planning session request failed");
            Problem::internal()
        }
    }
}

/// 4.8 `POST /plan-sessions`
pub async fn open(
    State(state): State<AppState>,
    // 1. Sign-in: `AuthUser` is extracted before the body is looked at.
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_open(state, user, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_open(
    state: AppState,
    user: Uuid,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 3. Content-Type, 4. size, 5. JSON.
    let obj = read_object(&headers, body).await?;
    // 6. The fields.
    let mode = parse_open(&obj).map_err(validation)?;
    // 9. Write; the store finds out whether the account has a `profiles` row.
    let session = state
        .sessions
        .open(user, mode, (state.clock)())
        .await
        .map_err(to_problem)?;
    tracing::info!(session_id = %session.id, "plan session opened");
    Ok(json_response(
        StatusCode::CREATED,
        &OpenedView::new(&session),
    ))
}

/// Section 4.1: a check that found `violations` counts into the caller's open session.
pub(super) async fn count_check(
    state: &AppState,
    user: Uuid,
    session: Option<SessionRef>,
    violations: usize,
) {
    let Some(session) = session.filter(|_| violations > 0) else {
        return;
    };
    let n = i64::try_from(violations).unwrap_or(i64::MAX);
    match state.sessions.count_check(user, session.id, n).await {
        Ok(true) => {
            tracing::info!(session_id = %session.id, violations = n, "plan session check");
        }
        Ok(false) => {}
        Err(e) => tracing::warn!(error = ?e, "counting a check into its session failed"),
    }
}

/// Section 3.2: a `422 plan-rejected` counts into the caller's open session.
pub(super) async fn count_rejected(
    state: &AppState,
    user: Uuid,
    session: Option<SessionRef>,
    problem: &Problem,
) {
    let Some(session) = session.filter(|_| problem.kind == ProblemType::PlanRejected) else {
        return;
    };
    let n = problem
        .extensions
        .get("violations")
        .and_then(|v| v.as_array())
        .map_or(0, Vec::len);
    let n = i64::try_from(n).unwrap_or(i64::MAX);
    match state.sessions.count_rejected(user, session.id, n).await {
        Ok(true) => {
            tracing::info!(session_id = %session.id, violations = n, "plan session rejected");
        }
        Ok(false) => {}
        Err(e) => tracing::warn!(error = ?e, "counting a rejected save into its session failed"),
    }
}

/// admin.md 5.17 `agentViolationsBlocked`: the rule codes of every `repair` step of the
/// conversation's turns that started once the session was open. Traces that cannot be read
/// count 0: the session still closes.
async fn agent_repairs(
    state: &AppState,
    conversation: Uuid,
    from: chrono::DateTime<chrono::Utc>,
) -> i64 {
    let detail = match state.traces.get(conversation).await {
        Ok(detail) => detail,
        Err(e) => {
            tracing::warn!(error = ?e, "reading the conversation's traces for a session failed");
            return 0;
        }
    };
    let rules: usize = detail
        .runs
        .iter()
        .filter(|r| r.record.started_at >= from)
        .flat_map(|r| r.record.steps.iter())
        .filter(|s| s.kind == "repair")
        .map(|s| {
            s.detail
                .get("rules")
                .and_then(|v| v.as_array())
                .map_or(0, Vec::len)
        })
        .sum();
    i64::try_from(rules).unwrap_or(i64::MAX)
}

/// Section 3.2: a successful save closes the caller's open session `session`; anything else
/// (another's id, an unknown or closed one) is ignored.
pub(super) async fn close(
    state: &AppState,
    user: Uuid,
    session: Option<SessionRef>,
    saved: &Itinerary,
) {
    let Some(session) = session else {
        return;
    };
    let open = match state.sessions.open_session(user, session.id).await {
        Ok(Some(open)) => open,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(error = ?e, "reading a session to close failed");
            return;
        }
    };
    let mode = match saved.input.source {
        Source::Agent => Mode::Agent,
        Source::Manual => Mode::Manual,
    };
    let conversation = saved.input.conversation_id;
    let agent_blocked = match (mode, conversation) {
        (Mode::Agent, Some(c)) => agent_repairs(state, c, open.opened_at).await,
        _ => 0,
    };
    let closing = Closing {
        mode,
        itinerary_id: saved.id,
        conversation_id: conversation,
        edits: session.edits,
        saved_at: (state.clock)(),
        agent_violations_blocked: agent_blocked,
    };
    let conversation_text = conversation.map(|c| c.to_string());
    match state.sessions.close(user, session.id, closing).await {
        Ok(Some(closed)) => tracing::info!(
            session_id = %closed.id,
            mode = mode.as_str(),
            elapsed_ms = closed.elapsed_ms.unwrap_or(0),
            edits = closed.edits.unwrap_or(0),
            violations_blocked = closed
                .violations_blocked
                .saturating_add(closed.agent_violations_blocked),
            itinerary_id = %saved.id,
            conversation_id = conversation_text.as_deref(),
            "plan session saved"
        ),
        Ok(None) => {}
        Err(e) => tracing::warn!(error = ?e, "closing a planning session failed"),
    }
}
