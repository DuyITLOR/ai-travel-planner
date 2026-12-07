//! `POST /agent/suggest`, `POST /agent/schedule`, `GET /agent/conversations` and
//! `GET /agent/conversations/{id}`: docs/contract/agent.md. The `POST` checks run in the order
//! of its section 2: method (route fallback), sign-in (`AuthUser`), Content-Type, size, JSON,
//! fields, place ids (schedule only), the conversation (6b), model configured, then the agent.
//! The `GET` checks have their own order: method, sign-in, id, database.

use axum::{
    body::{Body, to_bytes},
    extract::{Path, State, rejection::PathRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{TimeDelta, Utc};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::{
    AppState,
    agent::{
        conversations::{
            ConversationError, LIST_MAX, MessageKind, NewMessage, Role, Target, title_of,
        },
        model::{
            AnswerPair, CandidateView, ContextView, ConversationListView, ConversationView,
            PlaceData, QuestionView, ScheduleReply, SuggestBody, SuggestReply, SuggestResponse,
            TripRequest, field_error, parse_conversation_id, parse_schedule_body,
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

fn database_unavailable() -> Problem {
    Problem::new(
        ProblemType::DatabaseUnavailable,
        "The database is not available right now. Try again later.",
    )
}

fn store_problem(err: StoreError) -> Problem {
    match err {
        StoreError::Unavailable => database_unavailable(),
        StoreError::Internal(msg) => {
            tracing::error!(error = %msg, "reading place data failed");
            Problem::internal()
        }
    }
}

/// One body for a conversation that does not exist, is someone else's or has a malformed id.
fn conversation_not_found() -> Problem {
    Problem::new(
        ProblemType::ConversationNotFound,
        "You have no conversation with this id.",
    )
}

fn conversation_problem(err: ConversationError) -> Problem {
    match err {
        ConversationError::NotFound => conversation_not_found(),
        ConversationError::Unavailable => database_unavailable(),
        ConversationError::Internal(msg) => {
            tracing::error!(error = %msg, "reading the chat history failed");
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

/// 6b. A `conversationId` must be one of the caller's conversations, checked before the model
/// runs so a turn the caller may not save never costs a model call.
async fn check_conversation(state: &AppState, user: Uuid, id: Option<Uuid>) -> Result<(), Problem> {
    match id {
        Some(id) => state
            .conversations
            .check(user, id)
            .await
            .map_err(conversation_problem),
        None => Ok(()),
    }
}

/// Saves one turn. Section 4.3: saving never turns a `200` into an error, so a failure is only
/// logged and answered as `None`.
async fn save(
    state: &AppState,
    user: Uuid,
    target: Target,
    messages: Vec<NewMessage>,
) -> Option<Uuid> {
    match state.conversations.append(user, target, messages).await {
        Ok(id) => Some(id),
        Err(ConversationError::Unavailable) => {
            tracing::warn!("the agent turn was not saved: no database");
            None
        }
        Err(ConversationError::NotFound) => {
            tracing::warn!("the agent turn was not saved: the conversation is gone");
            None
        }
        Err(ConversationError::Internal(msg)) => {
            tracing::error!(error = %msg, "saving the agent turn failed");
            None
        }
    }
}

fn payload<T: Serialize>(value: &T) -> Option<Value> {
    serde_json::to_value(value)
        .map_err(|err| tracing::error!(%err, "encoding a chat payload failed"))
        .ok()
}

/// Section 4.7 `payload` of a `question` message.
#[derive(Serialize)]
struct QuestionPayload<'a> {
    questions: &'a [QuestionView],
}

/// Section 4.7 `payload` of a `candidates` message.
#[derive(Serialize)]
struct CandidatesPayload<'a> {
    request: &'a TripRequest,
    candidates: &'a [CandidateView],
    warnings: &'a [String],
}

/// The user's last message (with its `answers`) and the reply, as section 4.7 stores them.
fn suggest_turn(
    text: &str,
    answers: Option<&[AnswerPair]>,
    reply: &SuggestReply,
) -> Option<Vec<NewMessage>> {
    let user = match answers {
        Some(pairs) => NewMessage {
            role: Role::User,
            kind: MessageKind::Answers,
            text: text.to_string(),
            payload: Some(payload(&pairs)?),
        },
        None => NewMessage {
            role: Role::User,
            kind: MessageKind::Text,
            text: text.to_string(),
            payload: None,
        },
    };
    let assistant = match reply {
        SuggestReply::Question { text, questions } => NewMessage::assistant(
            MessageKind::Question,
            text,
            payload(&QuestionPayload { questions })?,
        ),
        SuggestReply::Candidates {
            text,
            request,
            candidates,
            warnings,
        } => NewMessage::assistant(
            MessageKind::Candidates,
            text,
            payload(&CandidatesPayload {
                request,
                candidates,
                warnings,
            })?,
        ),
    };
    Some(vec![user, assistant])
}

/// 4.1 `POST /agent/suggest`
pub async fn suggest(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_suggest(state, user, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_suggest(
    state: AppState,
    user: Uuid,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    let obj = read_object(&headers, body).await?;
    // 5. Fields
    let SuggestBody {
        lines,
        conversation_id,
        answers,
    } = parse_suggest_body(&obj).map_err(validation)?;
    // 6b. The conversation is the caller's
    check_conversation(&state, user, conversation_id).await?;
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

    // Section 4.1: the last message, which the rules make the user's, and the reply.
    let last = lines.last().map(|l| l.text.as_str()).unwrap_or_default();
    let saved = match suggest_turn(last, answers.as_deref(), &outcome.reply) {
        Some(messages) => {
            let target = match conversation_id {
                Some(id) => Target::Existing(id),
                None => Target::New {
                    title: title_of(last),
                },
            };
            save(&state, user, target, messages).await
        }
        None => None,
    };
    Ok(json_response(&SuggestResponse {
        reply: outcome.reply,
        context: ContextView::new(outcome.context, state.agent_context_tokens),
        conversation_id: saved,
    }))
}

/// 4.2 `POST /agent/schedule`
pub async fn schedule(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_schedule(state, user, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_schedule(
    state: AppState,
    user: Uuid,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    let obj = read_object(&headers, body).await?;
    // 5. Fields
    let body = parse_schedule_body(&obj).map_err(validation)?;
    let ids = &body.place_ids;
    // 6. Every place id is in the database
    let places = state.places.places(ids).await.map_err(store_problem)?;
    let missing: Vec<Value> = ids
        .iter()
        .enumerate()
        .filter(|(_, id)| !places.iter().any(|p| &p.id == *id))
        .map(|(i, _)| field_error(&format!("/placeIds/{i}"), "no place with this id"))
        .collect();
    if !missing.is_empty() {
        return Err(validation(missing));
    }
    // 6b. The conversation is the caller's
    check_conversation(&state, user, body.conversation_id).await?;
    // 7. Model configured
    let model = state.model.clone().ok_or_else(not_configured)?;
    // 8. Agent, on the chosen places' menus and travel times
    let menu = state.places.menus(ids).await.map_err(store_problem)?;
    let travel = state
        .places
        .travel_times(ids)
        .await
        .map_err(store_problem)?;
    let data = PlaceData::new(places, menu, travel);
    let reply = run::schedule(
        model.as_ref(),
        &body.request,
        ids,
        &data,
        state.agent_deadline,
    )
    .await
    .map_err(agent_problem)?;

    // Section 4.2: saved only into a conversation the client named; the response is unchanged.
    if let Some(id) = body.conversation_id
        && let Some(message) = schedule_message(&reply)
    {
        save(&state, user, Target::Existing(id), vec![message]).await;
    }
    Ok(json_response(&reply))
}

fn schedule_message(reply: &ScheduleReply) -> Option<NewMessage> {
    Some(NewMessage::assistant(
        MessageKind::Schedule,
        &reply.text,
        payload(reply)?,
    ))
}

/// 4.6 `GET /agent/conversations`
pub async fn conversations(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    // 3. Database
    match state.conversations.list(user, LIST_MAX).await {
        Ok(list) => json_response(&ConversationListView::new(&list)),
        Err(e) => conversation_problem(e).into_response(),
    }
}

/// 4.7 `GET /agent/conversations/{id}`
pub async fn conversation(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    // 2. A hyphenated uuid; any other shape is the same 404 as an unknown id
    let Some(id) = path.ok().and_then(|Path(id)| parse_conversation_id(&id)) else {
        return conversation_not_found().into_response();
    };
    // 2, 3. The caller's conversation, from a database that answers
    match state.conversations.get(user, id).await {
        Ok(c) => json_response(&ConversationView::new(&c)),
        Err(e) => conversation_problem(e).into_response(),
    }
}
