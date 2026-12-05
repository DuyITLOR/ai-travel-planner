//! `POST /agent/suggest` and `POST /agent/schedule`: docs/contract/agent.md. Checks run in
//! the order of its section 2: method (route fallback), sign-in (`AuthUser`), Content-Type,
//! size, JSON, fields, place ids (schedule only), model configured, then the agent.

use axum::{
    body::{Body, to_bytes},
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{TimeDelta, Utc};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::{
    AppState,
    agent::{
        model::{
            ContextView, PlaceData, SuggestResponse, field_error, parse_schedule_body,
            parse_suggest_body,
        },
        run::{self, AgentError},
        store::StoreError,
    },
    auth::AuthUser,
    problem::{Problem, ProblemType},
};

/// Section 1: 20 messages of 2000 Vietnamese characters reach about 120 KB.
pub const MAX_BODY_BYTES: usize = 128 * 1024;

/// Asia/Ho_Chi_Minh has no daylight saving time: always UTC+7.
const VIETNAM_OFFSET_HOURS: i64 = 7;

fn json_response<T: Serialize>(body: &T) -> Response {
    match serde_json::to_string(body) {
        Ok(text) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            text,
        )
            .into_response(),
        Err(err) => {
            tracing::error!(%err, "serializing an agent response failed");
            Problem::internal().into_response()
        }
    }
}

fn validation(errors: Vec<Value>) -> Problem {
    let detail = if errors.len() == 1 {
        "1 field is invalid.".to_string()
    } else {
        format!("{} fields are invalid.", errors.len())
    };
    Problem::new(ProblemType::Validation, detail).with("errors", Value::Array(errors))
}

fn store_problem(err: StoreError) -> Problem {
    match err {
        StoreError::Unavailable => Problem::new(
            ProblemType::DatabaseUnavailable,
            "The database is not available right now. Try again later.",
        ),
        StoreError::Internal(msg) => {
            tracing::error!(error = %msg, "reading place data failed");
            Problem::internal()
        }
    }
}

fn agent_problem(err: AgentError) -> Problem {
    match err {
        AgentError::Unavailable(why) => {
            tracing::error!(error = %why, "the LLM gateway failed");
            Problem::new(
                ProblemType::AgentUnavailable,
                "The planning agent cannot be reached right now. Try again in a few minutes.",
            )
        }
        AgentError::Failed(why) => {
            tracing::warn!(reason = %why, "the agent gave no usable answer");
            Problem::new(
                ProblemType::AgentFailed,
                "The planning agent did not give a usable answer. Try again.",
            )
        }
        AgentError::Store(e) => store_problem(e),
    }
}

/// Steps 2 to 4: Content-Type, size and JSON of the body, which must be an object.
async fn read_object(headers: &HeaderMap, body: Body) -> Result<Map<String, Value>, Problem> {
    // 2. Content-Type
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
    // 3. Size
    let bytes = to_bytes(body, MAX_BODY_BYTES).await.map_err(|_| {
        Problem::new(
            ProblemType::BodyTooLarge,
            "The request body is larger than 128 KiB.",
        )
    })?;
    // 4. JSON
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

fn not_configured() -> Problem {
    Problem::new(
        ProblemType::AgentUnavailable,
        "The planning agent is not configured on this server.",
    )
}

/// 4.1 `POST /agent/suggest`
pub async fn suggest(
    State(state): State<AppState>,
    AuthUser(_user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_suggest(state, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_suggest(
    state: AppState,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    let obj = read_object(&headers, body).await?;
    // 5. Fields
    let lines = parse_suggest_body(&obj).map_err(validation)?;
    // 7. Model configured
    let model = state.model.clone().ok_or_else(not_configured)?;
    // 8. Agent
    let today = (Utc::now() + TimeDelta::hours(VIETNAM_OFFSET_HOURS)).date_naive();
    let outcome = run::suggest(
        model.as_ref(),
        state.places.as_ref(),
        &lines,
        today,
        state.agent_deadline,
        state.agent_planner,
    )
    .await
    .map_err(agent_problem)?;
    Ok(json_response(&SuggestResponse {
        reply: outcome.reply,
        context: ContextView::new(outcome.context, state.agent_context_tokens),
    }))
}

/// 4.2 `POST /agent/schedule`
pub async fn schedule(
    State(state): State<AppState>,
    AuthUser(_user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_schedule(state, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_schedule(
    state: AppState,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    let obj = read_object(&headers, body).await?;
    // 5. Fields
    let (request, ids) = parse_schedule_body(&obj).map_err(validation)?;
    // 6. Every place id is in the database
    let places = state.places.places(&ids).await.map_err(store_problem)?;
    let missing: Vec<Value> = ids
        .iter()
        .enumerate()
        .filter(|(_, id)| !places.iter().any(|p| &p.id == *id))
        .map(|(i, _)| field_error(&format!("/placeIds/{i}"), "no place with this id"))
        .collect();
    if !missing.is_empty() {
        return Err(validation(missing));
    }
    // 7. Model configured
    let model = state.model.clone().ok_or_else(not_configured)?;
    // 8. Agent, on the chosen places' menus and travel times
    let menu = state.places.menus(&ids).await.map_err(store_problem)?;
    let travel = state
        .places
        .travel_times(&ids)
        .await
        .map_err(store_problem)?;
    let data = PlaceData::new(places, menu, travel);
    let reply = run::schedule(model.as_ref(), &request, &ids, &data, state.agent_deadline)
        .await
        .map_err(agent_problem)?;
    Ok(json_response(&reply))
}
