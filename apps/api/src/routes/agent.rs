//! `POST /agent/suggest`, `POST /agent/schedule`, `GET /agent/conversations` and
//! `GET /agent/conversations/{id}`: docs/contract/agent.md. The `POST` checks run in the order
//! of its section 2: method (route fallback), sign-in (`AuthUser`), Content-Type, size, JSON,
//! fields, place ids (schedule only), the conversation (6b, 6c), the trip (6d), model configured,
//! then step 8:
//! each saves the user's message (schedule loads menus and travel times first and saves a
//! `selection`), answers `202` and runs the agent in the background. The `GET` checks have their
//! own order: method, sign-in, id, database.
//!
//! Each background turn has a run id (section 4.10): every log line of the turn is inside the
//! `agent_turn` span that carries it, and the turn's trace is saved with it once the reply is,
//! with its plan, its limit and its captured log lines. The SLO of section 4.11 is then checked
//! in a task of its own, so the turn never waits on it; so is the export to Phoenix, when one is set
//! (`observe::phoenix`).

use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    extract::{Path, State, rejection::PathRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{NaiveDate, TimeDelta, Utc};
use serde::Serialize;
use serde_json::{Map, Value, json};
use tracing::Instrument;
use uuid::Uuid;

use crate::{
    AppState,
    agent::{
        conversations::{
            ConversationError, LIST_MAX, MessageKind, NewMessage, Role, StoredMessage, Target,
            title_of,
        },
        llm::ChatModel,
        model::{
            AnswerPair, CandidateView, ChatLine, ConversationListView, ConversationView, PlaceData,
            QuestionView, ScheduleBody, ScheduleReply, SelectionPayload, SuggestAcceptedView,
            SuggestBody, SuggestReply, TripRequest, field_error, parse_conversation_id,
            parse_schedule_body, parse_suggest_body, selection_text,
        },
        prompt_log::{Logged, TurnKind},
        run::{self, AgentError, TurnFailure},
        store::StoreError,
        tools::{Briefing, TRAVELLER_POSTS_READ},
        trace::{RunMeta, Trace, TracedRun, Turn},
        turns::TurnSlot,
    },
    auth::AuthUser,
    itineraries::model::tighten_to_trip,
    logging::TURN_SPAN,
    observe::{
        self,
        phoenix::{Observed, TurnTexts},
    },
    posts::store::{FeedQuery, Filter},
    problem::{Problem, ProblemType},
    trips::{model::Trip, store::StoreError as TripStoreError},
};

/// Section 1: 20 messages of 2000 Vietnamese characters reach about 120 KB.
pub const MAX_BODY_BYTES: usize = 128 * 1024;

/// Sections 4.1 and 4.2: a background turn ends within 120 s in all, on top of the agent's own
/// 90 s of section 4.4, so the web (which waits 130 s) always sees a message.
pub const TURN_TIMEOUT: Duration = Duration::from_secs(120);

/// Asia/Ho_Chi_Minh has no daylight saving time: always UTC+7.
const VIETNAM_OFFSET_HOURS: i64 = 7;

fn json_response<T: Serialize>(status: StatusCode, body: &T) -> Response {
    match serde_json::to_string(body) {
        Ok(text) => (status, [(header::CONTENT_TYPE, "application/json")], text).into_response(),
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

/// The problem type of a failed run, logged once here.
fn agent_error_kind(err: &AgentError) -> ProblemType {
    match err {
        AgentError::Unavailable(why) => {
            tracing::error!(error = %why, "the LLM gateway failed");
            ProblemType::AgentUnavailable
        }
        AgentError::Failed(why) => {
            tracing::warn!(reason = %why, "the agent gave no usable answer");
            ProblemType::AgentFailed
        }
        AgentError::Store(StoreError::Unavailable) => ProblemType::DatabaseUnavailable,
        AgentError::Store(StoreError::Internal(msg)) => {
            tracing::error!(error = %msg, "reading place data failed");
            ProblemType::Internal
        }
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
/// runs so a turn the caller may not save never costs a model call. Returns its messages (none
/// for a new conversation), from which the turn's share of its plan is worked out (section 4.4).
async fn earlier_messages(
    state: &AppState,
    user: Uuid,
    id: Option<Uuid>,
) -> Result<Vec<StoredMessage>, Problem> {
    match id {
        Some(id) => state
            .conversations
            .get(user, id)
            .await
            .map(|c| c.messages)
            .map_err(conversation_problem),
        None => Ok(Vec::new()),
    }
}

/// 6a. A turn of this conversation is still running.
fn turn_in_progress() -> Problem {
    Problem::new(
        ProblemType::TurnInProgress,
        "A turn of this conversation is still running; send again once its reply has arrived.",
    )
}

/// 6a. Holds the conversation's slot for this turn, before anything of it is read, so two
/// posts into one conversation never both get its remaining budget (section 4.4). `None` for a
/// new conversation, which gets its slot once created.
fn claim_turn(
    state: &AppState,
    user: Uuid,
    conversation: Option<Uuid>,
) -> Result<Option<TurnSlot>, Problem> {
    match conversation {
        Some(id) => state
            .agent_turns
            .claim(user, id)
            .map(Some)
            .ok_or_else(turn_in_progress),
        None => Ok(None),
    }
}

fn trip_not_found() -> Problem {
    Problem::new(
        ProblemType::TripNotFound,
        "No trip with this id among the caller's trips.",
    )
}

/// 6d. The turn's trip, when the caller is one of its members now (section 3 "Lượt có nhóm").
async fn member_trip(
    state: &AppState,
    user: Uuid,
    id: Option<Uuid>,
) -> Result<Option<Trip>, Problem> {
    let Some(id) = id else {
        return Ok(None);
    };
    match state.trips.get(user, id).await {
        Ok(trip) => Ok(Some(trip)),
        Err(TripStoreError::Unavailable) => Err(database_unavailable()),
        Err(TripStoreError::Internal(msg)) => {
            tracing::error!(error = %msg, "reading the trip of an agent turn failed");
            Err(Problem::internal())
        }
        // `get` answers only TripNotFound otherwise: no trip of the caller's.
        Err(_) => Err(trip_not_found()),
    }
}

/// The `payload` of the latest `candidates` message; `None` without one.
fn latest_candidates(messages: &[StoredMessage]) -> Option<&Value> {
    messages
        .iter()
        .rev()
        .find(|m| m.kind == MessageKind::Candidates)
        .and_then(|m| m.payload.as_ref())
}

/// Section 4.4: the `toolCalls` and `seconds` an agent message stored; a message stored before
/// they existed, or of a kind that stores none, used nothing.
fn usage_of(m: &StoredMessage) -> (u64, f64) {
    let payload = m.payload.as_ref();
    let tool_calls = payload
        .and_then(|p| p.get("toolCalls"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let seconds = payload
        .and_then(|p| p.get("seconds"))
        .and_then(Value::as_f64)
        .filter(|s| s.is_finite() && *s >= 0.0)
        .unwrap_or(0.0);
    (tool_calls, seconds)
}

/// Section 4.4: an agent message after which the next suggest turn starts a new plan: a
/// `schedule`, a `candidates` (a new offer replaces the old one) or a `question` with
/// `limitReached` (the plan's suggest share was spent).
fn ends_plan(m: &StoredMessage) -> bool {
    match m.kind {
        MessageKind::Schedule | MessageKind::Candidates => true,
        MessageKind::Question => m
            .payload
            .as_ref()
            .and_then(|p| p.get("limitReached"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        _ => false,
    }
}

/// Section 4.4: what the plans of a turn sent now have used, and which plans they are.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PlanUsage {
    /// The plan of a suggest turn: `(tool calls, seconds)`.
    suggest: (u64, f64),
    /// The plan of a schedule turn, the plan of the latest offer.
    schedule: (u64, f64),
    /// Section 4.10 `planSeq` of a suggest turn and of a schedule turn, from 0.
    suggest_seq: u32,
    schedule_seq: u32,
}

/// Section 4.4: what the plan of a suggest turn sent now and the plan of a schedule turn sent
/// now (the plan of the latest offer) have used, as `(tool calls, seconds)`, with their index
/// among the conversation's plans (section 4.10 `planSeq`). An agent message that answers a
/// `selection` belongs to the plan of the latest offer before it; any other belongs to the plan
/// of the suggest turn that made it, and a suggest turn after a message that ends a plan starts
/// a new one.
fn plan_usage(messages: &[StoredMessage]) -> PlanUsage {
    let mut used: Vec<(u64, f64)> = vec![(0, 0.0)];
    let mut current = 0;
    let mut offer = None;
    let mut ended = false;
    let mut after_selection = false;
    for m in messages {
        match m.role {
            Role::User => {
                after_selection = m.kind == MessageKind::Selection;
                if !after_selection && ended {
                    used.push((0, 0.0));
                    current = used.len() - 1;
                    ended = false;
                }
            }
            Role::Assistant => {
                let plan = if after_selection {
                    offer.unwrap_or(current)
                } else {
                    current
                };
                let (calls, seconds) = usage_of(m);
                let entry = &mut used[plan];
                *entry = (entry.0.saturating_add(calls), entry.1 + seconds);
                if m.kind == MessageKind::Candidates {
                    offer = Some(plan);
                }
                ended |= ends_plan(m);
            }
        }
    }
    let seq = |i: usize| u32::try_from(i).unwrap_or(u32::MAX);
    let schedule_plan = offer.unwrap_or(current);
    PlanUsage {
        suggest: if ended { (0, 0.0) } else { used[current] },
        schedule: used[schedule_plan],
        suggest_seq: seq(if ended { used.len() } else { current }),
        schedule_seq: seq(schedule_plan),
    }
}

/// Section 4.4: what a `/agent/suggest` turn has of its plan, and the plan's `planSeq`.
fn suggest_budget(messages: &[StoredMessage], time: Duration) -> (run::Budget, u32) {
    let usage = plan_usage(messages);
    let (calls, seconds) = usage.suggest;
    (
        run::Budget::left_after(time, calls, seconds),
        usage.suggest_seq,
    )
}

/// Section 4.4: what a `/agent/schedule` turn has of the plan of the latest offer, and that
/// plan's `planSeq`; a second schedule turn from the same offer continues that plan.
fn schedule_budget(messages: &[StoredMessage], time: Duration) -> (run::Budget, u32) {
    let usage = plan_usage(messages);
    let (calls, seconds) = usage.schedule;
    (
        run::Budget::left_after(time, calls, seconds),
        usage.schedule_seq,
    )
}

/// The trip the latest offer was made for (section 4.7 `payload.tripId`); `None` without one.
fn offer_trip(messages: &[StoredMessage]) -> Option<Uuid> {
    latest_candidates(messages)
        .and_then(|p| p.get("tripId"))
        .and_then(Value::as_str)
        .and_then(parse_conversation_id)
}

/// The place ids of the latest `candidates` message (section 4.2 step 6c); none without one.
fn latest_offer(messages: &[StoredMessage]) -> HashSet<&str> {
    latest_candidates(messages)
        .and_then(|p| p.get("candidates"))
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|c| c.get("placeId").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default()
}

/// Appends the message that ends a background turn (sections 4.1, 4.2); nobody waits on it, so
/// a failure is only logged. Returns the saved message's id, `None` when it was not saved.
async fn save_quietly(
    state: &AppState,
    user: Uuid,
    target: Target,
    messages: Vec<NewMessage>,
) -> Option<i64> {
    match state.conversations.append(user, target, messages).await {
        Ok(appended) => appended.last_message_id,
        Err(ConversationError::Unavailable) => {
            tracing::warn!("an agent message was not saved: no database");
            None
        }
        Err(ConversationError::NotFound) => {
            tracing::warn!("an agent message was not saved: the conversation is gone");
            None
        }
        Err(ConversationError::Internal(msg)) => {
            tracing::error!(error = %msg, "saving an agent message failed");
            None
        }
    }
}

/// Section 4.10: the span every log line of a background turn is written in.
fn turn_span(run_id: Uuid, conversation: Uuid, turn: Turn) -> tracing::Span {
    tracing::info_span!(
        TURN_SPAN,
        run_id = %run_id,
        conversation_id = %conversation,
        turn = turn.as_str()
    )
}

/// Section 4.10: saves the turn's trace once its message is saved (`message_id`), with the
/// outcome of its `agent run` line, or `timeout` when `agent_turn_timeout` dropped the run; that
/// case gets its own `agent run` line here, since the run never wrote one. The turn's log lines
/// are taken just before the save, so the lines after it stay on stdout only. A failure is a
/// warning; a saved run starts the SLO check of section 4.11.
async fn record_run(
    state: &AppState,
    meta: RunMeta,
    trace: &Trace,
    timed_out: bool,
    message_id: Option<i64>,
    texts: Option<TurnTexts>,
) {
    let summary = trace.summary();
    let outcome = match summary.outcome {
        _ if timed_out => "timeout",
        Some(outcome) => outcome,
        None => "agent-failed",
    };
    if timed_out {
        // The run id as a field too: this line is written by the route after the run was dropped,
        // and must be found by the run's id even where the span context is lost.
        tracing::info!(
            run_id = %meta.run_id,
            endpoint = meta.turn.as_str(),
            tool_calls = summary.tool_calls,
            repair_rounds = summary.repair_rounds,
            model_calls = summary.model_calls,
            elapsed_ms = summary.elapsed_ms,
            outcome,
            "agent run"
        );
    }
    let run_id = meta.run_id;
    let logs = state.run_logs.take(run_id);
    let run = TracedRun::finished(meta, summary, outcome, message_id, logs);
    if let Some(phoenix) = state.phoenix.clone() {
        let run = run.clone();
        tokio::spawn(async move { phoenix.export(run, texts).await }.in_current_span());
    }
    if let Err(e) = state.traces.record(run).await {
        tracing::warn!(error = ?e, "the trace of an agent turn was not saved");
        return;
    }
    tokio::spawn(
        observe::check_slo(
            state.traces.clone(),
            state.notifier.clone(),
            state.slo,
            (state.clock)(),
            run_id,
        )
        .in_current_span(),
    );
}

fn payload<T: Serialize>(value: &T) -> Option<Value> {
    serde_json::to_value(value)
        .map_err(|err| tracing::error!(%err, "encoding a chat payload failed"))
        .ok()
}

/// Section 4.7 `payload` of a `question` message.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QuestionPayload<'a> {
    questions: &'a [QuestionView],
    /// Section 4.1: present, and `true`, only on the question that ends a spent plan (4.4).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    limit_reached: bool,
    /// Section 4.1: what the turn used of the plan's limits; the next turns have the rest.
    tool_calls: usize,
    seconds: f64,
}

/// Section 4.7 `payload` of a `candidates` message.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CandidatesPayload<'a> {
    request: &'a TripRequest,
    candidates: &'a [CandidateView],
    warnings: &'a [String],
    /// Section 4.1: a tool call was refused past the suggest share, or the deadline hit.
    limit_reached: bool,
    /// Section 4.1: what the turn used of the plan's limits; 4.2 starts from what is left.
    tool_calls: usize,
    seconds: f64,
    /// The group of the turn; absent without one.
    #[serde(rename = "tripId", skip_serializing_if = "Option::is_none")]
    trip_id: Option<Uuid>,
}

/// The user's last message (with its `answers`), as section 4.7 stores it.
fn user_message(text: &str, answers: Option<&[AnswerPair]>) -> Option<NewMessage> {
    Some(match answers {
        Some(pairs) => NewMessage {
            role: Role::User,
            kind: MessageKind::Answers,
            text: text.to_string(),
            payload: Some(payload(&pairs)?),
            context_tokens: None,
        },
        None => NewMessage {
            role: Role::User,
            kind: MessageKind::Text,
            text: text.to_string(),
            payload: None,
            context_tokens: None,
        },
    })
}

/// The agent's reply, as section 4.7 stores it, with the context and the part of the plan's
/// limits the turn used, and its trip.
fn reply_message(outcome: &run::SuggestOutcome, trip_id: Option<Uuid>) -> Option<NewMessage> {
    let message = match &outcome.reply {
        SuggestReply::Question {
            text,
            questions,
            limit_reached,
        } => NewMessage::assistant(
            MessageKind::Question,
            text,
            payload(&QuestionPayload {
                questions,
                limit_reached: *limit_reached,
                tool_calls: outcome.tool_calls,
                seconds: outcome.seconds,
            })?,
        ),
        SuggestReply::Candidates {
            text,
            request,
            candidates,
            warnings,
            limit_reached,
        } => NewMessage::assistant(
            MessageKind::Candidates,
            text,
            payload(&CandidatesPayload {
                request,
                candidates,
                warnings,
                limit_reached: *limit_reached,
                tool_calls: outcome.tool_calls,
                seconds: outcome.seconds,
                trip_id,
            })?,
        ),
    };
    Some(message.with_context_tokens(outcome.context))
}

/// Sections 4.1 and 4.2: the `error` message that ends a background turn without an answer;
/// its `payload` is the section 4.7 `{ type, status, toolCalls, seconds, repairRounds,
/// violationsBlocked }`: `toolCalls` and `seconds` are what the turn used of the plan, which
/// count toward it (section 4.4); the last two are the repairs made before the failure.
fn error_message(
    kind: ProblemType,
    tool_calls: usize,
    seconds: f64,
    repair_rounds: usize,
    violations_blocked: &[&str],
) -> NewMessage {
    let text = match kind {
        ProblemType::AgentFailed => "Agent chưa trả lời được, bạn thử lại nhé.",
        ProblemType::AgentUnavailable => "Agent đang tạm nghỉ, bạn thử lại sau ít phút nhé.",
        ProblemType::DatabaseUnavailable => "Chưa đọc được dữ liệu, bạn thử lại sau nhé.",
        _ => "Máy chủ gặp lỗi, bạn thử lại sau nhé.",
    };
    let body = json!({
        "type": kind.slug(),
        "status": kind.status().as_u16(),
        "toolCalls": tool_calls,
        "seconds": seconds,
        "repairRounds": repair_rounds,
        "violationsBlocked": violations_blocked,
    });
    NewMessage::assistant(MessageKind::Error, text, body)
}

/// What a turn used when it is known only as a whole: past `agent_turn_timeout` it is every tool
/// call the turn could still make and the time it ran (section 4.1 `error`).
#[derive(Clone, Copy)]
struct TimedOut {
    tool_calls: usize,
    started: tokio::time::Instant,
}

/// The one assistant message that ends a background turn: the reply, or an `error` for a failed
/// run, a reply that cannot be encoded, or a turn past `agent_turn_timeout` (`agent-failed`).
/// An `error` stores what the turn used (section 4.1).
fn turn_message<T>(
    outcome: Result<Result<T, TurnFailure>, tokio::time::error::Elapsed>,
    reply: impl FnOnce(T) -> Option<NewMessage>,
    timed_out: TimedOut,
) -> NewMessage {
    match outcome {
        Ok(Ok(done)) => reply(done).unwrap_or_else(|| {
            error_message(
                ProblemType::Internal,
                0,
                run::seconds_used(timed_out.started.elapsed()),
                0,
                &[],
            )
        }),
        Ok(Err(failure)) => error_message(
            agent_error_kind(&failure.error),
            failure.tool_calls,
            failure.seconds,
            failure.repair_rounds,
            &failure.violations_blocked,
        ),
        Err(_) => {
            tracing::warn!("the background agent turn reached its time limit");
            error_message(
                ProblemType::AgentFailed,
                timed_out.tool_calls,
                run::seconds_used(timed_out.started.elapsed()),
                0,
                &[],
            )
        }
    }
}

fn today_in_vietnam() -> NaiveDate {
    (Utc::now() + TimeDelta::hours(VIETNAM_OFFSET_HOURS)).date_naive()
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
        trip_id,
    } = parse_suggest_body(&obj).map_err(validation)?;
    // 6a. One turn at a time per conversation, held before its messages are read.
    let mut slot = claim_turn(&state, user, conversation_id)?;
    // 6b. The conversation is the caller's; its messages tell what the plan has left (4.4).
    let earlier = earlier_messages(&state, user, conversation_id).await?;
    let (budget, plan_seq) = suggest_budget(&earlier, state.agent_deadline);
    // 6d. The trip is one of the caller's: its size, total and caps replace the model's.
    let trip = member_trip(&state, user, trip_id).await?;
    // 7. Model configured
    let model = state.model.clone().ok_or_else(not_configured)?;
    // 8. Save the user's message: the reply reaches the web only through the database, so a
    // turn that cannot be saved never runs the model.
    let last = lines.last().map(|l| l.text.as_str()).unwrap_or_default();
    let message = user_message(last, answers.as_deref()).ok_or_else(Problem::internal)?;
    let target = match conversation_id {
        Some(id) => Target::Existing(id),
        None => Target::New {
            title: title_of(last),
        },
    };
    let appended = state
        .conversations
        .append(user, target, vec![message])
        .await
        .map_err(conversation_problem)?;
    let Some(message_id) = appended.last_message_id else {
        tracing::error!("saving the user's message returned no message id");
        return Err(Problem::internal());
    };
    // 6a. A new conversation holds its slot from before the `202` that names it.
    if slot.is_none() {
        slot = state.agent_turns.claim(user, appended.conversation_id);
    }
    // Saved: `202`; the agent runs in the background and ends with one assistant message.
    let accepted = SuggestAcceptedView::new(
        appended.conversation_id,
        message_id,
        state.agent_context_tokens,
    );
    let run_id = Uuid::new_v4();
    let span = turn_span(run_id, appended.conversation_id, Turn::Suggest);
    tokio::spawn(
        run_turn(
            state,
            model,
            user,
            appended.conversation_id,
            SuggestJob {
                run_id,
                plan_seq,
                lines,
                trip,
                budget,
                slot,
            },
        )
        .instrument(span),
    );
    Ok(json_response(StatusCode::ACCEPTED, &accepted))
}

/// Section 4.4: what `get_profile` and `get_weather` answer from, read once before the agent
/// runs. Neither failing stops the turn: the tool then tells the model it has nothing.
async fn briefing(state: &AppState, user: Uuid) -> Briefing {
    let (profile, weather) = tokio::join!(state.travel_profiles.get(user), state.outlook());
    let interests = match profile {
        Ok(p) => Some(p.interests),
        Err(e) => {
            tracing::warn!(error = ?e, "the travel profile could not be read for the agent");
            None
        }
    };
    Briefing {
        interests,
        weather,
        ..Briefing::default()
    }
}

/// The places travellers posted about lately, for the suggest turn: the newest posts of the
/// feed, counted by `agent::tools::traveller_posts`, which drops every promotional post. A feed
/// that cannot be read leaves the count empty; the turn goes on without it.
async fn traveller_posts(state: &AppState) -> BTreeMap<String, u32> {
    let query = FeedQuery {
        filter: Filter::All,
        before: None,
        limit: TRAVELLER_POSTS_READ,
    };
    match state.posts.feed(None, query).await {
        Ok(posts) => crate::agent::tools::traveller_posts(&posts),
        Err(e) => {
            tracing::warn!(error = ?e, "the post feed could not be read for the agent");
            BTreeMap::new()
        }
    }
}

/// What the background suggest turn works on, all read before the `202`.
struct SuggestJob {
    /// Section 4.10.
    run_id: Uuid,
    plan_seq: u32,
    lines: Vec<ChatLine>,
    trip: Option<Trip>,
    /// What the plan's earlier turns left of its limits (section 4.4).
    budget: run::Budget,
    /// The conversation's slot (section 2 step 6a), freed once the reply is saved.
    slot: Option<TurnSlot>,
}

/// Section 4.1: runs the agent within `agent_turn_timeout` and appends exactly one assistant
/// message, the reply or an `error`. Nobody waits on this task, so a failed write is only logged.
async fn run_turn(
    state: AppState,
    model: Arc<dyn ChatModel>,
    user: Uuid,
    conversation: Uuid,
    SuggestJob {
        run_id,
        plan_seq,
        lines,
        trip,
        budget,
        slot,
    }: SuggestJob,
) {
    let trace = Trace::new();
    let meta = RunMeta {
        run_id,
        conversation_id: conversation,
        user_id: user,
        turn: Turn::Suggest,
        started_at: Utc::now(),
        model: state.model_name.clone(),
        plan_seq,
    };
    let timed_out = TimedOut {
        tool_calls: budget.for_suggest().tool_calls.min(run::SUGGEST_TOOL_CALLS),
        started: tokio::time::Instant::now(),
    };
    let mut briefing = briefing(&state, user).await;
    briefing.traveller_posts = traveller_posts(&state).await;
    // Section 4.9: every request of the turn goes through the prompt log, if one is set.
    let model = Logged::new(
        model.as_ref(),
        state.prompt_log.as_deref(),
        TurnKind::Suggest,
        conversation.to_string(),
    );
    let texts = state
        .phoenix
        .as_ref()
        .and_then(|p| p.texts(|| lines.last().map(|l| l.text.clone()).unwrap_or_default()));
    let model = Observed::new(&model, texts.clone());
    let sources = run::SuggestSources {
        store: state.places.as_ref(),
        briefing: &briefing,
        trip: trip.as_ref(),
    };
    let run = run::suggest_traced(
        &model,
        sources,
        &lines,
        today_in_vietnam(),
        budget,
        state.agent_planner,
        trace.clone(),
    );
    let outcome = tokio::time::timeout(state.agent_turn_timeout, run).await;
    let past_timeout = outcome.is_err();
    let trip_id = trip.map(|t| t.id);
    let message = turn_message(outcome, |o| reply_message(&o, trip_id), timed_out);
    if let Some(texts) = &texts {
        texts.set_output(&message.text);
    }
    let message_id =
        save_quietly(&state, user, Target::Existing(conversation), vec![message]).await;
    record_run(&state, meta, &trace, past_timeout, message_id, texts).await;
    // Saved: the conversation takes its next turn (section 2 step 6a).
    drop(slot);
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
    let ScheduleBody {
        mut request,
        place_ids: ids,
        pinned_ids,
        dropped_ids,
        conversation_id,
        trip_id,
    } = parse_schedule_body(&obj).map_err(validation)?;
    // 6. Every place id is in the database
    let places = state.places.places(&ids).await.map_err(store_problem)?;
    let mut names = Vec::with_capacity(ids.len());
    let mut missing = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        match places.iter().find(|p| &p.id == id) {
            Some(p) => names.push(p.name.as_str()),
            None => missing.push(field_error(
                &format!("/placeIds/{i}"),
                "no place with this id",
            )),
        }
    }
    if !missing.is_empty() {
        return Err(validation(missing));
    }
    // 6a. One turn at a time per conversation, held before its messages are read.
    let slot = claim_turn(&state, user, Some(conversation_id))?;
    // 6b. The conversation is the caller's
    let conversation = state
        .conversations
        .get(user, conversation_id)
        .await
        .map_err(conversation_problem)?;
    // 6c. Only places the agent offered in the conversation's latest `candidates` message:
    // confirmation 1 picks among them, and a request sent straight here cannot skip it.
    let offered = latest_offer(&conversation.messages);
    let mut not_offered: Vec<_> = ids
        .iter()
        .enumerate()
        .filter(|(_, id)| !offered.contains(id.as_str()))
        .map(|(i, _)| {
            field_error(
                &format!("/placeIds/{i}"),
                "not among the places the agent offered in this conversation",
            )
        })
        .collect();
    // The offer's trip binds the turn: a body cannot move it to another group.
    let offer_trip = offer_trip(&conversation.messages);
    // Section 4.4: the plan's limits are shared with its earlier turns.
    let (budget, plan_seq) = schedule_budget(&conversation.messages, state.agent_deadline);
    if let (Some(offer), Some(sent)) = (offer_trip, trip_id)
        && offer != sent
    {
        not_offered.push(field_error(
            "/tripId",
            "must be the trip of the conversation's latest offer",
        ));
    }
    if !not_offered.is_empty() {
        return Err(validation(not_offered));
    }
    // 6d. The turn's trip is one of the caller's now: its size, total and caps replace the
    // body's before the agent is briefed, so the tools and the rules use the group's amounts.
    if let Some(trip) = member_trip(&state, user, offer_trip.or(trip_id)).await? {
        tighten_to_trip(&mut request, &trip);
    }
    // 7. Model configured
    let model = state.model.clone().ok_or_else(not_configured)?;
    // 8. The chosen places' menus and travel times, then the `selection` message: the schedule
    // reaches the web only through the database, so a turn that cannot be saved never runs.
    let menu = state.places.menus(&ids).await.map_err(store_problem)?;
    let travel = state
        .places
        .travel_times(&ids)
        .await
        .map_err(store_problem)?;
    let selection = SelectionPayload {
        place_ids: &ids,
        pinned_ids: &pinned_ids,
        dropped_ids: &dropped_ids,
    };
    let message = NewMessage {
        role: Role::User,
        kind: MessageKind::Selection,
        text: selection_text(&names, pinned_ids.len(), dropped_ids.len()),
        payload: Some(payload(&selection).ok_or_else(Problem::internal)?),
        context_tokens: None,
    };
    let appended = state
        .conversations
        .append(user, Target::Existing(conversation_id), vec![message])
        .await
        .map_err(conversation_problem)?;
    let Some(message_id) = appended.last_message_id else {
        tracing::error!("saving the selection returned no message id");
        return Err(Problem::internal());
    };
    // Saved: `202`; the agent schedules in the background and ends with one assistant message.
    let accepted = SuggestAcceptedView::new(
        appended.conversation_id,
        message_id,
        state.agent_context_tokens,
    );
    let data = PlaceData::new(places, menu, travel);
    let run_id = Uuid::new_v4();
    let span = turn_span(run_id, appended.conversation_id, Turn::Schedule);
    tokio::spawn(
        run_schedule_turn(
            state,
            model,
            user,
            appended.conversation_id,
            ScheduleJob {
                run_id,
                plan_seq,
                request,
                ids,
                pinned: pinned_ids,
                data,
                budget,
                slot,
            },
        )
        .instrument(span),
    );
    Ok(json_response(StatusCode::ACCEPTED, &accepted))
}

/// What the background schedule turn works on, all read before the `202`.
struct ScheduleJob {
    /// Section 4.10.
    run_id: Uuid,
    plan_seq: u32,
    request: TripRequest,
    ids: Vec<String>,
    pinned: Vec<String>,
    data: PlaceData,
    /// What the plan's earlier turns left of its limits (section 4.4).
    budget: run::Budget,
    /// The conversation's slot (section 2 step 6a), freed once the reply is saved.
    slot: Option<TurnSlot>,
}

/// Section 4.2: runs the schedule agent within `agent_turn_timeout` and appends exactly one
/// assistant message, the `schedule` or an `error`.
async fn run_schedule_turn(
    state: AppState,
    model: Arc<dyn ChatModel>,
    user: Uuid,
    conversation: Uuid,
    job: ScheduleJob,
) {
    let trace = Trace::new();
    let meta = RunMeta {
        run_id: job.run_id,
        conversation_id: conversation,
        user_id: user,
        turn: Turn::Schedule,
        started_at: Utc::now(),
        model: state.model_name.clone(),
        plan_seq: job.plan_seq,
    };
    let timed_out = TimedOut {
        tool_calls: job.budget.tool_calls.min(run::MAX_TOOL_CALLS),
        started: tokio::time::Instant::now(),
    };
    let mut briefing = briefing(&state, user).await;
    // Section 4.5 "Ngày lễ": the trip day's holiday, beyond the forecast too.
    briefing.holiday = state.holiday_on(&job.request.day).await;
    // Section 4.9: every request of the turn goes through the prompt log, if one is set.
    let model = Logged::new(
        model.as_ref(),
        state.prompt_log.as_deref(),
        TurnKind::Schedule,
        conversation.to_string(),
    );
    let texts = state.phoenix.as_ref().and_then(|p| {
        p.texts(|| {
            json!({ "request": job.request, "placeIds": job.ids, "pinnedIds": job.pinned })
                .to_string()
        })
    });
    let model = Observed::new(&model, texts.clone());
    let turn = run::ScheduleTurn {
        request: &job.request,
        ids: &job.ids,
        pinned: &job.pinned,
        data: &job.data,
        budget: job.budget,
        briefing: &briefing,
    };
    let run = run::schedule_traced(&model, turn, trace.clone());
    let outcome = tokio::time::timeout(state.agent_turn_timeout, run).await;
    let past_timeout = outcome.is_err();
    let message = turn_message(outcome, |reply| schedule_message(&reply), timed_out);
    if let Some(texts) = &texts {
        texts.set_output(&message.text);
    }
    let message_id =
        save_quietly(&state, user, Target::Existing(conversation), vec![message]).await;
    record_run(&state, meta, &trace, past_timeout, message_id, texts).await;
    // Saved: the conversation takes its next turn (section 2 step 6a).
    drop(job.slot);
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
        Ok(list) => json_response(StatusCode::OK, &ConversationListView::new(&list)),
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
        Ok(c) => json_response(StatusCode::OK, &ConversationView::new(&c)),
        Err(e) => conversation_problem(e).into_response(),
    }
}
