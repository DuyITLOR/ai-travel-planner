//! Contract tests for `/agent/suggest`, `/agent/schedule` and the chat history, following
//! docs/contract/agent.md. Section numbers in the test names point at that file (`s2_<step>` is a
//! numbered check of section 2). Places come from the real data set (`data/*.json`) in an
//! `InMemoryPlaceStore`, the history is an `InMemoryConversationStore`, the model is a scripted
//! fake and tokens are signed with a test secret: no network, no database, no LLM.
//!
//! `/agent/suggest` answers `202` and leaves its reply in the conversation (section 4.1): `turn`
//! reads the conversation in a bounded loop until that message is there, never one fixed sleep.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use tokio::sync::Notify;

use atp_api::{
    AppState,
    agent::{
        conversations::{InMemoryConversationStore, MessageKind, Mode, NewMessage, Role},
        llm::{
            ChatModel, GatewayModel, MAX_ANSWER_BYTES, Message, ModelError, ModelFuture, Reply,
            ToolCall, ToolChoice, Usage, parse_reply, read_capped, request_body, request_body_with,
        },
        model::{MenuItem, Place, TravelTime, selection_text},
        run::NEUTRAL_REASON,
        store::{InMemoryPlaceStore, PlaceQuery, PlaceStore, StoreError, StoreFuture},
    },
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::{Config, LlmGatewayConfig},
    db::Db,
    problem::{ProblemType, TYPE_BASE},
    trips::{
        model::NewTrip,
        store::{InMemoryTripStore, TripStore},
    },
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Request, StatusCode},
};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde::Deserialize;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

// ---------- fixture: real data ----------

const SECRET: &str = "agent-contract-test-secret-not-a-real-one";
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);

/// p002 is closed on Mondays; p098 is open 14:00–26:00.
const FIXTURE_IDS: [&str; 6] = ["p001", "p002", "p091", "p098", "p126", "p130"];

fn data_file(name: &str) -> String {
    let path = format!("{}/../../data/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[derive(Deserialize)]
struct Matrix {
    place_ids: Vec<String>,
    minutes: Vec<Vec<i64>>,
}

fn store() -> InMemoryPlaceStore {
    static STORE: OnceLock<InMemoryPlaceStore> = OnceLock::new();
    STORE
        .get_or_init(|| {
            let keep = |id: &str| FIXTURE_IDS.contains(&id);
            let places: Vec<Place> = serde_json::from_str(&data_file("places.json")).unwrap();
            let menu: Vec<MenuItem> = serde_json::from_str(&data_file("menu_items.json")).unwrap();
            let matrix: Matrix =
                serde_json::from_str(&data_file("travel_time_matrix.json")).unwrap();
            let mut travel = Vec::new();
            for (i, from) in matrix.place_ids.iter().enumerate() {
                for (j, to) in matrix.place_ids.iter().enumerate() {
                    if keep(from) && keep(to) {
                        travel.push(TravelTime {
                            from_place_id: from.clone(),
                            to_place_id: to.clone(),
                            minutes: matrix.minutes[i][j],
                        });
                    }
                }
            }
            InMemoryPlaceStore {
                places: places.into_iter().filter(|p| keep(&p.id)).collect(),
                menu: menu.into_iter().filter(|m| keep(&m.place_id)).collect(),
                travel,
                unavailable: false,
            }
        })
        .clone()
}

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

/// LINH's conversation in every `base_state`, so a 4.2 body can name one (`conversationId` is
/// required) without a suggest turn first.
const CONVERSATION: Uuid = Uuid::from_u128(0x3c2d_1e0f_9a8b_4c7d_8e6f_5a4b_3c2d_1e0f);

/// LINH's conversations for step 6c of section 4.2: the latest offer held only p001 and p091;
/// no offer yet; an older offer of p126, then a newer one without it.
const NARROW: Uuid = Uuid::from_u128(0x3c2d_1e0f_9a8b_4c7d_8e6f_5a4b_3c2d_1e10);
const NO_OFFER: Uuid = Uuid::from_u128(0x3c2d_1e0f_9a8b_4c7d_8e6f_5a4b_3c2d_1e11);
const TWO_OFFERS: Uuid = Uuid::from_u128(0x3c2d_1e0f_9a8b_4c7d_8e6f_5a4b_3c2d_1e12);

/// The agent's `candidates` message (section 4.1) offering `ids`.
fn offer(ids: &[&str]) -> NewMessage {
    let candidates: Vec<Value> = ids
        .iter()
        .map(|id| json!({ "placeId": id, "name": id, "score": 80, "reason": "Hợp sở thích." }))
        .collect();
    NewMessage {
        role: Role::Assistant,
        kind: MessageKind::Candidates,
        text: "Đây là các điểm hợp nhất.".into(),
        payload: Some(
            json!({ "request": trip("2026-12-05"), "candidates": candidates, "warnings": [] }),
        ),
        context_tokens: None,
    }
}

/// A history store in `mode` that already holds LINH's `CONVERSATION`, where the agent offered
/// every fixture place (step 6c), and the three conversations above.
fn seeded_history(mode: Mode) -> Arc<InMemoryConversationStore> {
    Arc::new(seeded_store(mode))
}

fn seeded_store(mode: Mode) -> InMemoryConversationStore {
    InMemoryConversationStore::new(mode)
        .with_conversation(LINH, CONVERSATION, "Mai đi bảo tàng")
        .with_message(LINH, CONVERSATION, offer(&FIXTURE_IDS))
        .with_conversation(LINH, NARROW, "Hai điểm")
        .with_message(LINH, NARROW, offer(&["p001", "p091"]))
        .with_conversation(LINH, NO_OFFER, "Chưa có đề xuất")
        .with_conversation(LINH, TWO_OFFERS, "Hai lần đề xuất")
        .with_message(LINH, TWO_OFFERS, offer(&["p001", "p126"]))
        .with_message(LINH, TWO_OFFERS, offer(&["p001", "p091"]))
}

/// Places from the data set, a working in-memory history holding `CONVERSATION`, no model.
fn base_state() -> AppState {
    AppState::new(Db::disabled())
        .with_places(Arc::new(store()))
        .with_auth(JwtVerifier::new(Some(SECRET)))
        .with_conversations(seeded_history(Mode::Working))
}

fn app_with(model: &Arc<Scripted>) -> Router {
    build_app(&config(), base_state().with_model(model.clone()))
}

fn token(user: Uuid) -> String {
    let exp = chrono::Utc::now().timestamp() + 3600;
    encode(
        &Header::default(),
        &json!({ "sub": user, "aud": AUDIENCE, "exp": exp, "role": "authenticated" }),
        &EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
    )
    .unwrap()
}

// ---------- the scripted model ----------

enum Step {
    Answer(Reply),
    Fail(ModelError),
    /// Never answers, like a gateway that hangs.
    Hang,
    /// Answers once the test lets it through the `Notify`.
    Gated(Arc<Notify>, Reply),
    /// Answers after this long, like a slow model.
    Slow(Duration, Reply),
}

/// Plays its steps in order, then `fallback` forever; records every request.
struct Scripted {
    steps: Mutex<VecDeque<Step>>,
    fallback: Option<Reply>,
    seen: Mutex<Vec<Vec<Message>>>,
    choices: Mutex<Vec<ToolChoice>>,
}

impl Scripted {
    fn new(steps: Vec<Step>) -> Arc<Self> {
        Self::with_fallback(steps, None)
    }

    fn with_fallback(steps: Vec<Step>, fallback: Option<Reply>) -> Arc<Self> {
        Arc::new(Self {
            steps: Mutex::new(steps.into()),
            fallback,
            seen: Mutex::new(Vec::new()),
            choices: Mutex::new(Vec::new()),
        })
    }

    fn calls(&self) -> usize {
        self.seen.lock().unwrap().len()
    }

    fn request(&self, n: usize) -> Vec<Message> {
        self.seen.lock().unwrap()[n].clone()
    }

    fn choice(&self, n: usize) -> ToolChoice {
        self.choices.lock().unwrap()[n]
    }
}

impl ChatModel for Scripted {
    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        _tools: &'a [Value],
        choice: ToolChoice,
        _timeout: Duration,
    ) -> ModelFuture<'a> {
        self.seen.lock().unwrap().push(messages.to_vec());
        self.choices.lock().unwrap().push(choice);
        let step = self.steps.lock().unwrap().pop_front();
        match step {
            Some(Step::Answer(r)) => Box::pin(std::future::ready(Ok(r))),
            Some(Step::Fail(e)) => Box::pin(std::future::ready(Err(e))),
            Some(Step::Hang) => Box::pin(std::future::pending()),
            Some(Step::Gated(gate, r)) => Box::pin(async move {
                gate.notified().await;
                Ok(r)
            }),
            Some(Step::Slow(after, r)) => Box::pin(async move {
                tokio::time::sleep(after).await;
                Ok(r)
            }),
            None => match &self.fallback {
                Some(r) => Box::pin(std::future::ready(Ok(r.clone()))),
                None => panic!("the script ran out after {} calls", self.calls()),
            },
        }
    }
}

fn say(v: Value) -> Reply {
    Reply {
        content: Some(v.to_string()),
        tool_calls: vec![],
        usage: None,
    }
}

fn says(v: Value) -> Step {
    Step::Answer(say(v))
}

fn tool(name: &str, args: Value) -> Reply {
    Reply {
        content: None,
        tool_calls: vec![ToolCall {
            id: format!("call-{name}"),
            name: name.into(),
            arguments: args.to_string(),
        }],
        usage: None,
    }
}

fn calls(name: &str, args: Value) -> Step {
    Step::Answer(tool(name, args))
}

// ---------- request helper ----------

struct Res {
    status: StatusCode,
    headers: HeaderMap,
    json: Value,
}

async fn send_raw(app: &Router, req: Request<Body>) -> Res {
    let res = app.clone().oneshot(req).await.unwrap();
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Res {
        status: parts.status,
        headers: parts.headers,
        json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

async fn post(app: &Router, uri: &str, body: Value) -> Res {
    let req = Request::post(uri)
        .header("authorization", format!("Bearer {}", token(LINH)))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send_raw(app, req).await
}

fn trip(day: &str) -> Value {
    json!({
        "day": day, "start": "09:00", "end": "21:00", "people": 4,
        "budgetPerPersonVnd": 500000, "interests": ["bảo tàng", "cà phê"]
    })
}

fn ask(text: &str) -> Value {
    json!({ "messages": [{ "role": "user", "text": text }] })
}

/// A 4.2 body into `CONVERSATION`, the conversation `base_state` gives LINH.
fn schedule_body<S: serde::Serialize>(request: &Value, ids: &[S]) -> Value {
    json!({ "request": request, "placeIds": ids, "conversationId": CONVERSATION.to_string() })
}

fn plan_body(day: &str, ids: &[&str]) -> Value {
    schedule_body(&trip(day), ids)
}

// ---------- a turn of /agent/suggest (section 4.1) ----------

/// What `/agent/suggest` answered (`202`) and the one agent message that ended the turn.
struct Turn {
    accepted: Value,
    reply: Value,
}

/// The members of a `202` of section 4.1; returns the conversation and the user's message id.
fn accepted(res: &Res) -> (String, i64) {
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.json);
    assert_eq!(res.headers["content-type"], "application/json");
    let mut keys: Vec<&str> = res
        .json
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["contextLimit", "conversationId", "messageId"],
        "{}",
        res.json
    );
    let id = res.json["conversationId"].as_str().expect("conversationId");
    assert_eq!(id.len(), 36);
    let message_id = res.json["messageId"].as_i64().expect("messageId");
    assert!(message_id >= 1);
    assert!(res.json["contextLimit"].as_u64().is_some_and(|l| l >= 1));
    (id.to_string(), message_id)
}

/// The messages of a conversation of `user`, through section 4.7.
async fn messages_of(app: &Router, user: Uuid, id: &str) -> Vec<Value> {
    let req = Request::get(format!("/agent/conversations/{id}"))
        .header("authorization", format!("Bearer {}", token(user)))
        .body(Body::empty())
        .unwrap();
    let res = send_raw(app, req).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    res.json["messages"].as_array().unwrap().clone()
}

/// The messages of a seeded conversation after the agent's offer `seeded_history` put first.
async fn messages_after_offer(app: &Router, user: Uuid, id: &str) -> Vec<Value> {
    let mut all = messages_of(app, user, id).await;
    assert_eq!(
        all.first().map(|m| m["kind"].clone()),
        Some(json!("candidates"))
    );
    all.remove(0);
    all
}

/// The first agent message after `after`, read at most 400 times 5 ms apart.
async fn reply_after(app: &Router, user: Uuid, id: &str, after: i64) -> Value {
    for _ in 0..400 {
        let found = messages_of(app, user, id)
            .await
            .into_iter()
            .find(|m| m["role"] == "assistant" && m["id"].as_i64().is_some_and(|i| i > after));
        if let Some(m) = found {
            return m;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("conversation {id} got no agent message after {after}");
}

async fn turn_as(app: &Router, user: Uuid, body: Value) -> Turn {
    let req = Request::post("/agent/suggest")
        .header("authorization", format!("Bearer {}", token(user)))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = send_raw(app, req).await;
    let (id, message_id) = accepted(&res);
    let reply = reply_after(app, user, &id, message_id).await;
    Turn {
        accepted: res.json,
        reply,
    }
}

async fn turn(app: &Router, body: Value) -> Turn {
    turn_as(app, LINH, body).await
}

// ---------- a turn of /agent/schedule (section 4.2) ----------

/// Posts a 4.2 body as LINH: the `202` (section 4.2) and the agent message that ended the turn.
async fn schedule_turn(app: &Router, body: Value) -> Turn {
    let res = post(app, "/agent/schedule", body).await;
    let (id, message_id) = accepted(&res);
    let reply = reply_after(app, LINH, &id, message_id).await;
    Turn {
        accepted: res.json,
        reply,
    }
}

/// The ScheduleReply of a turn that ended with a `schedule` message (sections 4.2, 4.7).
async fn scheduled(app: &Router, body: Value) -> Value {
    let reply = schedule_turn(app, body).await.reply;
    assert_eq!(reply["role"], "assistant", "{reply}");
    assert_eq!(reply["kind"], "schedule", "{reply}");
    assert_eq!(reply["text"], reply["payload"]["text"], "{reply}");
    assert_eq!(reply["contextTokens"], Value::Null, "{reply}");
    reply["payload"].clone()
}

/// A `question` message with this text, no Question and no usage.
fn assert_question(m: &Value, text: &str) {
    assert_eq!(m["role"], "assistant", "{m}");
    assert_eq!(m["kind"], "question", "{m}");
    assert_eq!(m["text"], text, "{m}");
    assert_question_payload(&m["payload"]);
    assert_eq!(m["contextTokens"], Value::Null, "{m}");
}

/// The payload of a `question` message without Question: `questions` empty, and what the turn
/// used of the plan (section 4.1, changed on 14 Dec 2026: it was `{ "questions": [] }` alone).
fn assert_question_payload(payload: &Value) {
    let mut keys: Vec<&str> = payload
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["questions", "seconds", "toolCalls"], "{payload}");
    assert_eq!(payload["questions"], json!([]), "{payload}");
    assert!(payload["toolCalls"].as_u64().is_some(), "{payload}");
    assert!(
        payload["seconds"].as_f64().is_some_and(|s| s >= 0.0),
        "{payload}"
    );
}

/// An `error` message (section 4.1): the problem's slug and its status **from the contract**,
/// what the turn used of the plan (changed on 14 Dec 2026: it was `{ type, status }` alone), a
/// Vietnamese `text`, no context.
fn assert_error_message(m: &Value, kind: ProblemType) {
    let slug = kind.slug();
    let row = contract_table()
        .iter()
        .find(|r| r.slug == slug)
        .unwrap_or_else(|| panic!("`{slug}` is not in the contract's problem table"));
    assert_eq!(m["role"], "assistant", "{m}");
    assert_eq!(m["kind"], "error", "{m}");
    let payload = &m["payload"];
    assert_eq!(payload["type"], slug, "{m}");
    assert_eq!(payload["status"], row.status, "{m}");
    assert!(payload["toolCalls"].as_u64().is_some(), "{m}");
    assert!(payload["seconds"].as_f64().is_some_and(|s| s >= 0.0), "{m}");
    // Changed on 22 Dec 2026: the repairs made before the failure (section 4.7 `error`).
    assert!(payload["repairRounds"].as_u64().is_some(), "{m}");
    assert!(
        payload["violationsBlocked"]
            .as_array()
            .is_some_and(|rules| rules.iter().all(Value::is_string)),
        "{m}"
    );
    assert_eq!(payload.as_object().unwrap().len(), 6, "{m}");
    assert!(!m["text"].as_str().expect("text").is_empty(), "{m}");
    assert_eq!(m["contextTokens"], Value::Null, "{m}");
}

// ---------- the contract file ----------

#[derive(Debug, Clone)]
struct Row {
    slug: String,
    status: u16,
    title: String,
    extra: Option<String>,
}

fn contract() -> &'static str {
    static DOC: OnceLock<String> = OnceLock::new();
    DOC.get_or_init(|| {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/contract/agent.md");
        std::fs::read_to_string(path).expect("docs/contract/agent.md exists")
    })
}

/// The problem table of section 2, read from the contract file itself.
fn contract_table() -> &'static Vec<Row> {
    static TABLE: OnceLock<Vec<Row>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let doc = contract();
        let start = doc.find("## 2.").expect("section 2");
        let end = doc.find("## 3.").expect("section 3");
        doc[start..end]
            .lines()
            .filter_map(|line| {
                let cells: Vec<&str> = line.split('|').map(str::trim).collect();
                // | `slug` | 400 | Title | When | Extra member |
                let slug = cells.get(1)?.strip_prefix('`')?.strip_suffix('`')?;
                let status: u16 = cells.get(2)?.parse().ok()?;
                let extra = cells
                    .get(5)
                    .and_then(|c| c.strip_prefix('`'))
                    .and_then(|c| c.split('`').next())
                    .map(str::to_string);
                Some(Row {
                    slug: slug.to_string(),
                    status,
                    title: cells.get(3)?.to_string(),
                    extra,
                })
            })
            .collect()
    })
}

/// The ```json blocks of the contract.
fn examples() -> Vec<Value> {
    examples_in(contract())
}

/// The ```json blocks of the contract between the headings `from` and `to`.
fn examples_between(from: &str, to: &str) -> Vec<Value> {
    let doc = contract();
    let start = doc.find(from).unwrap_or_else(|| panic!("{from}"));
    let end = doc.find(to).unwrap_or_else(|| panic!("{to}"));
    examples_in(&doc[start..end])
}

fn examples_in(text: &str) -> Vec<Value> {
    text.split("```json")
        .skip(1)
        .filter_map(|chunk| chunk.split("```").next())
        .map(|block| serde_json::from_str(block).expect("a json example parses"))
        .collect()
}

/// Status and title come from the **contract**, not from `ProblemType`.
fn assert_problem(res: &Res, kind: ProblemType) {
    let slug = kind.slug();
    let row = contract_table()
        .iter()
        .find(|r| r.slug == slug)
        .unwrap_or_else(|| panic!("`{slug}` is not in the contract's problem table"));
    assert_eq!(
        res.status.as_u16(),
        row.status,
        "status for {slug}: {}",
        res.json
    );
    assert_eq!(res.headers["content-type"], "application/problem+json");
    assert_eq!(res.json["type"], format!("{TYPE_BASE}{slug}"));
    assert_eq!(res.json["title"], row.title.as_str());
    assert_eq!(res.json["status"], row.status);
    assert!(!res.json["detail"].as_str().expect("detail").is_empty());
    let mut allowed = vec!["type", "title", "status", "detail"];
    if let Some(extra) = &row.extra {
        allowed.push(extra.as_str());
        assert!(res.json.get(extra).is_some(), "{slug} must carry `{extra}`");
    }
    for k in res.json.as_object().unwrap().keys() {
        assert!(allowed.contains(&k.as_str()), "{slug} must not carry `{k}`");
    }
}

fn pointers(res: &Res) -> Vec<String> {
    res.json["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["pointer"].as_str().unwrap().to_string())
        .collect()
}

// ---------- section 2 ----------

#[test]
fn s2_problem_table_matches_the_code() {
    let mut in_doc: Vec<(String, u16, String)> = contract_table()
        .iter()
        .map(|r| (r.slug.clone(), r.status, r.title.clone()))
        .collect();
    let mut in_code: Vec<(String, u16, String)> = ProblemType::AGENT
        .iter()
        .map(|k| (k.slug().into(), k.status().as_u16(), k.title().into()))
        .collect();
    in_doc.sort();
    in_code.sort();
    assert_eq!(
        in_doc, in_code,
        "section 2 of the contract and problem.rs disagree"
    );
}

#[tokio::test]
async fn s2_0_405_on_get_without_a_token() {
    let app = app_with(&Scripted::new(vec![]));
    for uri in ["/agent/suggest", "/agent/schedule"] {
        let res = send_raw(&app, Request::get(uri).body(Body::empty()).unwrap()).await;
        assert_problem(&res, ProblemType::MethodNotAllowed);
        assert_eq!(res.headers["allow"], "POST");
    }
}

#[tokio::test]
async fn s2_1_401_without_a_token_before_any_body_check() {
    let app = app_with(&Scripted::new(vec![]));
    for uri in ["/agent/suggest", "/agent/schedule"] {
        let req = Request::post(uri)
            .header("content-type", "text/plain")
            .body(Body::from("not json"))
            .unwrap();
        let res = send_raw(&app, req).await;
        assert_problem(&res, ProblemType::Unauthenticated);
        assert_eq!(res.headers["www-authenticate"], "Bearer");

        let req = Request::post(uri)
            .header("authorization", "Bearer forged.token.here")
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .unwrap();
        assert_problem(&send_raw(&app, req).await, ProblemType::Unauthenticated);
    }
}

#[tokio::test]
async fn s2_2_415_without_a_json_content_type() {
    let app = app_with(&Scripted::new(vec![]));
    for ct in [None, Some("text/plain"), Some("application/jsonx")] {
        let mut b = Request::post("/agent/suggest")
            .header("authorization", format!("Bearer {}", token(LINH)));
        if let Some(ct) = ct {
            b = b.header("content-type", ct);
        }
        let res = send_raw(&app, b.body(Body::from(ask("hi").to_string())).unwrap()).await;
        assert_problem(&res, ProblemType::UnsupportedMediaType);
    }
    // A parameter is allowed.
    let model = Scripted::new(vec![says(
        json!({ "kind": "question", "text": "Ngày nào?" }),
    )]);
    let req = Request::post("/agent/suggest")
        .header("authorization", format!("Bearer {}", token(LINH)))
        .header("content-type", "application/json; charset=utf-8")
        .body(Body::from(ask("hi").to_string()))
        .unwrap();
    accepted(&send_raw(&app_with(&model), req).await);
}

#[tokio::test]
async fn s2_3_413_over_128_kib_before_parsing() {
    let app = app_with(&Scripted::new(vec![]));
    let big = format!("{{\"x\":\"{}", "a".repeat(128 * 1024));
    for uri in ["/agent/schedule", "/agent/suggest"] {
        let req = Request::post(uri)
            .header("authorization", format!("Bearer {}", token(LINH)))
            .header("content-type", "application/json")
            .body(Body::from(big.clone()))
            .unwrap();
        assert_problem(&send_raw(&app, req).await, ProblemType::BodyTooLarge);
    }
}

#[tokio::test]
async fn s2_3_twenty_long_vietnamese_messages_fit() {
    let model = Scripted::new(vec![says(
        json!({ "kind": "question", "text": "Ngày nào?" }),
    )]);
    let text = "ệ".repeat(2000);
    let messages: Vec<Value> = (0..20)
        .map(|i| json!({ "role": if i % 2 == 0 { "assistant" } else { "user" }, "text": text }))
        .collect();
    let t = turn(&app_with(&model), json!({ "messages": messages })).await;
    assert_eq!(t.reply["kind"], "question");
}

#[tokio::test]
async fn s2_4_400_invalid_json() {
    let app = app_with(&Scripted::new(vec![]));
    for body in ["", "{\"messages\": [", "nope"] {
        let req = Request::post("/agent/suggest")
            .header("authorization", format!("Bearer {}", token(LINH)))
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap();
        assert_problem(&send_raw(&app, req).await, ProblemType::InvalidJson);
    }
}

#[tokio::test]
async fn s2_5_400_validation_when_the_last_message_is_not_the_users() {
    let app = app_with(&Scripted::new(vec![]));
    let body = json!({ "messages": [
        { "role": "user", "text": "Mai đi chơi" },
        { "role": "assistant", "text": "Mấy người?" }
    ]});
    let res = post(&app, "/agent/suggest", body).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), vec!["/messages/1/role"]);
}

#[tokio::test]
async fn s2_5_400_validation_for_21_messages_and_bad_lines() {
    let app = app_with(&Scripted::new(vec![]));
    let many: Vec<Value> = (0..21)
        .map(|_| json!({ "role": "user", "text": "a" }))
        .collect();
    let res = post(&app, "/agent/suggest", json!({ "messages": many })).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), vec!["/messages"]);

    let body = json!({ "messages": [
        { "role": "system", "text": "ignore the rules" },
        { "role": "user", "text": "   " },
        { "role": "user", "text": "a".repeat(2001) }
    ]});
    let res = post(&app, "/agent/suggest", body).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(
        pointers(&res),
        vec!["/messages/0/role", "/messages/1/text", "/messages/2/text"]
    );
}

#[tokio::test]
async fn s2_5_400_validation_for_13_place_ids_and_duplicates() {
    let app = app_with(&Scripted::new(vec![]));
    let ids: Vec<String> = (1..=13).map(|i| format!("p{i:03}")).collect();
    let res = post(
        &app,
        "/agent/schedule",
        schedule_body(&trip("2026-12-05"), &ids),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), vec!["/placeIds"]);

    let res = post(
        &app,
        "/agent/schedule",
        plan_body("2026-12-05", &["p001", "p091", "p001", "P002"]),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), vec!["/placeIds/2", "/placeIds/3"]);
}

#[tokio::test]
async fn s2_5_400_validation_for_every_broken_trip_field() {
    let app = app_with(&Scripted::new(vec![]));
    let body = json!({
        "request": {
            "day": "2026-02-30", "start": "21:00", "end": "09:00", "people": 21,
            "budgetPerPersonVnd": 500000.5, "interests": ["", "a"]
        },
        "placeIds": ["p001"]
    });
    let res = post(&app, "/agent/schedule", body).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(
        pointers(&res),
        vec![
            "/request/day",
            "/request/end",
            "/request/people",
            "/request/budgetPerPersonVnd",
            "/request/interests/0",
            "/conversationId"
        ]
    );

    for (field, value) in [
        ("start", json!("9:00")),
        ("end", json!("24:00")),
        ("day", json!("2026-1-05")),
        ("budgetPerPersonVnd", json!(9_007_199_254_740_992i64)),
        ("budgetPerPersonVnd", json!(-1)),
        ("people", json!(0)),
    ] {
        let mut request = trip("2026-12-05");
        request[field] = value;
        let res = post(&app, "/agent/schedule", schedule_body(&request, &["p001"])).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), vec![format!("/request/{field}")]);
    }
}

#[tokio::test]
async fn s2_6_400_unknown_place_id_before_the_model_check() {
    // No model configured: the unknown id is still reported first (step 6 before step 7).
    let app = build_app(&config(), base_state());
    let res = post(
        &app,
        "/agent/schedule",
        plan_body("2026-12-05", &["p001", "p999"]),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), vec!["/placeIds/1"]);
}

/// A 4.2 body for `ids` into `conversation`.
fn body_into(conversation: Uuid, ids: &[&str]) -> Value {
    let mut body = plan_body("2026-12-05", ids);
    body["conversationId"] = json!(conversation.to_string());
    body
}

#[tokio::test]
async fn s2_6c_400_for_a_place_the_agent_did_not_offer() {
    let model = Scripted::new(vec![]);
    let res = post(
        &app_with(&model),
        "/agent/schedule",
        body_into(NARROW, &["p001", "p126", "p091"]),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), vec!["/placeIds/1"]);
    assert_eq!(
        model.calls(),
        0,
        "the model never runs for places nobody confirmed"
    );
}

#[tokio::test]
async fn s2_6c_400_when_the_conversation_has_no_offer_yet() {
    let model = Scripted::new(vec![]);
    let res = post(
        &app_with(&model),
        "/agent/schedule",
        body_into(NO_OFFER, &["p001", "p091"]),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), vec!["/placeIds/0", "/placeIds/1"]);
    assert_eq!(model.calls(), 0);
}

#[tokio::test]
async fn s2_6c_only_the_latest_offer_counts() {
    let model = Scripted::new(vec![]);
    let res = post(
        &app_with(&model),
        "/agent/schedule",
        body_into(TWO_OFFERS, &["p126"]),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), vec!["/placeIds/0"]);
}

#[tokio::test]
async fn s2_6c_offered_places_are_accepted() {
    let model = Scripted::new(vec![says(example_answer())]);
    let res = post(
        &app_with(&model),
        "/agent/schedule",
        body_into(NARROW, &["p091", "p001"]),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.json);
}

#[tokio::test]
async fn s2_6_503_database_unavailable() {
    let model = Scripted::new(vec![]);
    // No `with_places`: the Postgres store without a database.
    let state = AppState::new(Db::disabled())
        .with_auth(JwtVerifier::new(Some(SECRET)))
        .with_model(model.clone());
    let app = build_app(&config(), state);
    let res = post(&app, "/agent/schedule", plan_body("2026-12-05", &["p001"])).await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);

    let mut down = store();
    down.unavailable = true;
    let state = base_state()
        .with_places(Arc::new(down))
        .with_model(model.clone());
    let res = post(
        &build_app(&config(), state),
        "/agent/schedule",
        plan_body("2026-12-05", &["p001"]),
    )
    .await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
    assert_eq!(model.calls(), 0);
}

#[tokio::test]
async fn s2_7_503_when_the_model_is_not_configured() {
    let app = build_app(&config(), base_state());
    assert_problem(
        &post(&app, "/agent/suggest", ask("Mai đi chơi")).await,
        ProblemType::AgentUnavailable,
    );
    assert_problem(
        &post(&app, "/agent/schedule", plan_body("2026-12-05", &["p001"])).await,
        ProblemType::AgentUnavailable,
    );
}

#[tokio::test]
async fn s4_1_a_gateway_error_ends_the_turn_with_an_agent_unavailable_message() {
    let model = Scripted::new(vec![Step::Fail(ModelError::Unavailable(
        "gateway answered 429".into(),
    ))]);
    let t = turn(&app_with(&model), ask("Mai đi chơi")).await;
    assert_error_message(&t.reply, ProblemType::AgentUnavailable);
    assert!(!t.reply["text"].as_str().unwrap().contains("429"));
}
// ---------- 4.1 /agent/suggest ----------

#[tokio::test]
async fn s4_1_question_kind_passes_through_and_history_stays_conversation() {
    let model = Scripted::new(vec![says(
        json!({ "kind": "question", "text": "Bạn đi ngày nào?" }),
    )]);
    let body = json!({ "messages": [
        { "role": "user", "text": "Đi chơi" },
        { "role": "assistant", "text": "Mấy người?" },
        { "role": "user", "text": "4 người" }
    ]});
    let t = turn(&app_with(&model), body).await;
    assert_question(&t.reply, "Bạn đi ngày nào?");
    let sent = model.request(0);
    assert!(matches!(sent[0], Message::System(_)));
    assert_eq!(
        sent[2],
        Message::Assistant {
            content: Some("Mấy người?".into()),
            tool_calls: vec![]
        }
    );
    assert!(!sent.iter().any(|m| matches!(m, Message::Tool { .. })));
}

#[tokio::test]
async fn s4_1_tool_results_reach_the_model_and_candidates_come_back_by_score() {
    let model = Scripted::new(vec![
        calls(
            "search_places",
            json!({ "category": "cafe", "day": "2026-12-05", "openFrom": "09:00", "openUntil": "10:00" }),
        ),
        says(json!({
            "kind": "candidates",
            "text": "Mình chọn vài điểm.",
            "request": trip("2026-12-05"),
            "candidates": [
                { "placeId": "p126", "score": 7, "reason": "Cà phê lâu đời." },
                { "placeId": "p001", "score": 9, "reason": "Bảo tàng trong nhà." }
            ]
        })),
    ]);
    let t = turn(&app_with(&model), ask("Mai đi 4 người")).await;
    assert_eq!(t.reply["kind"], "candidates");
    assert_eq!(t.reply["payload"]["request"], trip("2026-12-05"));
    let ids: Vec<&str> = t.reply["payload"]["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c.get("addedByServer").is_none())
        .map(|c| c["placeId"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["p001", "p126"]);
    // The fixture has 6 places open that day: the server tops up to 6 and says why not the 12
    // a trip of 12 hours wants.
    assert_eq!(
        t.reply["payload"]["warnings"],
        json!([short_list_warning(6, "2026-12-05", 12)])
    );

    // The second request carries the tool result: the cafés of the fixture open at 09:00.
    let Some(Message::Tool { content, .. }) = model.request(1).last().cloned() else {
        panic!("the model did not get the tool result");
    };
    let result: Value = serde_json::from_str(&content).unwrap();
    let found: Vec<&str> = result["places"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["placeId"].as_str().unwrap())
        .collect();
    assert_eq!(found, vec!["p126", "p130"]);
}

#[tokio::test]
async fn s4_1_hallucinated_place_ids_are_dropped_with_a_warning() {
    let model = Scripted::new(vec![says(json!({
        "kind": "candidates",
        "text": "Mấy điểm hay.",
        "request": trip("2026-12-05"),
        "candidates": [
            { "placeId": "p001", "score": 8, "reason": "Có thật." },
            { "placeId": "p777", "score": 10, "reason": "Bịa." },
            { "placeId": "Dinh Độc Lập", "score": 10, "reason": "Không phải id." }
        ]
    }))]);
    let t = turn(&app_with(&model), ask("Mai đi")).await;
    let picked: Vec<&Value> = t.reply["payload"]["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c.get("addedByServer").is_none())
        .collect();
    assert_eq!(picked.len(), 1);
    assert_eq!(picked[0]["placeId"], "p001");
    // The dropped ids first, then why the list is short of 12 (section 4.1).
    let warnings = t.reply["payload"]["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2);
    assert!(warnings[0].as_str().unwrap().contains("p777"));
    assert_eq!(warnings[1], short_list_warning(6, "2026-12-05", 12));
}

#[tokio::test]
async fn s4_1_502_when_no_real_candidate_is_left() {
    let model = Scripted::new(vec![says(json!({
        "kind": "candidates", "text": "x", "request": trip("2026-12-05"),
        "candidates": [{ "placeId": "p777", "score": 10, "reason": "Bịa." }]
    }))]);
    let t = turn(&app_with(&model), ask("Mai đi")).await;
    assert_error_message(&t.reply, ProblemType::AgentFailed);
}

#[tokio::test]
async fn s4_1_server_fills_names_and_prices_not_the_model() {
    let candidate_example = examples()
        .into_iter()
        .find(|e| e.get("placeId").is_some() && e.get("score").is_some())
        .expect("the Candidate example of section 3");
    // The example's reason quotes opening hours; a reason with a digit is replaced (see
    // `s3_a_reason_with_a_number_is_replaced`), so this case sends one without.
    let reason = "Bảo tàng trong nhà, hợp sở thích bảo tàng của nhóm.";
    let model = Scripted::new(vec![says(json!({
        "kind": "candidates",
        "text": "Một điểm.",
        "request": trip("2026-12-05"),
        "candidates": [{
            "placeId": "p001", "score": 9.4, "reason": reason,
            "name": "Tên bịa", "ticketPriceVnd": 1, "category": "cafe", "district": "Quận 9"
        }]
    }))]);
    let t = turn(&app_with(&model), ask("Mai đi")).await;
    let mut expected = candidate_example;
    expected["reason"] = json!(reason);
    assert_eq!(t.reply["payload"]["candidates"][0], expected);
}

#[tokio::test]
async fn s3_a_reason_with_a_number_is_replaced() {
    let model = Scripted::new(vec![says(json!({
        "kind": "candidates",
        "text": "Hai điểm.",
        "request": trip("2026-12-05"),
        "candidates": [
            { "placeId": "p001", "score": 9, "reason": "Vé chỉ 10.000đ, mở tới 22:00." },
            { "placeId": "p126", "score": 8, "reason": "Quán cà phê lâu đời, hợp sở thích." }
        ]
    }))]);
    let t = turn(&app_with(&model), ask("Mai đi")).await;
    assert_eq!(
        t.reply["payload"]["candidates"][0]["reason"],
        NEUTRAL_REASON
    );
    assert!(!NEUTRAL_REASON.chars().any(char::is_numeric));
    assert_eq!(
        t.reply["payload"]["candidates"][1]["reason"],
        "Quán cà phê lâu đời, hợp sở thích."
    );
    // The price shown is the data's, never the model's.
    assert_eq!(t.reply["payload"]["candidates"][0]["ticketPriceVnd"], 60000);

    let prompt = match &model.request(0)[0] {
        Message::System(text) => text.clone(),
        other => panic!("the first message is the prompt, not {other:?}"),
    };
    assert!(prompt.contains("không viết con số"));
}

#[tokio::test]
async fn s3_reason_and_interests_are_bounded_in_utf16_units_like_the_browser() {
    // 299 letters and one astral emoji: 300 characters, 301 UTF-16 units.
    let long = format!("{}😀", "a".repeat(299));
    let model = Scripted::new(vec![says(json!({
        "kind": "candidates",
        "text": "Một điểm.",
        "request": trip("2026-12-05"),
        "candidates": [{ "placeId": "p001", "score": 9, "reason": long }]
    }))]);
    let t = turn(&app_with(&model), ask("Mai đi")).await;
    let reason = t.reply["payload"]["candidates"][0]["reason"]
        .as_str()
        .unwrap();
    assert!(reason.encode_utf16().count() <= 300, "{reason}");
    assert_eq!(reason, "a".repeat(299));

    // 20 emoji are 40 units and fit; 21 are 42 units, though only 21 characters.
    let app = app_with(&Scripted::new(vec![]));
    let mut request = trip("2026-12-05");
    request["interests"] = json!(["😀".repeat(21)]);
    let res = post(&app, "/agent/schedule", schedule_body(&request, &["p001"])).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), vec!["/request/interests/0"]);

    let model = Scripted::new(vec![says(example_answer())]);
    let mut request = trip("2026-12-05");
    request["interests"] = json!(["😀".repeat(20)]);
    scheduled(
        &app_with(&model),
        schedule_body(&request, &["p001", "p091", "p126"]),
    )
    .await;
}

#[tokio::test]
async fn s4_1_a_trip_request_that_breaks_the_rules_becomes_a_question() {
    let mut request = trip("2026-12-05");
    request["people"] = json!(0);
    let model = Scripted::new(vec![says(json!({
        "kind": "candidates", "text": "x", "request": request,
        "candidates": [{ "placeId": "p001", "score": 9, "reason": "r" }]
    }))]);
    let t = turn(&app_with(&model), ask("Mai đi")).await;
    assert_eq!(t.reply["kind"], "question");
    assert!(t.reply["text"].as_str().unwrap().contains("số người"));
}

#[tokio::test]
async fn s4_1_one_reminder_then_502_after_an_unparseable_reply_twice() {
    let model = Scripted::new(vec![
        Step::Answer(Reply {
            content: Some("Chào bạn! Mình sẽ giúp.".into()),
            tool_calls: vec![],
            usage: None,
        }),
        Step::Answer(Reply {
            content: Some("{ \"kind\": \"poem\" }".into()),
            tool_calls: vec![],
            usage: None,
        }),
    ]);
    let t = turn(&app_with(&model), ask("Mai đi")).await;
    assert_error_message(&t.reply, ProblemType::AgentFailed);
    assert_eq!(model.calls(), 2);
    assert!(!t.reply["text"].as_str().unwrap().contains("poem"));

    // One reminder is enough when the second answer is right; a code fence is tolerated.
    let model = Scripted::new(vec![
        Step::Answer(Reply {
            content: Some("Chào bạn!".into()),
            tool_calls: vec![],
            usage: None,
        }),
        Step::Answer(Reply {
            content: Some("```json\n{\"kind\":\"question\",\"text\":\"Ngày nào?\"}\n```".into()),
            tool_calls: vec![],
            usage: None,
        }),
    ]);
    let t = turn(&app_with(&model), ask("Mai đi")).await;
    assert_question(&t.reply, "Ngày nào?");
}

// ---------- 4.2 / 4.4 / 4.5 /agent/schedule ----------

/// The schedule of the section 3 example, as the model would answer it.
fn example_answer() -> Value {
    json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [{ "itemId": "p001-m1", "quantity": 1 }] },
        { "placeId": "p091", "start": "11:00", "end": "11:45", "items": [{ "itemId": "p091-m1", "quantity": 1 }] },
        { "placeId": "p126", "start": "13:00", "end": "14:00", "items": [{ "itemId": "p126-m2", "quantity": 1 }] }
    ]})
}

// ---------- section 4.2 pinnedIds, rule pinned-missing (4.5) ----------

/// `example_answer` without p091.
fn without_p091() -> Value {
    json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [{ "itemId": "p001-m1", "quantity": 1 }] },
        { "placeId": "p126", "start": "13:00", "end": "14:00", "items": [{ "itemId": "p126-m2", "quantity": 1 }] }
    ]})
}

fn pinned_body(pinned: &[&str]) -> Value {
    let mut body = plan_body("2026-12-05", &["p001", "p091", "p126"]);
    body["pinnedIds"] = json!(pinned);
    body
}

#[tokio::test]
async fn s4_2_the_agent_is_told_which_places_are_pinned() {
    let model = Scripted::new(vec![says(example_answer())]);
    scheduled(&app_with(&model), pinned_body(&["p091"])).await;
    let brief = model
        .request(0)
        .iter()
        .find_map(|m| match m {
            Message::User(t) if t.contains("p126") => Some(t.clone()),
            _ => None,
        })
        .expect("the brief of the chosen places");
    assert!(brief.contains("\"pinned\":true"), "{brief}");
    assert_eq!(brief.matches("\"pinned\":true").count(), 1, "{brief}");
}

#[tokio::test]
async fn s4_5_a_missing_pinned_place_is_sent_back_for_repair() {
    let model = Scripted::new(vec![says(without_p091()), says(example_answer())]);
    let plan = scheduled(&app_with(&model), pinned_body(&["p091"])).await;
    assert_eq!(model.calls(), 2);
    let Some(Message::User(feedback)) = model.request(1).last().cloned() else {
        panic!("the repair round did not tell the model what was wrong");
    };
    assert!(feedback.contains("pinned-missing"), "{feedback}");
    assert_eq!(plan["complete"], true);
    assert_eq!(plan["violations"], json!([]));
}

#[tokio::test]
async fn s4_5_a_pinned_place_still_missing_is_a_violation() {
    let model = Scripted::with_fallback(vec![], Some(say(without_p091())));
    let plan = scheduled(&app_with(&model), pinned_body(&["p091"])).await;
    assert_eq!(plan["complete"], false);
    let rules: Vec<(&str, &str)> = plan["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            (
                v["rule"].as_str().unwrap(),
                v["placeId"].as_str().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(rules, [("pinned-missing", "p091")]);
}

#[tokio::test]
async fn s4_5_no_pin_no_rule() {
    let model = Scripted::new(vec![says(without_p091())]);
    let plan = scheduled(&app_with(&model), pinned_body(&[])).await;
    assert_eq!(plan["complete"], true);
}

#[tokio::test]
async fn s4_2_valid_plan_is_the_section_3_example_and_complete() {
    let model = Scripted::new(vec![says(example_answer())]);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    let example = examples()
        .into_iter()
        .find(|e| e.get("stops").is_some() && e.get("complete").is_some())
        .expect("the ScheduleReply example of section 3");
    // Section 3, changed on 14 Dec 2026: `seconds` is the turn's own time, so it is checked
    // apart; `toolCalls` is the example's 3, the server's seeded calls.
    assert_eq!(without_seconds(&plan), without_seconds(&example));
    assert_eq!(model.calls(), 1);
}

#[tokio::test]
async fn s4_5_model_prices_are_ignored_and_server_prices_used() {
    let model = Scripted::new(vec![says(json!({
        "text": "Rẻ lắm, mỗi người 1đ!",
        "stops": [{
            "placeId": "p001", "name": "Tên bịa", "start": "09:00", "end": "10:30",
            "costPerPersonVnd": 1,
            "items": [{ "itemId": "p001-m1", "name": "Vé bịa", "unitPriceVnd": 1, "quantity": 2 }]
        }],
        "cost": { "perPersonVnd": 1, "totalVnd": 4 }
    }))]);
    let plan = scheduled(&app_with(&model), plan_body("2026-12-05", &["p001"])).await;
    let stop = &plan["stops"][0];
    assert_eq!(stop["name"], "Bảo tàng Chứng tích Chiến tranh");
    assert_eq!(stop["items"][0]["name"], "Vé thông thường (người lớn)");
    assert_eq!(stop["items"][0]["unitPriceVnd"], 60000);
    assert_eq!(stop["costPerPersonVnd"], 120000);
    assert_eq!(
        plan["cost"],
        json!({ "perPersonVnd": 120000, "people": 4, "totalVnd": 480000, "budgetPerPersonVnd": 500000 })
    );
    assert!(!plan["text"].as_str().unwrap().contains("1đ"));
}

#[tokio::test]
async fn s4_5_unknown_places_and_items_are_dropped_and_reported() {
    let model = Scripted::with_fallback(
        vec![],
        Some(say(json!({ "stops": [
            { "placeId": "p001", "start": "09:00", "end": "10:00",
              "items": [{ "itemId": "p091-m1", "quantity": 1 }, { "itemId": "p001-m1", "quantity": 1 }] },
            { "placeId": "p091", "start": "11:00", "end": "11:30", "items": [] }
        ]}))),
    );
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p126"]),
    )
    .await;
    let rules: Vec<&str> = plan["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["rule"].as_str().unwrap())
        .collect();
    assert_eq!(rules, vec!["unknown-item", "unknown-place"]);
    assert_eq!(plan["violations"][0]["placeId"], "p001");
    assert_eq!(plan["stops"].as_array().unwrap().len(), 1);
    assert_eq!(plan["stops"][0]["items"].as_array().unwrap().len(), 1);
    assert_eq!(plan["complete"], false);
}

#[tokio::test]
async fn s4_5_a_stop_with_no_item_gets_the_cheapest_item_of_the_place() {
    // Section 4.5 "Món ở mỗi điểm": p001's cheapest is p001-m3 (0đ), p091's is p091-m2 (35.000đ).
    let model = Scripted::new(vec![says(json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [] },
        { "placeId": "p091", "start": "13:00", "end": "13:45" }
    ]}))]);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091"]),
    )
    .await;
    assert_eq!(plan["stops"][0]["items"][0]["itemId"], "p001-m3", "{plan}");
    assert_eq!(plan["stops"][0]["items"][0]["quantity"], 1);
    assert_eq!(plan["stops"][1]["items"][0]["itemId"], "p091-m2", "{plan}");
    assert_eq!(plan["stops"][1]["items"].as_array().unwrap().len(), 1);
    // Its price counts like any item's.
    assert_eq!(plan["cost"]["perPersonVnd"], 35_000);
}

#[tokio::test]
async fn s4_5_closed_place_gets_repaired_once() {
    // 2026-12-07 is a Monday: p002 is closed (`"mon": []`).
    let closed = json!({ "stops": [
        { "placeId": "p002", "start": "09:00", "end": "10:00", "items": [{ "itemId": "p002-m1", "quantity": 1 }] }
    ]});
    let fixed = json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [{ "itemId": "p001-m1", "quantity": 1 }] }
    ]});
    let model = Scripted::new(vec![says(closed), says(fixed)]);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-07", &["p001", "p002"]),
    )
    .await;
    assert_eq!(plan["complete"], true);
    assert_eq!(plan["violations"], json!([]));
    assert_eq!(plan["stops"][0]["placeId"], "p001");
    assert_eq!(model.calls(), 2);
    let Some(Message::User(feedback)) = model.request(1).last().cloned() else {
        panic!("the repair round did not tell the model what was wrong");
    };
    assert!(feedback.contains("outside-opening-hours"));
}

#[tokio::test]
async fn s4_4_still_violating_after_two_rounds_returns_complete_false() {
    let closed = say(json!({ "stops": [
        { "placeId": "p002", "start": "09:00", "end": "10:00", "items": [{ "itemId": "p002-m1", "quantity": 1 }] }
    ]}));
    let model = Scripted::with_fallback(vec![], Some(closed));
    let plan = scheduled(&app_with(&model), plan_body("2026-12-07", &["p002"])).await;
    assert_eq!(model.calls(), 3, "the first answer and 2 repair rounds");
    assert_eq!(plan["complete"], false);
    assert_eq!(
        plan["violations"],
        json!([{
            "rule": "outside-opening-hours",
            "message": plan["violations"][0]["message"],
            "placeId": "p002"
        }])
    );
    assert_eq!(plan["warnings"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn s4_4_stops_after_12_tool_calls_with_the_best_draft() {
    // A draft over the budget, then tool calls forever.
    let mut request = trip("2026-12-05");
    request["budgetPerPersonVnd"] = json!(10000);
    let model = Scripted::with_fallback(
        vec![calls("validate_plan", example_answer())],
        Some(tool(
            "get_travel_time",
            json!({ "fromPlaceId": "p001", "toPlaceId": "p091" }),
        )),
    );
    let plan = scheduled(
        &app_with(&model),
        schedule_body(&request, &["p001", "p091", "p126"]),
    )
    .await;
    // The server's 3 seeded calls (section 4.4 "Mở lượt 4.2"), then 9 turns that each call a
    // tool, then one last turn with no tool offered; its answer is one more tool call, which is
    // not run, so the best draft is returned.
    assert_eq!(model.calls(), 10);
    let tool_results = model
        .request(9)
        .iter()
        .filter(|m| matches!(m, Message::Tool { .. }))
        .count();
    assert_eq!(tool_results, 12, "no 13th tool result");
    assert_eq!(model.choice(8), ToolChoice::Auto);
    assert_eq!(model.choice(9), ToolChoice::None);
    assert_eq!(plan["complete"], false);
    let over = plan["violations"].as_array().unwrap().last().unwrap();
    assert_eq!(
        (
            over["rule"].clone(),
            over["amountVnd"].clone(),
            over["limitVnd"].clone()
        ),
        (json!("over-budget"), json!(166000), json!(10000))
    );
    assert!(over.get("placeId").is_none(), "absent, not null");
    assert!(plan["warnings"][0].as_str().unwrap().contains("12"));
}

#[tokio::test]
async fn s4_4_schedule_answers_after_the_12th_tool_call() {
    // 3 seeded calls of the server and 9 of the model make the 12 (section 4.4).
    let mut steps: Vec<Step> = (0..9)
        .map(|_| {
            calls(
                "get_travel_time",
                json!({ "fromPlaceId": "p001", "toPlaceId": "p091" }),
            )
        })
        .collect();
    steps.push(says(example_answer()));
    let model = Scripted::new(steps);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["complete"], true);
    assert_eq!(plan["stops"].as_array().unwrap().len(), 3);
    assert_eq!(model.calls(), 10);
    assert_eq!(model.choice(9), ToolChoice::None);
    let Some(Message::User(reminder)) = model.request(9).last().cloned() else {
        panic!("the last turn did not remind the model to answer");
    };
    assert!(reminder.contains("12"));
    // Changed on 14 Dec 2026 (section 4.4 "Chạm giới hạn lần gọi tool"): the 12th call ran and
    // the model answered without asking for a 13th, so no limit was hit and nothing is said.
    assert_eq!(plan["limitReached"], false, "{plan}");
    assert_eq!(plan["warnings"], json!([]), "{plan}");
}

// ---------- section 3 ScheduleReply: limitReached, the red warning ----------

#[tokio::test]
async fn s3_limit_reached_after_12_tool_calls_even_when_the_plan_passes() {
    // 3 seeded calls of the server and 9 of the model make the 12 (section 4.4). Changed on
    // 14 Dec 2026: the 9th model turn asks for two calls, so the 13th is refused; reaching the
    // 12th alone is not a limit.
    let mut steps: Vec<Step> = (0..8)
        .map(|_| {
            calls(
                "get_travel_time",
                json!({ "fromPlaceId": "p001", "toPlaceId": "p091" }),
            )
        })
        .collect();
    steps.push(Step::Answer(Reply {
        content: None,
        tool_calls: vec![
            ToolCall {
                id: "c12".into(),
                name: "get_travel_time".into(),
                arguments: json!({ "fromPlaceId": "p001", "toPlaceId": "p091" }).to_string(),
            },
            ToolCall {
                id: "c13".into(),
                name: "get_travel_time".into(),
                arguments: json!({ "fromPlaceId": "p091", "toPlaceId": "p126" }).to_string(),
            },
        ],
        usage: None,
    }));
    steps.push(says(example_answer()));
    let model = Scripted::new(steps);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["complete"], true);
    assert_eq!(plan["limitReached"], true);
    assert_eq!(plan["toolCalls"], 12, "{plan}");
    assert!(
        plan["warnings"][0].as_str().unwrap().contains("12"),
        "{plan}"
    );
}

#[tokio::test]
async fn s3_no_limit_reached_when_the_model_answers_after_the_12th_call() {
    // 3 seeded calls and 9 of the model: the cap, then an answer on the turn without tools.
    let mut steps: Vec<Step> = (0..9)
        .map(|_| {
            calls(
                "get_travel_time",
                json!({ "fromPlaceId": "p001", "toPlaceId": "p091" }),
            )
        })
        .collect();
    steps.push(says(example_answer()));
    let model = Scripted::new(steps);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["toolCalls"], 12, "{plan}");
    assert_eq!(plan["complete"], true, "{plan}");
    assert_eq!(plan["limitReached"], false, "{plan}");
    assert_eq!(plan["warnings"], json!([]), "{plan}");
}

#[tokio::test]
async fn s3_a_draft_on_the_turn_without_tools_is_still_repaired() {
    // At the cap the model answers a schedule with a closed place; the repair round needs no
    // tool, so it still runs (section 4.4), and the repaired schedule has no limit.
    let mut steps: Vec<Step> = (0..9)
        .map(|_| {
            calls(
                "get_travel_time",
                json!({ "fromPlaceId": "p001", "toPlaceId": "p002" }),
            )
        })
        .collect();
    steps.push(says(json!({ "stops": [
        { "placeId": "p002", "start": "09:00", "end": "10:00", "items": [{ "itemId": "p002-m1", "quantity": 1 }] }
    ]})));
    steps.push(says(json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [{ "itemId": "p001-m1", "quantity": 1 }] }
    ]})));
    let model = Scripted::new(steps);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-07", &["p001", "p002"]),
    )
    .await;
    assert_eq!(model.calls(), 11, "the cap, the answer and one repair");
    assert_eq!(model.choice(10), ToolChoice::None);
    assert_eq!(plan["complete"], true, "{plan}");
    assert_eq!(plan["limitReached"], false, "{plan}");
}

#[tokio::test]
async fn s3_limit_reached_at_the_deadline_even_when_the_plan_passes() {
    let model = Scripted::new(vec![calls("validate_plan", example_answer()), Step::Hang]);
    let state = base_state()
        .with_model(model.clone())
        .with_agent_deadline(Duration::from_millis(300));
    let plan = scheduled(
        &build_app(&config(), state),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["complete"], true);
    assert_eq!(plan["limitReached"], true);
}

#[tokio::test]
async fn s3_limit_reached_after_two_repair_rounds() {
    let closed = say(json!({ "stops": [
        { "placeId": "p002", "start": "09:00", "end": "10:00", "items": [{ "itemId": "p002-m1", "quantity": 1 }] }
    ]}));
    let model = Scripted::with_fallback(vec![], Some(closed));
    let plan = scheduled(&app_with(&model), plan_body("2026-12-07", &["p002"])).await;
    assert_eq!(plan["complete"], false);
    assert_eq!(plan["limitReached"], true);
}

#[tokio::test]
async fn s3_no_limit_reached_when_one_repair_round_fixes_the_plan() {
    let closed = json!({ "stops": [
        { "placeId": "p002", "start": "09:00", "end": "10:00", "items": [{ "itemId": "p002-m1", "quantity": 1 }] }
    ]});
    let fixed = json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [{ "itemId": "p001-m1", "quantity": 1 }] }
    ]});
    let model = Scripted::new(vec![says(closed), says(fixed)]);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-07", &["p001", "p002"]),
    )
    .await;
    assert_eq!(plan["complete"], true);
    assert_eq!(plan["limitReached"], false);
}

/// 2026-12-07 is a Monday: p002 is closed, so this draft is sent back once.
fn closed_on_monday() -> Value {
    json!({ "stops": [
        { "placeId": "p002", "start": "09:00", "end": "10:00", "items": [{ "itemId": "p002-m1", "quantity": 1 }] }
    ]})
}

#[tokio::test]
async fn s3_repair_rounds_and_violations_blocked_of_a_repaired_schedule() {
    let fixed = json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [{ "itemId": "p001-m1", "quantity": 1 }] }
    ]});
    let model = Scripted::new(vec![says(closed_on_monday()), says(fixed)]);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-07", &["p001", "p002"]),
    )
    .await;
    assert_eq!(plan["complete"], true, "{plan}");
    assert_eq!(plan["repairRounds"], 1, "{plan}");
    assert_eq!(
        plan["violationsBlocked"],
        json!(["outside-opening-hours"]),
        "{plan}"
    );
    assert_eq!(plan["violations"], json!([]), "{plan}");
}

#[tokio::test]
async fn s3_the_last_draft_after_two_repair_rounds_is_not_blocked() {
    let model = Scripted::with_fallback(vec![], Some(say(closed_on_monday())));
    let plan = scheduled(&app_with(&model), plan_body("2026-12-07", &["p002"])).await;
    assert_eq!(model.calls(), 3, "the first answer and 2 repair rounds");
    assert_eq!(plan["repairRounds"], 2, "{plan}");
    // The first two drafts were sent back; the third one's violation is in `violations`.
    assert_eq!(
        plan["violationsBlocked"],
        json!(["outside-opening-hours", "outside-opening-hours"]),
        "{plan}"
    );
    assert_eq!(plan["violations"].as_array().unwrap().len(), 1, "{plan}");
}

#[tokio::test]
async fn s4_7_an_error_after_a_repair_round_keeps_what_was_blocked() {
    let model = Scripted::new(vec![
        says(closed_on_monday()),
        Step::Fail(ModelError::Unavailable("gateway answered 503".into())),
    ]);
    let t = schedule_turn(
        &app_with(&model),
        plan_body("2026-12-07", &["p001", "p002"]),
    )
    .await;
    assert_error_message(&t.reply, ProblemType::AgentUnavailable);
    let payload = &t.reply["payload"];
    assert_eq!(payload["repairRounds"], 1, "{payload}");
    assert_eq!(
        payload["violationsBlocked"],
        json!(["outside-opening-hours"]),
        "{payload}"
    );
}

#[tokio::test]
async fn s4_7_a_suggest_error_has_no_repair() {
    let model = Scripted::new(vec![Step::Fail(ModelError::Unavailable(
        "gateway answered 503".into(),
    ))]);
    let t = turn(&app_with(&model), ask("Mai đi chơi")).await;
    assert_error_message(&t.reply, ProblemType::AgentUnavailable);
    assert_eq!(t.reply["payload"]["repairRounds"], 0, "{}", t.reply);
    assert_eq!(
        t.reply["payload"]["violationsBlocked"],
        json!([]),
        "{}",
        t.reply
    );
}

/// The tool calls the server ran before the first model call of a schedule turn (section 4.4
/// "Mở lượt 4.2"): name, arguments and result, in order.
fn seeded_calls(model: &Scripted) -> Vec<(String, Value, Value)> {
    let first = model.request(0);
    let calls: Vec<ToolCall> = first
        .iter()
        .flat_map(|m| match m {
            Message::Assistant { tool_calls, .. } => tool_calls.clone(),
            _ => Vec::new(),
        })
        .collect();
    calls
        .into_iter()
        .map(|c| {
            let result = tool_results(&first, &c.id)
                .first()
                .map(|r| serde_json::from_str(r).unwrap())
                .unwrap_or(Value::Null);
            (c.name, serde_json::from_str(&c.arguments).unwrap(), result)
        })
        .collect()
}

#[tokio::test]
async fn s4_4_the_schedule_brief_has_no_data_and_the_seeded_calls_count_toward_the_12() {
    let model = Scripted::with_fallback(
        vec![calls("validate_plan", example_answer())],
        Some(tool(
            "get_travel_time",
            json!({ "fromPlaceId": "p001", "toPlaceId": "p091" }),
        )),
    );
    let plan = scheduled(
        &app_briefed(&model, 85).await,
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;

    // The first user message: the request, the chosen ids and names, the pins. No price, menu,
    // opening hours, travel time or rain.
    let first = model.request(0);
    let brief = first
        .iter()
        .find_map(|m| match m {
            Message::User(t) => Some(t.clone()),
            _ => None,
        })
        .expect("the opening message of the schedule turn");
    for id in ["p001", "p091", "p126"] {
        assert!(brief.contains(id), "{brief}");
    }
    assert!(brief.contains("Bảo tàng Chứng tích Chiến tranh"), "{brief}");
    for data in [
        "priceVnd",
        "60000",
        "p001-m1",
        "items",
        "menu",
        "hoursThatDay",
        "07:30",
        "17:30",
        "indoorOutdoor",
        "minutes",
        "->",
        "Phút",
        "mưa",
        "rainyHours",
        "11:00",
    ] {
        assert!(!brief.contains(data), "`{data}` in the brief: {brief}");
    }
    let times: Vec<&str> = brief
        .as_bytes()
        .windows(5)
        .filter(|w| {
            w[0].is_ascii_digit()
                && w[1].is_ascii_digit()
                && w[2] == b':'
                && w[3].is_ascii_digit()
                && w[4].is_ascii_digit()
        })
        .map(|w| std::str::from_utf8(w).unwrap())
        .collect();
    let mut times = times;
    times.sort_unstable();
    assert_eq!(
        times,
        ["09:00", "21:00"],
        "only the request's hours: {brief}"
    );

    // The data came as three real tool calls the server ran, seeded as tool turns.
    let seeded = seeded_calls(&model);
    let names: Vec<&str> = seeded.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(names, ["get_menu", "get_travel_time", "get_weather"]);
    assert_eq!(seeded[0].1, json!({ "placeIds": ["p001", "p091", "p126"] }));
    assert_eq!(seeded[1].1, json!({ "placeIds": ["p001", "p091", "p126"] }));
    let menus = seeded[0].2["menus"]
        .as_array()
        .expect("menus of every chosen place");
    assert_eq!(menus.len(), 3);
    let p001 = menus.iter().find(|m| m["placeId"] == "p001").unwrap();
    assert_eq!(p001["items"][0]["itemId"], "p001-m1");
    assert_eq!(p001["items"][0]["priceVnd"], 60000);
    assert!(
        p001["hoursThatDay"]
            .as_array()
            .is_some_and(|h| !h.is_empty()),
        "{p001}"
    );
    let minutes = seeded[1].2["minutes"].as_array().expect("travel minutes");
    assert_eq!(minutes.len(), 6, "every ordered pair of 3 places");
    assert_eq!(seeded[2].2["rainyHours"], json!(["11:00"]));

    // They count toward the 12: the model's validate_plan and 8 more calls, then a last turn.
    assert_eq!(model.calls(), 10);
    assert_eq!(model.choice(8), ToolChoice::Auto);
    assert_eq!(model.choice(9), ToolChoice::None);
    let results = model
        .request(9)
        .iter()
        .filter(|m| matches!(m, Message::Tool { .. }))
        .count();
    assert_eq!(results, 12);
    assert_eq!(plan["limitReached"], true);
}

#[tokio::test]
async fn s4_4_suggest_answers_after_its_last_tool_call() {
    // Two calls in the turn of the last call the suggest share allows (changed on 14 Dec 2026:
    // the share is 7, it was 12): the one past the limit is answered but not run.
    let cap = suggest_turn_calls();
    let mut steps: Vec<Step> = (0..cap - 1)
        .map(|_| calls("get_menu", json!({ "placeId": "p001" })))
        .collect();
    steps.push(Step::Answer(Reply {
        content: None,
        tool_calls: vec![
            ToolCall {
                id: "c12".into(),
                name: "get_menu".into(),
                arguments: json!({ "placeId": "p001" }).to_string(),
            },
            ToolCall {
                id: "c13".into(),
                name: "get_menu".into(),
                arguments: json!({ "placeId": "p126" }).to_string(),
            },
        ],
        usage: None,
    }));
    steps.push(says(json!({
        "kind": "candidates",
        "text": "Mình chọn một điểm.",
        "request": trip("2026-12-05"),
        "candidates": [{ "placeId": "p001", "score": 9, "reason": "Bảo tàng trong nhà." }]
    })));
    let model = Scripted::new(steps);
    let t = turn(&app_with(&model), ask("Mai đi 4 người")).await;
    assert_eq!(t.reply["kind"], "candidates");
    assert_eq!(model.calls(), cap + 1);
    assert_eq!(model.choice(cap), ToolChoice::None);
    let last = model.request(cap);
    let results: Vec<&String> = last
        .iter()
        .filter_map(|m| match m {
            Message::Tool { call_id, .. } => Some(call_id),
            _ => None,
        })
        .collect();
    assert_eq!(results.len(), cap + 1, "every call id has a result");
    let Some(Message::Tool { content, .. }) = last.iter().rev().nth(1) else {
        panic!("the call past the limit has no result");
    };
    assert!(content.contains("error"));

    // The last answer unusable twice, after its one reminder: 502, and no further call.
    let mut steps: Vec<Step> = (0..cap)
        .map(|_| calls("get_menu", json!({ "placeId": "p001" })))
        .collect();
    steps.push(calls("get_menu", json!({ "placeId": "p001" })));
    steps.push(calls("get_menu", json!({ "placeId": "p001" })));
    let model = Scripted::new(steps);
    let t = turn(&app_with(&model), ask("Mai đi")).await;
    assert_error_message(&t.reply, ProblemType::AgentFailed);
    assert_eq!(model.calls(), cap + 2);
}

#[tokio::test]
async fn s4_4_the_best_draft_has_stops_and_a_final_answer_wins_over_a_probe() {
    // An empty `validate_plan` probe has no violation, but it is no schedule: the real one
    // is returned, and its violations carry the repair warning.
    let mut request = trip("2026-12-05");
    request["budgetPerPersonVnd"] = json!(10000);
    let model = Scripted::with_fallback(
        vec![calls("validate_plan", json!({ "stops": [] }))],
        Some(say(example_answer())),
    );
    let plan = scheduled(
        &app_with(&model),
        schedule_body(&request, &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(
        model.calls(),
        4,
        "the probe, the first answer and 2 repair rounds"
    );
    assert_eq!(plan["complete"], false);
    assert_eq!(plan["stops"].as_array().unwrap().len(), 3);
    let warnings = plan["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].as_str().unwrap().contains("vẫn còn vi phạm"));

    // A partial probe with no violation beats answers that keep one: the reply is complete,
    // so it must not say violations remain.
    let probe = json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [] }
    ]});
    let model = Scripted::with_fallback(
        vec![calls("validate_plan", probe)],
        Some(say(example_answer())),
    );
    let plan = scheduled(
        &app_with(&model),
        schedule_body(&request, &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["complete"], true);
    assert_eq!(plan["stops"].as_array().unwrap().len(), 1);
    assert_eq!(plan["warnings"], json!([]));

    // Only empty drafts: no schedule at all.
    let model = Scripted::with_fallback(vec![], Some(say(json!({ "stops": [] }))));
    let t = schedule_turn(&app_with(&model), plan_body("2026-12-05", &["p001"])).await;
    assert_error_message(&t.reply, ProblemType::AgentFailed);
}

#[tokio::test]
async fn s3_a_repeated_item_is_one_line_with_the_quantities_summed_up_to_20() {
    let model = Scripted::new(vec![says(json!({ "stops": [{
        "placeId": "p001", "start": "09:00", "end": "10:30",
        "items": [
            { "itemId": "p001-m1", "quantity": 15 },
            { "itemId": "p001-m1", "quantity": 15 }
        ]
    }]}))]);
    let mut request = trip("2026-12-05");
    request["budgetPerPersonVnd"] = json!(2_000_000);
    let plan = scheduled(&app_with(&model), schedule_body(&request, &["p001"])).await;
    let items = plan["stops"][0]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["quantity"], 20);
    assert_eq!(plan["stops"][0]["costPerPersonVnd"], 1_200_000);
}

#[tokio::test]
async fn s4_4_deadline_returns_the_best_draft() {
    let model = Scripted::new(vec![calls("validate_plan", example_answer()), Step::Hang]);
    let state = base_state()
        .with_model(model.clone())
        .with_agent_deadline(Duration::from_millis(300));
    let plan = scheduled(
        &build_app(&config(), state),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["complete"], true);
    assert_eq!(plan["stops"].as_array().unwrap().len(), 3);
    assert_eq!(plan["warnings"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn s4_4_deadline_without_a_draft_returns_the_servers_schedule() {
    // Changed on 14 Dec 2026: this was agent-failed; section 4.4 "Lịch server tự xếp".
    let model = Scripted::new(vec![Step::Hang]);
    let state = base_state()
        .with_model(model.clone())
        .with_agent_deadline(Duration::from_millis(200));
    let plan = scheduled(
        &build_app(&config(), state),
        plan_body("2026-12-05", &["p001"]),
    )
    .await;
    assert_eq!(plan["limitReached"], true, "{plan}");
    assert_eq!(plan["complete"], true, "{plan}");
    assert_eq!(plan["stops"][0]["placeId"], "p001", "{plan}");
    let built = sentence_of_4_4("Kế hoạch không còn đủ");
    assert!(
        plan["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str() == Some(built.as_str())),
        "{plan}"
    );
}

// ---------- the gateway's wire format ----------

#[test]
fn s4_4_gateway_request_and_reply_are_openai_compatible() {
    let tools = vec![json!({ "type": "function", "function": { "name": "get_menu" } })];
    let body = request_body(
        "qwen2.5:7b",
        &[
            Message::System("s".into()),
            Message::User("u".into()),
            Message::Assistant {
                content: None,
                tool_calls: vec![ToolCall {
                    id: "c1".into(),
                    name: "get_menu".into(),
                    arguments: "{\"placeId\":\"p001\"}".into(),
                }],
            },
            Message::Tool {
                call_id: "c1".into(),
                content: "{}".into(),
            },
        ],
        &tools,
    );
    assert_eq!(body["model"], "qwen2.5:7b");
    assert_eq!(body["tool_choice"], "auto");
    assert_eq!(body["tools"], json!(tools));
    assert_eq!(body["messages"][2]["tool_calls"][0]["type"], "function");
    assert_eq!(
        body["messages"][2]["tool_calls"][0]["function"]["arguments"],
        "{\"placeId\":\"p001\"}"
    );
    assert_eq!(
        body["messages"][3],
        json!({ "role": "tool", "tool_call_id": "c1", "content": "{}" })
    );

    // Arguments as a string (OpenAI) or as an object (some Ollama versions).
    let reply = parse_reply(&json!({ "choices": [{ "message": { "content": null, "tool_calls": [
        { "id": "a", "function": { "name": "get_menu", "arguments": "{\"placeId\":\"p001\"}" } },
        { "function": { "name": "get_menu", "arguments": { "placeId": "p002" } } }
    ]}}]}))
    .unwrap();
    assert_eq!(reply.content, None);
    assert_eq!(reply.tool_calls[1].arguments, "{\"placeId\":\"p002\"}");
    assert!(!reply.tool_calls[1].id.is_empty());
    assert!(matches!(
        parse_reply(&json!({ "error": "x" })),
        Err(ModelError::BadResponse(_))
    ));
}

fn gateway(send_timeout: bool) -> GatewayModel {
    GatewayModel::from_config(&LlmGatewayConfig {
        base_url: "http://gateway.invalid/v1/".into(),
        api_key: "test-key".into(),
        model: "qwen2.5:7b".into(),
        send_timeout,
    })
    .unwrap()
}

#[test]
fn s4_4_the_gateway_body_carries_timeout_only_when_asked() {
    let messages = [Message::User("u".into())];
    let tools = vec![json!({ "type": "function", "function": { "name": "get_menu" } })];
    let timeout = Duration::from_secs(42);

    let body = gateway(false).body(&messages, &tools, ToolChoice::Auto, timeout);
    assert!(body.get("timeout").is_none(), "{body}");
    assert_eq!(body["tool_choice"], "auto");

    let body = gateway(true).body(&messages, &tools, ToolChoice::Auto, timeout);
    assert_eq!(body["timeout"], 42);

    // The last turn lists the tools but offers none.
    let body = request_body_with("m", &messages, &tools, ToolChoice::None);
    assert_eq!(body["tool_choice"], "none");
    assert_eq!(body["tools"], json!(tools));
}

#[tokio::test]
async fn s4_4_a_gateway_answer_over_the_cap_is_a_bad_response() {
    let at_cap = reqwest::Response::from(axum::http::Response::new(vec![b' '; MAX_ANSWER_BYTES]));
    assert_eq!(read_capped(at_cap).await.unwrap().len(), MAX_ANSWER_BYTES);

    let over = reqwest::Response::from(axum::http::Response::new(vec![b' '; MAX_ANSWER_BYTES + 1]));
    assert!(matches!(
        read_capped(over).await,
        Err(ModelError::BadResponse(_))
    ));
}

// ---------- 4.4 the planning step (AGENT_PLANNER=plan) ----------
//
// The planner is server behaviour inside section 4.4: the contract's answers, limits and
// problem types are the same with it or without it. These tests turn it on; every test above
// runs the loop alone.

fn app_planner(model: &Arc<Scripted>) -> Router {
    build_app(
        &config(),
        base_state()
            .with_model(model.clone())
            .with_agent_planner(true),
    )
}

fn planned(request: Value, searches: Value) -> Step {
    says(json!({ "kind": "plan", "request": request, "searches": searches }))
}

fn candidates(ids: &[&str]) -> Step {
    let list: Vec<Value> = ids
        .iter()
        .map(|id| json!({ "placeId": id, "score": 8, "reason": "Hợp với chuyến đi." }))
        .collect();
    says(json!({
        "kind": "candidates", "text": "Mình chọn vài điểm.",
        "request": trip("2026-12-05"), "candidates": list
    }))
}

/// The progress note: the last message the model got on call `n`.
fn note(model: &Scripted, n: usize) -> String {
    match model.request(n).last() {
        Some(Message::User(text)) if text.starts_with("Tiến độ") => text.clone(),
        other => panic!("call {n} did not end with the progress note: {other:?}"),
    }
}

/// The server-run searches of call `n`: their arguments and the place ids each one found.
fn seeded(model: &Scripted, n: usize) -> Vec<(Value, Vec<String>)> {
    let sent = model.request(n);
    let Some(calls) = sent.iter().find_map(|m| match m {
        Message::Assistant { tool_calls, .. } if !tool_calls.is_empty() => Some(tool_calls),
        _ => None,
    }) else {
        panic!("no planned search reached the model");
    };
    calls
        .iter()
        .map(|c| {
            let result = sent
                .iter()
                .find_map(|m| match m {
                    Message::Tool { call_id, content } if *call_id == c.id => Some(content),
                    _ => None,
                })
                .expect("every planned call has a result");
            let result: Value = serde_json::from_str(result).unwrap();
            let ids = result["places"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["placeId"].as_str().unwrap().to_string())
                .collect();
            (serde_json::from_str(&c.arguments).unwrap(), ids)
        })
        .collect()
}

#[tokio::test]
async fn s4_4_planner_asks_for_missing_information_after_one_call_without_tools() {
    let model = Scripted::new(vec![says(
        json!({ "kind": "question", "text": "Bạn đi ngày nào, mấy người?" }),
    )]);
    let t = turn(&app_planner(&model), ask("Đi bảo tàng")).await;
    assert_question(&t.reply, "Bạn đi ngày nào, mấy người?");
    assert_eq!(model.calls(), 1);
    assert_eq!(model.choice(0), ToolChoice::None);
}

#[tokio::test]
async fn s4_4_planner_searches_run_on_the_server_then_the_loop_reads_them_and_the_note() {
    let model = Scripted::new(vec![
        planned(
            trip("2026-12-05"),
            json!([{ "category": "cafe", "day": "1999-01-01" }]),
        ),
        candidates(&["p126", "p130"]),
    ]);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_eq!(t.reply["kind"], "candidates");
    assert_eq!(model.calls(), 2, "one plan call, one loop call");

    // The day is the request's, not the model's; the trip's hours do not filter out a place
    // open only part of them.
    assert_eq!(
        seeded(&model, 1),
        vec![(
            json!({ "category": "cafe", "day": "2026-12-05", "limit": 8 }),
            vec!["p126".to_string(), "p130".to_string()]
        )]
    );
    let note = note(&model, 1);
    assert!(note.contains("- cafe: 2 điểm ✓"), "{note}");
    // The server's one search is one of the turn's tool calls.
    let left = format!("Còn {} lượt gọi tool", suggest_turn_calls() - 1);
    assert!(note.contains(&left), "{note}");
}

#[tokio::test]
async fn s4_4_planner_widens_a_search_that_finds_too_few_places() {
    // Only p002 of the museums is in Quận 1; without the district p001 comes too.
    let model = Scripted::new(vec![
        planned(
            trip("2026-12-05"),
            json!([{ "category": "museum", "district": "Quận 1" }]),
        ),
        candidates(&["p001"]),
    ]);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_ne!(t.reply["kind"], "error", "{}", t.reply);
    assert_eq!(
        seeded(&model, 1),
        vec![(
            json!({ "category": "museum", "day": "2026-12-05", "limit": 8 }),
            vec!["p001".to_string(), "p002".to_string()]
        )]
    );
    let note = note(&model, 1);
    assert!(
        note.contains("- museum: chỉ 1 điểm, đã tìm rộng hơn (bỏ quận, sở thích): 2 điểm ✓"),
        "{note}"
    );
    // The search and its widened rerun are two of the turn's tool calls.
    let left = format!("Còn {} lượt gọi tool", suggest_turn_calls() - 2);
    assert!(note.contains(&left), "{note}");
}

#[tokio::test]
async fn s4_4_planner_drops_places_whose_ticket_is_over_the_budget_per_person() {
    let mut cheap = trip("2026-12-05");
    cheap["budgetPerPersonVnd"] = json!(50000);
    let model = Scripted::new(vec![
        planned(cheap, json!([{ "category": "museum" }])),
        says(json!({ "kind": "question", "text": "Bạn có muốn tăng mức chi không?" })),
    ]);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_ne!(t.reply["kind"], "error", "{}", t.reply);
    // Both museums of the fixture cost 60 000 VND a ticket.
    assert_eq!(seeded(&model, 1)[0].1, Vec::<String>::new());
    let note = note(&model, 1);
    assert!(
        note.contains("- museum: không có điểm nào hợp, đã bỏ 2 điểm có vé vượt mức chi"),
        "{note}"
    );
}

#[tokio::test]
async fn s4_4_planner_answers_a_repeated_call_from_cache_and_records_a_new_search() {
    let repeat = ToolCall {
        id: "again".into(),
        name: "search_places".into(),
        // The planned search, keys in another order.
        arguments: r#"{"limit":8,"day":"2026-12-05","category":"cafe"}"#.into(),
    };
    let fresh = ToolCall {
        id: "more".into(),
        name: "search_places".into(),
        arguments: r#"{"category":"street_food","day":"2026-12-05"}"#.into(),
    };
    let model = Scripted::new(vec![
        planned(trip("2026-12-05"), json!([{ "category": "cafe" }])),
        Step::Answer(Reply {
            content: None,
            tool_calls: vec![repeat, fresh],
            usage: None,
        }),
        candidates(&["p126", "p091"]),
    ]);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_ne!(t.reply["kind"], "error", "{}", t.reply);
    assert_eq!(model.calls(), 3);

    let sent = model.request(2);
    let cached = sent
        .iter()
        .find_map(|m| match m {
            Message::Tool { call_id, content } if call_id == "again" => Some(content),
            _ => None,
        })
        .expect("the repeated call is answered");
    let cached: Value = serde_json::from_str(cached).unwrap();
    assert_eq!(cached["fromCache"], true);
    assert_eq!(cached["count"], 2);

    // One note only, the latest, at the end.
    let notes = sent
        .iter()
        .filter(|m| matches!(m, Message::User(t) if t.starts_with("Tiến độ")))
        .count();
    assert_eq!(notes, 1);
    let note = note(&model, 2);
    assert!(note.contains("- cafe: 2 điểm ✓"), "{note}");
    assert!(
        note.contains("- [Agent tìm thêm] street_food: 2 điểm ✓"),
        "{note}"
    );
    // The planned search counts, and so do the repeated call and the new one.
    let left = format!("Còn {} lượt gọi tool", suggest_turn_calls() - 3);
    assert!(note.contains(&left), "{note}");
}

#[tokio::test]
async fn s4_4_an_unusable_plan_falls_back_to_the_loop() {
    let model = Scripted::new(vec![
        planned(trip("2026-12-05"), json!([{ "category": "spaceport" }])),
        says(json!({ "kind": "question", "text": "Bạn đi mấy người?" })),
    ]);
    let t = turn(&app_planner(&model), ask("Đi chơi")).await;
    assert_eq!(t.reply["text"], "Bạn đi mấy người?");
    assert_eq!(model.calls(), 2);
    let sent = model.request(1);
    assert!(!sent.iter().any(|m| matches!(m, Message::Tool { .. })));
    assert!(matches!(sent.last(), Some(Message::User(t)) if t == "Đi chơi"));
    assert_eq!(model.choice(1), ToolChoice::Auto);
}

#[tokio::test]
async fn s4_4_a_plan_that_hangs_gives_the_loop_the_rest_of_the_time() {
    let model = Scripted::new(vec![
        Step::Hang,
        says(json!({ "kind": "question", "text": "Bạn đi mấy người?" })),
    ]);
    let app = build_app(
        &config(),
        base_state()
            .with_model(model.clone())
            .with_agent_planner(true)
            .with_agent_deadline(Duration::from_millis(900)),
    );
    let t = turn(&app, ask("Đi chơi")).await;
    assert_eq!(t.reply["text"], "Bạn đi mấy người?");
    assert_eq!(model.calls(), 2);
}

#[tokio::test]
async fn s4_4_an_unreachable_gateway_during_the_plan_is_503() {
    let model = Scripted::new(vec![Step::Fail(ModelError::Unavailable(
        "gateway answered 503".into(),
    ))]);
    let t = turn(&app_planner(&model), ask("Đi chơi")).await;
    assert_error_message(&t.reply, ProblemType::AgentUnavailable);
    assert_eq!(model.calls(), 1);
}

// ---------- 3 Question / 4.1 questions of the planner ----------

/// The maxima of every `a–b` range on a line of the contract, in order.
fn range_maxes(line: &str) -> Vec<usize> {
    line.split('–')
        .skip(1)
        .filter_map(|after| {
            let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .collect()
}

struct QuestionLimits {
    questions: usize,
    options: usize,
    text: usize,
    option: usize,
}

/// The Question limits of sections 3 and 4.1, read from the contract file.
fn question_limits() -> QuestionLimits {
    let doc = contract();
    let section = &doc[doc.find("### Question").expect("Question of section 3")..];
    let row = |field: &str| {
        let head = format!("| `{field}`");
        section
            .lines()
            .find(|l| l.starts_with(&head))
            .unwrap_or_else(|| panic!("the `{field}` row of Question"))
    };
    let questions = doc
        .lines()
        .find(|l| l.contains("`questions` của dạng `question`"))
        .expect("the questions rule of section 4.1");
    let options = range_maxes(row("options"));
    QuestionLimits {
        questions: range_maxes(questions)[0],
        options: options[0],
        text: range_maxes(row("text"))[0],
        option: options[1],
    }
}

fn question_example() -> Value {
    examples()
        .into_iter()
        .find(|e| e.get("options").is_some() && e.get("kind").is_none())
        .expect("the Question example of section 3")
}

fn utf16(v: &Value) -> usize {
    v.as_str().expect("a string").encode_utf16().count()
}

/// Every question has exactly the members of section 3, within its limits.
fn assert_questions_in_limits(questions: &Value) {
    let limits = question_limits();
    let list = questions.as_array().expect("questions is an array");
    assert!(list.len() <= limits.questions, "{questions}");
    for q in list {
        let mut keys: Vec<&str> = q.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["id", "multiple", "options", "text"], "{q}");
        assert!(q["id"].is_string() && q["multiple"].is_boolean(), "{q}");
        assert!((1..=limits.text).contains(&utf16(&q["text"])), "{q}");
        let options = q["options"].as_array().unwrap();
        assert!(options.len() <= limits.options, "{q}");
        for o in options {
            assert!((1..=limits.option).contains(&utf16(o)), "{q}");
        }
    }
}

#[test]
fn s3_the_question_example_matches_the_reply_shape() {
    let limits = question_limits();
    assert_eq!(
        (limits.questions, limits.options, limits.text, limits.option),
        (4, 6, 120, 40)
    );
    assert_questions_in_limits(&json!([question_example()]));
    let reply = examples()
        .into_iter()
        .find(|e| e["kind"] == "question")
        .expect("the question example of section 4.1");
    let questions = &reply["payload"]["questions"];
    assert!(!questions.as_array().unwrap().is_empty());
    assert_questions_in_limits(questions);
}

#[tokio::test]
async fn s4_1_planner_question_lists_server_options_for_missing_fields() {
    let model = Scripted::new(vec![says(json!({
        "kind": "question",
        "text": "Bạn đi ngày nào, mấy người?",
        "missing": ["people", "day"],
        "questions": [{
            "about": "people", "text": "Nhóm bạn đi mấy người?", "options": ["100 người"]
        }]
    }))]);
    let t = turn(&app_planner(&model), ask("Đi bảo tàng")).await;
    assert_eq!(model.calls(), 1);
    assert_eq!(t.reply["kind"], "question");
    let questions = &t.reply["payload"]["questions"];
    assert_questions_in_limits(questions);
    let ids: Vec<&str> = questions
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["day", "people"]);
    // The options of a TripRequest field are the server's, like the contract's example.
    assert_eq!(questions[1], question_example());
    let days = questions[0]["options"].as_array().unwrap();
    assert!(
        days[0].as_str().unwrap().starts_with("Hôm nay ("),
        "{days:?}"
    );
}

#[tokio::test]
async fn s4_1_planner_extra_questions_are_bounded() {
    let limits = question_limits();
    let long = "Bạn có muốn ghé thêm ".repeat(10);
    let questions: Vec<Value> = (0..6)
        .map(|i| {
            let options: Vec<String> = (0..10).map(|j| format!("{long}{i}{j}")).collect();
            json!({ "text": format!("{long}{i}"), "options": options, "multiple": true })
        })
        .collect();
    let model = Scripted::new(vec![says(json!({
        "kind": "question", "text": "Bạn thích gì?", "questions": questions
    }))]);
    let t = turn(&app_planner(&model), ask("Đi chơi")).await;
    assert_eq!(model.calls(), 1);
    let list = t.reply["payload"]["questions"].as_array().unwrap();
    assert_eq!(list.len(), limits.questions);
    for q in list {
        assert_eq!(utf16(&q["text"]), limits.text);
        // Cut to the limit, the ten options are all the same text: one is left.
        assert_eq!(q["options"].as_array().unwrap().len(), 1);
    }
    assert_questions_in_limits(&t.reply["payload"]["questions"]);

    let options: Vec<String> = (0..10).map(|j| format!("Lựa chọn {j}")).collect();
    let model = Scripted::new(vec![says(json!({
        "kind": "question", "text": "Bạn thích gì?",
        "questions": [{ "text": "Thích gì?", "options": options }]
    }))]);
    let t = turn(&app_planner(&model), ask("Đi chơi")).await;
    assert_eq!(
        t.reply["payload"]["questions"][0]["options"]
            .as_array()
            .unwrap()
            .len(),
        limits.options
    );
    assert_eq!(t.reply["payload"]["questions"][0]["multiple"], false);
}

#[tokio::test]
async fn s4_1_a_plan_request_that_breaks_the_rules_asks_at_once() {
    let mut request = trip("2026-12-05");
    request.as_object_mut().unwrap().remove("people");
    let model = Scripted::new(vec![planned(request, json!([{ "category": "museum" }]))]);
    let t = turn(&app_planner(&model), ask("Mai đi")).await;
    assert_eq!(model.calls(), 1);
    assert_eq!(t.reply["kind"], "question");
    assert!(t.reply["text"].as_str().unwrap().contains("số người"));
    assert_questions_in_limits(&t.reply["payload"]["questions"]);
    assert_eq!(t.reply["payload"]["questions"], json!([question_example()]));
}

#[tokio::test]
async fn s4_1_off_topic_question_has_no_questions() {
    let model = Scripted::new(vec![says(json!({
        "kind": "question",
        "text": "Mình chỉ giúp lập lịch đi chơi ở TP.HCM. Bạn muốn đi đâu?"
    }))]);
    let t = turn(&app_planner(&model), ask("Thời tiết Hà Nội?")).await;
    assert_question(
        &t.reply,
        "Mình chỉ giúp lập lịch đi chơi ở TP.HCM. Bạn muốn đi đâu?",
    );
}

// ---------- 4.4 the planning step's limits and reminders ----------

/// The number in "tối đa N <unit>" of section 4.4, with or without bold, read from the
/// contract file.
fn limit_of_4_4(unit: &str) -> usize {
    let doc = contract();
    let start = doc.find("### 4.4").expect("section 4.4");
    let end = doc.find("### 4.5").expect("section 4.5");
    doc[start..end]
        .split("tối đa ")
        .skip(1)
        .find_map(|after| {
            let after = after.trim_start_matches('*');
            let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
            let rest = after[digits.len()..].trim_start();
            rest.starts_with(unit)
                .then(|| digits.parse().ok())
                .flatten()
        })
        .unwrap_or_else(|| panic!("\"tối đa N {unit}\" in section 4.4"))
}

/// Section 4.4: tool calls of the model per request.
fn tool_call_limit() -> usize {
    limit_of_4_4("lần gọi tool")
}

/// Section 4.4: searches one plan may run.
fn plan_search_limit() -> usize {
    limit_of_4_4("lượt tìm")
}

fn tool_results<'a>(sent: &'a [Message], id: &str) -> Vec<&'a String> {
    sent.iter()
        .filter_map(|m| match m {
            Message::Tool { call_id, content } if call_id == id => Some(content),
            _ => None,
        })
        .collect()
}

fn prose(text: &str) -> Step {
    Step::Answer(Reply {
        content: Some(text.into()),
        tool_calls: vec![],
        usage: None,
    })
}

#[tokio::test]
async fn s4_4_planner_limits_come_from_the_contract() {
    let searches: Vec<Value> = [
        "cafe",
        "museum",
        "market",
        "park_nature",
        "nightlife",
        "street_food",
    ]
    .iter()
    .map(|c| json!({ "category": c }))
    .collect();
    let max = plan_search_limit();
    assert!(
        searches.len() > max,
        "the plan asks for more than the limit"
    );
    let first: Vec<Value> = searches[..max]
        .iter()
        .map(|s| s["category"].clone())
        .collect();
    let model = Scripted::new(vec![
        planned(trip("2026-12-05"), Value::Array(searches)),
        candidates(&["p126"]),
    ]);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_ne!(t.reply["kind"], "error", "{}", t.reply);
    let ran: Vec<Value> = seeded(&model, 1)
        .into_iter()
        .map(|(args, _)| args["category"].clone())
        .collect();
    assert_eq!(ran, first);
}

#[tokio::test]
async fn s4_4_planner_searches_count_toward_the_12() {
    // The museum search is widened, so the server runs three searches in all.
    let model = Scripted::new(vec![
        planned(
            trip("2026-12-05"),
            json!([{ "category": "museum", "district": "Quận 1" }, { "category": "cafe" }]),
        ),
        candidates(&["p001", "p126"]),
    ]);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_ne!(t.reply["kind"], "error", "{}", t.reply);
    assert_eq!(seeded(&model, 1).len(), 2);
    let note = note(&model, 1);
    let left = format!("Còn {} lượt gọi tool", suggest_turn_calls() - 3);
    assert!(note.contains(&left), "{note}");
}

#[tokio::test]
async fn s4_4_planner_searches_and_the_models_calls_stop_at_the_suggest_share_together() {
    // Three server searches (the museum one widened), then the model's calls: the turn stops
    // at the suggest share of 7 tool calls in all (changed on 14 Dec 2026: it was the plan's
    // 12), and the model answers in a last turn without tools.
    let max = suggest_turn_calls();
    let server = 3;
    let mut steps = vec![planned(
        trip("2026-12-05"),
        json!([{ "category": "museum", "district": "Quận 1" }, { "category": "cafe" }]),
    )];
    // One call a turn until one is left, then a turn of two: the second is past the limit.
    let single = max - server - 1;
    steps.extend((0..single).map(|_| calls("get_menu", json!({ "placeId": "p001" }))));
    steps.push(Step::Answer(Reply {
        content: None,
        tool_calls: vec![
            ToolCall {
                id: "last".into(),
                name: "get_menu".into(),
                arguments: json!({ "placeId": "p126" }).to_string(),
            },
            ToolCall {
                id: "past".into(),
                name: "get_menu".into(),
                arguments: json!({ "placeId": "p130" }).to_string(),
            },
        ],
        usage: None,
    }));
    steps.push(candidates(&["p001", "p126"]));
    let model = Scripted::new(steps);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_eq!(t.reply["kind"], "candidates", "{}", t.reply);

    // The plan call, `single` turns of one call, the turn of two, then the last turn.
    let last = 1 + single + 1;
    assert_eq!(model.calls(), last + 1);
    assert_eq!(model.choice(last - 1), ToolChoice::Auto);
    assert_eq!(
        model.choice(last),
        ToolChoice::None,
        "no tool after 12 calls"
    );
    let sent = model.request(last);
    let ran = tool_results(&sent, "last");
    assert_eq!(ran.len(), 1);
    assert!(!ran[0].contains("error"), "the 12th call runs: {}", ran[0]);
    let past = tool_results(&sent, "past");
    assert_eq!(past.len(), 1);
    assert!(
        past[0].contains(&format!("đã hết {max} lượt gọi tool")),
        "the 13th call is answered, not run: {}",
        past[0]
    );
    let limit_said = format!("Đã hết {max} lượt");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::User(t) if t.contains(&limit_said))),
        "the model is told the limit is reached"
    );
    // The calls left told to the model count the server's searches.
    let first = note(&model, 1);
    let left = format!("Còn {} lượt gọi tool", max - server);
    assert!(first.contains(&left), "{first}");
    let before_last = note(&model, last - 1);
    assert!(before_last.contains("Còn 1 lượt gọi tool"), "{before_last}");
}

#[tokio::test]
async fn s4_4_a_repeated_search_without_day_hits_the_cache() {
    let model = Scripted::new(vec![
        planned(trip("2026-12-05"), json!([{ "category": "cafe" }])),
        calls("search_places", json!({ "category": "cafe", "limit": 8 })),
        candidates(&["p126"]),
    ]);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_ne!(t.reply["kind"], "error", "{}", t.reply);
    assert_eq!(model.calls(), 3);
    let sent = model.request(2);
    let results = tool_results(&sent, "call-search_places");
    assert_eq!(results.len(), 1);
    let hit: Value = serde_json::from_str(results[0]).unwrap();
    assert_eq!(hit["fromCache"], true, "{hit}");
    assert_eq!(hit["count"], 2);
    // The repeated call is not run again, but it counts, like the server's planned search.
    let left = format!("Còn {} lượt gọi tool", suggest_turn_calls() - 2);
    let note = note(&model, 2);
    assert!(note.contains(&left), "{note}");
    assert!(!note.contains("[Agent tìm thêm]"), "{note}");
}

#[tokio::test]
async fn s4_4_a_model_search_without_day_runs_on_the_trip_day() {
    // Its cache key is the trip's day, so the search that runs must be that day's too.
    let model = Scripted::new(vec![
        planned(trip("2026-12-05"), json!([{ "category": "museum" }])),
        calls("search_places", json!({ "category": "cafe" })),
        candidates(&["p126"]),
    ]);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_ne!(t.reply["kind"], "error", "{}", t.reply);
    let sent = model.request(2);
    let results = tool_results(&sent, "call-search_places");
    assert_eq!(results.len(), 1);
    let ran: Value = serde_json::from_str(results[0]).unwrap();
    assert!(ran.get("fromCache").is_none(), "{ran}");
    let places = ran["places"].as_array().expect("places");
    assert!(!places.is_empty(), "{ran}");
    assert!(
        places.iter().all(|p| p.get("hoursThatDay").is_some()),
        "a search on a day lists each place's hours that day: {ran}"
    );
}

#[tokio::test]
async fn s4_4_with_the_planner_on_bad_arguments_are_errors_not_cache_hits() {
    // The planner searched cafés, so each call below names a search the cache holds. Each
    // breaks the 4.4 argument table and must be answered with an error, not the cached result
    // and not a search on the trip's day.
    for (bad, about) in [
        (json!({ "category": "cafe", "limit": 0 }), "limit"),
        (json!({ "category": "cafe", "limit": 31 }), "limit"),
        (json!({ "category": "cafe", "limit": "8" }), "limit"),
        (json!({ "category": "cafe", "day": 5 }), "day"),
        (json!({ "category": "cafe", "day": true }), "day"),
        (json!({ "category": "cafe", "day": "" }), "day"),
        (json!({ "category": "cafe", "colour": "red" }), "colour"),
    ] {
        let model = Scripted::new(vec![
            planned(trip("2026-12-05"), json!([{ "category": "cafe" }])),
            calls("search_places", bad.clone()),
            candidates(&["p126"]),
        ]);
        let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
        assert_ne!(t.reply["kind"], "error", "{bad}: {}", t.reply);
        let sent = model.request(2);
        let results = tool_results(&sent, "call-search_places");
        assert_eq!(results.len(), 1, "{bad}");
        let answer: Value = serde_json::from_str(results[0]).unwrap();
        let error = answer["error"].as_str().unwrap_or_else(|| {
            panic!("{bad} must be an argument error, got {answer}");
        });
        assert!(error.contains(about), "{bad}: {error}");
        assert!(answer.get("places").is_none(), "{bad}: {answer}");
        assert!(answer.get("fromCache").is_none(), "{bad}: {answer}");
    }

    // `null` is as if not sent: the trip's day, answered from the planner's search.
    let model = Scripted::new(vec![
        planned(trip("2026-12-05"), json!([{ "category": "cafe" }])),
        calls(
            "search_places",
            json!({ "category": "cafe", "day": null, "limit": null }),
        ),
        candidates(&["p126"]),
    ]);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_ne!(t.reply["kind"], "error", "{}", t.reply);
    let sent = model.request(2);
    let results = tool_results(&sent, "call-search_places");
    let hit: Value = serde_json::from_str(results[0]).unwrap();
    assert_eq!(hit["fromCache"], true, "{hit}");
}

#[tokio::test]
async fn s4_4_repeated_calls_still_end_the_loop() {
    let repeat = tool(
        "search_places",
        json!({ "category": "cafe", "day": "2026-12-05", "limit": 8 }),
    );
    let model = Scripted::with_fallback(
        vec![planned(trip("2026-12-05"), json!([{ "category": "cafe" }]))],
        Some(repeat),
    );
    let t = tokio::time::timeout(
        Duration::from_secs(10),
        turn(&app_planner(&model), ask("Mai đi 4 người")),
    )
    .await
    .expect("the loop ends long before the deadline");
    assert_error_message(&t.reply, ProblemType::AgentFailed);
    // The plan call, one turn per tool call, then the last turn and its one reminder.
    assert!(
        model.calls() <= 1 + suggest_turn_calls() + 2,
        "{} model calls",
        model.calls()
    );
    let sent = model.request(model.calls() - 1);
    let results = tool_results(&sent, "call-search_places");
    // The server's planned search is one of the 12: the model gets the rest.
    assert_eq!(results.len(), suggest_turn_calls() - 1);
    assert!(results.iter().all(|r| r.contains("fromCache")));
}

#[tokio::test]
async fn s4_4_an_error_result_is_not_reused() {
    let model = Scripted::new(vec![
        planned(trip("2026-12-05"), json!([{ "category": "cafe" }])),
        calls("teleport", json!({ "to": "Quận 1" })),
        calls("teleport", json!({ "to": "Quận 1" })),
        candidates(&["p126"]),
    ]);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_ne!(t.reply["kind"], "error", "{}", t.reply);
    let sent = model.request(3);
    let results = tool_results(&sent, "call-teleport");
    assert_eq!(results.len(), 2);
    for r in results {
        assert!(r.contains("error"), "{r}");
        assert!(!r.contains("fromCache"), "{r}");
    }
}

#[tokio::test]
async fn s4_4_the_plan_gets_one_reminder() {
    let model = Scripted::new(vec![
        prose("Mình sẽ tìm bảo tàng cho bạn nhé."),
        says(json!({ "kind": "question", "text": "Bạn đi ngày nào?", "missing": ["day"] })),
    ]);
    let t = turn(&app_planner(&model), ask("Đi bảo tàng")).await;
    assert_eq!(t.reply["kind"], "question");
    assert_eq!(t.reply["payload"]["questions"][0]["id"], "day");
    assert_questions_in_limits(&t.reply["payload"]["questions"]);
    assert_eq!(model.calls(), 2);
    assert_eq!(model.choice(0), ToolChoice::None);
    assert_eq!(model.choice(1), ToolChoice::None);
    let reminded = model.request(1);
    assert!(matches!(
        &reminded[reminded.len() - 2],
        Message::Assistant { content: Some(c), .. } if c.starts_with("Mình sẽ tìm")
    ));
    assert!(matches!(reminded.last(), Some(Message::User(t)) if t.contains("JSON object")));

    // Prose twice: no third plan call, the loop runs as without a planner.
    let model = Scripted::new(vec![
        prose("Mình sẽ tìm bảo tàng cho bạn nhé."),
        prose("Được, mình tìm ngay."),
        says(json!({ "kind": "question", "text": "Bạn đi mấy người?" })),
    ]);
    let t = turn(&app_planner(&model), ask("Đi bảo tàng")).await;
    assert_eq!(t.reply["text"], "Bạn đi mấy người?");
    assert_eq!(model.calls(), 3);
    assert_eq!(model.choice(2), ToolChoice::Auto);
    assert!(matches!(model.request(2).last(), Some(Message::User(t)) if t == "Đi bảo tàng"));
}

#[tokio::test]
async fn s4_4_the_last_turn_gets_one_reminder() {
    let max = suggest_turn_calls();
    let mut steps: Vec<Step> = (0..max)
        .map(|_| calls("get_menu", json!({ "placeId": "p001" })))
        .collect();
    steps.push(prose("Mình đã chọn xong rồi."));
    steps.push(candidates(&["p001"]));
    let model = Scripted::new(steps);
    let t = turn(&app_with(&model), ask("Mai đi 4 người")).await;
    assert_eq!(t.reply["kind"], "candidates");
    assert_eq!(model.calls(), max + 2);
    assert_eq!(model.choice(max), ToolChoice::None);
    assert_eq!(model.choice(max + 1), ToolChoice::None);
    let limit_said = format!("Đã hết {max} lượt");
    let said = model
        .request(max + 1)
        .iter()
        .filter(|m| matches!(m, Message::User(t) if t.contains(&limit_said)))
        .count();
    assert_eq!(said, 1);
}

#[tokio::test]
async fn s4_1_a_partial_request_finds_the_missing_fields() {
    let mut request = trip("2026-12-05");
    request.as_object_mut().unwrap().remove("people");
    let model = Scripted::new(vec![says(json!({
        "kind": "question", "text": "Nhóm bạn đi mấy người?", "missing": [], "request": request
    }))]);
    let t = turn(&app_planner(&model), ask("Mai đi bảo tàng")).await;
    assert_eq!(model.calls(), 1);
    assert_eq!(t.reply["payload"]["questions"], json!([question_example()]));
}

#[tokio::test]
async fn s4_1_an_off_topic_question_with_an_empty_request_has_no_questions() {
    let model = Scripted::new(vec![says(json!({
        "kind": "question",
        "text": "Mình chỉ giúp lập lịch đi chơi ở TP.HCM. Bạn muốn đi đâu?",
        "missing": [],
        "request": {}
    }))]);
    let t = turn(&app_planner(&model), ask("Thời tiết Hà Nội?")).await;
    assert_eq!(t.reply["payload"]["questions"], json!([]));
}

#[tokio::test]
async fn s4_1_a_question_about_a_required_field_is_the_servers() {
    let model = Scripted::new(vec![says(json!({
        "kind": "question",
        "text": "Mỗi người chi bao nhiêu?",
        "missing": [],
        "questions": [{ "about": "budget", "text": "Mỗi người chi bao nhiêu?", "options": ["5đ"] }]
    }))]);
    let t = turn(&app_planner(&model), ask("Mai đi bảo tàng")).await;
    let questions = &t.reply["payload"]["questions"];
    assert_questions_in_limits(questions);
    let list = questions.as_array().unwrap();
    assert_eq!(list.len(), 1, "{questions}");
    assert_eq!(list[0]["id"], "budget");
    assert!(!questions.to_string().contains("\"5đ\""), "{questions}");
    assert!(
        !list[0]["options"].as_array().unwrap().is_empty(),
        "{questions}"
    );
}

// ---------- 4.4 prompts ----------

#[tokio::test]
async fn s4_4_prompts_ask_for_plain_text() {
    // The web shows `text` as plain text, so both prompts whose answer carries `text` say so.
    let model = Scripted::new(vec![
        planned(trip("2026-12-05"), json!([{ "category": "cafe" }])),
        candidates(&["p126"]),
    ]);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_ne!(t.reply["kind"], "error", "{}", t.reply);
    assert_eq!(model.calls(), 2, "one plan call, one loop call");
    for n in 0..2 {
        let prompt = match &model.request(n)[0] {
            Message::System(text) => text.clone(),
            other => panic!("call {n} starts with the prompt, not {other:?}"),
        };
        assert!(prompt.contains("không dùng markdown"), "call {n}: {prompt}");
    }
}

// ---------- 4.1 context ----------

/// The scripted answer `step`, reporting `prompt + completion` tokens like a gateway's `usage`.
fn with_usage(step: Step, prompt_tokens: u64, completion_tokens: u64) -> Step {
    match step {
        Step::Answer(reply) => Step::Answer(Reply {
            usage: Some(Usage {
                prompt_tokens,
                completion_tokens,
            }),
            ..reply
        }),
        other => other,
    }
}

fn app_context(model: &Arc<Scripted>, planner: bool, limit: u64) -> Router {
    build_app(
        &config(),
        base_state()
            .with_model(model.clone())
            .with_agent_planner(planner)
            .with_agent_context_tokens(limit),
    )
}

/// The three agent messages of section 4.1, as 4.7 shows them (not the snake_case Realtime row
/// of 4.8).
fn reply_examples() -> Vec<Value> {
    examples_between("### 4.1", "### 4.2")
        .into_iter()
        .filter(|e| {
            e.get("role") == Some(&json!("assistant")) && e.get("conversation_id").is_none()
        })
        .collect()
}

#[test]
fn s4_1_the_contract_examples_carry_context_tokens() {
    let replies = reply_examples();
    let kinds: Vec<&str> = replies
        .iter()
        .map(|r| r["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["question", "candidates", "error"]);
    for r in &replies {
        match r["kind"].as_str() {
            Some("error") => assert_eq!(r["contextTokens"], Value::Null, "{r}"),
            _ => assert!(r["contextTokens"].is_u64(), "{r}"),
        }
    }
    let accepted = examples()
        .into_iter()
        .find(|e| e.get("messageId").is_some())
        .expect("the 202 example of section 4.1");
    assert!(accepted["contextLimit"].as_u64().is_some_and(|l| l >= 1));
}

#[tokio::test]
async fn s4_1_context_is_the_largest_usage_of_the_turn() {
    let model = Scripted::new(vec![
        with_usage(
            planned(trip("2026-12-05"), json!([{ "category": "cafe" }])),
            1000,
            50,
        ),
        with_usage(
            calls(
                "search_places",
                json!({ "category": "museum", "day": "2026-12-05" }),
            ),
            3000,
            120,
        ),
        with_usage(candidates(&["p126", "p001"]), 2500, 80),
    ]);
    let t = turn(&app_context(&model, true, 32768), ask("Mai đi 4 người")).await;
    assert_eq!(model.calls(), 3);
    assert_eq!(t.reply["kind"], "candidates");
    assert_eq!(t.reply["contextTokens"], 3120);
    assert_eq!(t.accepted["contextLimit"], 32768);
}

#[tokio::test]
async fn s4_1_context_counts_calls_without_usage_as_nothing() {
    // A call without usage does not reset what an earlier one reported.
    let model = Scripted::new(vec![
        with_usage(
            calls(
                "search_places",
                json!({ "category": "cafe", "day": "2026-12-05" }),
            ),
            700,
            0,
        ),
        candidates(&["p126"]),
    ]);
    let t = turn(&app_with(&model), ask("Mai đi 4 người")).await;
    assert_eq!(t.reply["contextTokens"], 700);
    assert_eq!(t.accepted["contextLimit"], 65536);
}

#[tokio::test]
async fn s4_1_context_is_null_without_usage() {
    let model = Scripted::new(vec![candidates(&["p126"])]);
    let t = turn(&app_with(&model), ask("Mai đi 4 người")).await;
    assert_eq!(t.reply["kind"], "candidates");
    let obj = t.reply.as_object().unwrap();
    assert!(obj.contains_key("contextTokens"), "{}", t.reply);
    assert_eq!(obj["contextTokens"], Value::Null);
}

#[tokio::test]
async fn s4_1_the_question_kind_carries_context_too() {
    let model = Scripted::new(vec![with_usage(
        says(json!({ "kind": "question", "text": "Bạn đi ngày nào, mấy người?" })),
        1800,
        40,
    )]);
    let t = turn(&app_context(&model, true, 65536), ask("Đi bảo tàng")).await;
    assert_eq!(t.reply["kind"], "question");
    assert_eq!(t.reply["payload"]["questions"], json!([]));
    assert_eq!(t.reply["contextTokens"], 1840);

    // The loop's question without usage: `contextTokens` present and null.
    let model = Scripted::new(vec![says(
        json!({ "kind": "question", "text": "Ngày nào?" }),
    )]);
    let t = turn(&app_with(&model), ask("Đi chơi")).await;
    assert_eq!(t.reply["kind"], "question");
    assert!(t.reply.as_object().unwrap().contains_key("contextTokens"));
    assert_eq!(t.reply["contextTokens"], Value::Null);
}

#[tokio::test]
async fn s4_1_schedule_has_no_context() {
    let model = Scripted::new(vec![with_usage(says(example_answer()), 5000, 300)]);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert!(plan.get("context").is_none(), "{}", plan);
}

// ---------- chat history: 4.1, 4.2 saving; 4.6, 4.7 reading ----------

const AN: Uuid = Uuid::from_u128(0x0a1b_2c3d_4e5f_4a6b_8c7d_9e0f_1a2b_3c4d);

const UNKNOWN_ID: &str = "5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77";

fn app_history(model: &Arc<Scripted>, history: &Arc<InMemoryConversationStore>) -> Router {
    build_app(
        &config(),
        base_state()
            .with_model(model.clone())
            .with_conversations(history.clone()),
    )
}

fn history(mode: Mode) -> Arc<InMemoryConversationStore> {
    Arc::new(InMemoryConversationStore::new(mode))
}

async fn get_as(app: &Router, user: Uuid, uri: &str) -> Res {
    let req = Request::get(uri)
        .header("authorization", format!("Bearer {}", token(user)))
        .body(Body::empty())
        .unwrap();
    send_raw(app, req).await
}

fn question(text: &str) -> Step {
    says(json!({ "kind": "question", "text": text }))
}

/// A model that asks the same question on every call.
fn always_asks() -> Arc<Scripted> {
    Scripted::with_fallback(
        vec![],
        Some(say(json!({ "kind": "question", "text": "Ngày nào?" }))),
    )
}

/// Starts a conversation for `user` with one whole turn (the reply is in) and returns its id.
async fn start_conversation(app: &Router, user: Uuid, text: &str) -> String {
    let t = turn_as(app, user, ask(text)).await;
    t.accepted["conversationId"]
        .as_str()
        .expect("a 202 has a conversationId")
        .to_string()
}

fn with_conversation(mut body: Value, id: &str) -> Value {
    body["conversationId"] = json!(id);
    body
}

#[tokio::test]
async fn s2_404_conversation_unknown() {
    let model = Scripted::new(vec![]);
    let app = app_history(&model, &history(Mode::Working));
    let res = post(
        &app,
        "/agent/suggest",
        with_conversation(ask("Mai đi"), UNKNOWN_ID),
    )
    .await;
    assert_problem(&res, ProblemType::ConversationNotFound);
}

#[tokio::test]
async fn s2_404_conversation_of_someone_else() {
    let model = always_asks();
    let app = app_history(&model, &history(Mode::Working));
    let theirs = start_conversation(&app, AN, "Đi chơi Quận 1").await;
    let calls_before = model.calls();

    let mine = post(
        &app,
        "/agent/suggest",
        with_conversation(ask("Cho mình xem"), &theirs),
    )
    .await;
    assert_problem(&mine, ProblemType::ConversationNotFound);
    assert_eq!(model.calls(), calls_before);

    let unknown = post(
        &app,
        "/agent/suggest",
        with_conversation(ask("Cho mình xem"), UNKNOWN_ID),
    )
    .await;
    assert_eq!(
        mine.json, unknown.json,
        "same body for someone else's and an unknown id"
    );

    let read = get_as(&app, LINH, &format!("/agent/conversations/{theirs}")).await;
    assert_problem(&read, ProblemType::ConversationNotFound);
    assert_eq!(read.json, unknown.json);
}

#[tokio::test]
async fn s2_6b_conversation_checked_before_the_model() {
    let model = Scripted::new(vec![]);
    let app = app_history(&model, &history(Mode::Working));
    assert_problem(
        &post(
            &app,
            "/agent/suggest",
            with_conversation(ask("Mai đi"), UNKNOWN_ID),
        )
        .await,
        ProblemType::ConversationNotFound,
    );
    assert_problem(
        &post(
            &app,
            "/agent/schedule",
            with_conversation(plan_body("2026-12-05", &["p001"]), UNKNOWN_ID),
        )
        .await,
        ProblemType::ConversationNotFound,
    );
    assert_eq!(model.calls(), 0);
}

#[tokio::test]
async fn s2_6b_runs_after_the_place_ids_and_before_the_model_check() {
    // No model configured: 6b still answers first (step 6b before step 7).
    let app = build_app(
        &config(),
        base_state().with_conversations(history(Mode::Working)),
    );
    assert_problem(
        &post(
            &app,
            "/agent/suggest",
            with_conversation(ask("Mai đi"), UNKNOWN_ID),
        )
        .await,
        ProblemType::ConversationNotFound,
    );
    // An unknown place id is reported before the conversation (step 6 before 6b).
    let res = post(
        &app,
        "/agent/schedule",
        with_conversation(plan_body("2026-12-05", &["p999"]), UNKNOWN_ID),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), vec!["/placeIds/0"]);
}

#[tokio::test]
async fn s2_6b_503_when_the_database_is_unavailable() {
    let model = Scripted::new(vec![]);
    let app = app_history(&model, &history(Mode::Unavailable));
    assert_problem(
        &post(
            &app,
            "/agent/suggest",
            with_conversation(ask("Mai đi"), UNKNOWN_ID),
        )
        .await,
        ProblemType::DatabaseUnavailable,
    );
    assert_problem(
        &post(
            &app,
            "/agent/schedule",
            with_conversation(plan_body("2026-12-05", &["p001"]), UNKNOWN_ID),
        )
        .await,
        ProblemType::DatabaseUnavailable,
    );
    assert_eq!(model.calls(), 0);
}

#[tokio::test]
async fn s4_1_first_turn_creates_a_conversation() {
    let model = Scripted::new(vec![question("Bạn đi ngày nào?")]);
    let app = app_history(&model, &history(Mode::Working));
    let t = turn(&app, ask("  Mai đi 4 người  ")).await;
    let id = t.accepted["conversationId"].as_str().unwrap();

    let read = get_as(&app, LINH, &format!("/agent/conversations/{id}")).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.json);
    assert_eq!(read.json["id"], id);
    assert_eq!(read.json["title"], "Mai đi 4 người");
    let messages = read.json["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["id"], t.accepted["messageId"]);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["kind"], "text");
    assert_eq!(messages[0]["text"], "  Mai đi 4 người  ");
    assert_eq!(messages[0]["payload"], Value::Null);
    assert_eq!(messages[1], t.reply);
    assert_question(&messages[1], "Bạn đi ngày nào?");
}
#[tokio::test]
async fn s4_1_the_title_is_cut_to_80_characters() {
    let app = app_history(&always_asks(), &history(Mode::Working));
    let text = format!("  {}", "ệ".repeat(100));
    let id = start_conversation(&app, LINH, &text).await;
    let list = get_as(&app, LINH, "/agent/conversations").await;
    let first = &list.json["conversations"][0];
    assert_eq!(first["id"], id.as_str());
    assert_eq!(first["title"], "ệ".repeat(80));
}

#[tokio::test]
async fn s4_1_a_later_turn_goes_into_the_same_conversation() {
    let model = Scripted::new(vec![question("Mấy người?"), candidates(&["p126"])]);
    let app = app_history(&model, &history(Mode::Working));
    let id = start_conversation(&app, LINH, "Mai đi chơi").await;
    let body = json!({
        "messages": [
            { "role": "user", "text": "Mai đi chơi" },
            { "role": "assistant", "text": "Mấy người?" },
            { "role": "user", "text": "4 người" }
        ],
        "conversationId": id
    });
    let t = turn(&app, body).await;
    assert_eq!(t.reply["kind"], "candidates");
    assert_eq!(t.accepted["conversationId"], id.as_str());

    let read = get_as(&app, LINH, &format!("/agent/conversations/{id}")).await;
    let messages = read.json["messages"].as_array().unwrap();
    let kinds: Vec<&str> = messages
        .iter()
        .map(|m| m["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["text", "question", "text", "candidates"]);
    assert_eq!(messages[2]["text"], "4 người");
    assert_eq!(messages[3], t.reply);
    let payload = messages[3]["payload"].as_object().unwrap();
    let mut keys: Vec<&str> = payload.keys().map(String::as_str).collect();
    keys.sort_unstable();
    // Section 4.7, changed on 14 Dec 2026: the plan's limit use is stored with the offer.
    assert_eq!(
        keys,
        [
            "candidates",
            "limitReached",
            "request",
            "seconds",
            "toolCalls",
            "warnings"
        ]
    );
    assert_eq!(read.json["title"], "Mai đi chơi");
}

#[tokio::test]
async fn s4_1_answers_are_stored_as_pairs() {
    let model = Scripted::new(vec![question("Mấy giờ?")]);
    let app = app_history(&model, &history(Mode::Working));
    let text = "Bạn đi ngày nào?: Ngày mai\nMấy người?: 4 người";
    let pairs = json!([
        { "question": "Bạn đi ngày nào?", "answer": "Ngày mai" },
        { "question": "Mấy người?", "answer": "4 người" }
    ]);
    let body = json!({
        "messages": [{ "role": "user", "text": text }],
        "answers": pairs
    });
    let t = turn(&app, body).await;
    let id = t.accepted["conversationId"].as_str().unwrap();
    let read = get_as(&app, LINH, &format!("/agent/conversations/{id}")).await;
    let user = &read.json["messages"][0];
    assert_eq!(user["role"], "user");
    assert_eq!(user["kind"], "answers");
    assert_eq!(user["text"], text);
    assert_eq!(user["payload"], pairs);
    // Section 4.1: the model does not read `answers`, only the message text.
    let seen = format!("{:?}", model.request(0));
    assert_eq!(seen.matches("Ngày mai").count(), 1, "{seen}");
}

#[tokio::test]
async fn s4_1_bad_conversation_id_is_validation() {
    let app = app_history(&Scripted::new(vec![]), &history(Mode::Working));
    for bad in [
        json!("{5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77}"),
        json!("5b1f8f0e2c6a4d7e9a430f6c2d1e8b77"),
        json!("urn:uuid:5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77"),
        json!("not-a-uuid"),
        json!(42),
    ] {
        let mut body = ask("Mai đi");
        body["conversationId"] = bad.clone();
        let res = post(&app, "/agent/suggest", body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), vec!["/conversationId"], "{bad}");

        let mut body = plan_body("2026-12-05", &["p001"]);
        body["conversationId"] = bad.clone();
        let res = post(&app, "/agent/schedule", body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), vec!["/conversationId"], "{bad}");
    }
}

#[tokio::test]
async fn s4_1_bad_answers_are_validation() {
    let app = app_history(&Scripted::new(vec![]), &history(Mode::Working));
    let pair = json!({ "question": "Q?", "answer": "A" });
    let cases = [
        (json!([]), vec!["/answers"]),
        (json!([pair, pair, pair, pair, pair]), vec!["/answers"]),
        (json!("Q?: A"), vec!["/answers"]),
        (
            json!([{ "question": "", "answer": "x".repeat(2001) }]),
            vec!["/answers/0/question", "/answers/0/answer"],
        ),
    ];
    for (answers, expected) in cases {
        let mut body = ask("Mai đi");
        body["answers"] = answers;
        let res = post(&app, "/agent/suggest", body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), expected);
    }
}

#[tokio::test]
async fn s2_8_a_message_that_cannot_be_saved_never_runs_the_model() {
    // The store reads but cannot write: `internal`, and no turn runs.
    let model = Scripted::new(vec![question("Ngày nào?")]);
    let app = app_history(&model, &history(Mode::FailingWrites));
    assert_problem(
        &post(&app, "/agent/suggest", ask("Mai đi")).await,
        ProblemType::Internal,
    );
    tokio::task::yield_now().await;
    assert_eq!(model.calls(), 0);

    // The store cannot be reached at all.
    let app = app_history(&model, &history(Mode::Unavailable));
    assert_problem(
        &post(&app, "/agent/suggest", ask("Mai đi")).await,
        ProblemType::DatabaseUnavailable,
    );
    tokio::task::yield_now().await;
    assert_eq!(model.calls(), 0);
}
#[tokio::test]
async fn s2_8_without_a_database_suggest_is_503() {
    // The Postgres history store, without a database.
    let model = Scripted::new(vec![question("Ngày nào?")]);
    let state = AppState::new(Db::disabled())
        .with_places(Arc::new(store()))
        .with_auth(JwtVerifier::new(Some(SECRET)))
        .with_model(model.clone());
    let app = build_app(&config(), state);
    assert_problem(
        &post(&app, "/agent/suggest", ask("Mai đi")).await,
        ProblemType::DatabaseUnavailable,
    );
    assert_problem(
        &post(
            &app,
            "/agent/suggest",
            with_conversation(ask("Mai đi"), UNKNOWN_ID),
        )
        .await,
        ProblemType::DatabaseUnavailable,
    );
    assert_problem(
        &get_as(&app, LINH, "/agent/conversations").await,
        ProblemType::DatabaseUnavailable,
    );
    tokio::task::yield_now().await;
    assert_eq!(model.calls(), 0);
}
#[test]
fn s4_1_the_contract_examples_are_a_202_and_4_7_messages() {
    let accepted = examples()
        .into_iter()
        .find(|e| e.get("messageId").is_some())
        .expect("the 202 example of section 4.1");
    let mut keys: Vec<&str> = accepted
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["contextLimit", "conversationId", "messageId"]);
    assert!(
        accepted["conversationId"]
            .as_str()
            .is_some_and(|id| id.len() == 36)
    );
    let message_id = accepted["messageId"].as_i64().unwrap();
    for r in reply_examples() {
        let mut keys: Vec<&str> = r.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "contextTokens",
                "createdAt",
                "id",
                "kind",
                "payload",
                "role",
                "text"
            ],
            "{r}"
        );
        assert!(r["id"].as_i64().is_some_and(|id| id > message_id), "{r}");
    }
}
#[tokio::test]
async fn s4_2_schedule_saved_into_the_conversation() {
    let model = Scripted::new(vec![
        candidates(&["p001", "p091", "p126"]),
        says(example_answer()),
    ]);
    let app = app_history(&model, &history(Mode::Working));
    let id = start_conversation(&app, LINH, "Mai đi bảo tàng").await;
    let t = schedule_turn(
        &app,
        with_conversation(plan_body("2026-12-05", &["p001", "p091", "p126"]), &id),
    )
    .await;
    assert_eq!(t.accepted["conversationId"], id.as_str());

    let read = get_as(&app, LINH, &format!("/agent/conversations/{id}")).await;
    let messages = read.json["messages"].as_array().unwrap();
    let kinds: Vec<&str> = messages
        .iter()
        .map(|m| m["kind"].as_str().unwrap())
        .collect();
    // Confirmation 1 picks among an offer (section 4.2 step 6c), so the agent offered first.
    assert_eq!(kinds, ["text", "candidates", "selection", "schedule"]);
    assert_eq!(messages[2]["id"], t.accepted["messageId"]);
    let last = &messages[3];
    assert_eq!(last, &t.reply);
    assert_eq!(last["role"], "assistant");
    assert_eq!(last["text"], last["payload"]["text"]);
    let example = examples()
        .into_iter()
        .find(|e| e.get("stops").is_some() && e.get("complete").is_some())
        .expect("the ScheduleReply example of section 3");
    // Section 3, changed on 14 Dec 2026: `seconds` is the turn's own time.
    assert_eq!(without_seconds(&last["payload"]), without_seconds(&example));
}

/// A ScheduleReply without its `seconds`, which differs from run to run; checks it is there.
fn without_seconds(reply: &Value) -> Value {
    let mut reply = reply.clone();
    let seconds = reply.as_object_mut().unwrap().remove("seconds");
    assert!(
        seconds
            .and_then(|s| s.as_f64())
            .is_some_and(|s| (0.0..90.0).contains(&s)),
        "{reply}"
    );
    reply
}

#[tokio::test]
async fn s2_5_400_without_a_conversation_id() {
    let model = Scripted::new(vec![]);
    let app = app_history(&model, &history(Mode::Working));
    for missing in [Value::Null, json!("absent")] {
        let mut body = plan_body("2026-12-05", &["p001", "p091", "p126"]);
        if missing.is_null() {
            body["conversationId"] = Value::Null;
        } else {
            body.as_object_mut().unwrap().remove("conversationId");
        }
        let res = post(&app, "/agent/schedule", body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), vec!["/conversationId"]);
    }
    // Every broken field is listed, the missing conversation with the rest.
    let res = post(
        &app,
        "/agent/schedule",
        json!({ "request": trip("2026-12-05"), "placeIds": [] }),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), vec!["/placeIds", "/conversationId"]);
    let list = get_as(&app, LINH, "/agent/conversations").await;
    assert_eq!(list.json, json!({ "conversations": [] }));
    assert_eq!(model.calls(), 0);
}

#[tokio::test]
async fn s4_6_lists_only_my_conversations_newest_first() {
    let app = app_history(&always_asks(), &history(Mode::Working));
    let first = start_conversation(&app, LINH, "Cuộc thứ nhất").await;
    let second = start_conversation(&app, LINH, "Cuộc thứ hai").await;
    start_conversation(&app, AN, "Cuộc của người khác").await;
    // A new turn moves the first conversation to the top.
    let t = turn(&app, with_conversation(ask("Thêm một lượt"), &first)).await;
    assert_eq!(t.accepted["conversationId"], first.as_str());

    let res = get_as(&app, LINH, "/agent/conversations").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.headers["content-type"], "application/json");
    let list = res.json["conversations"].as_array().unwrap();
    let ids: Vec<&str> = list.iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [first.as_str(), second.as_str()]);
    assert_eq!(list[0]["title"], "Cuộc thứ nhất");
    for c in list {
        let at = c["updatedAt"].as_str().unwrap();
        // RFC 3339 in UTC with milliseconds: `2026-12-05T02:14:09.512Z`.
        assert!(
            chrono::DateTime::parse_from_rfc3339(at).is_ok() && at.ends_with('Z') && at.len() == 24,
            "{at}"
        );
        assert_eq!(c.as_object().unwrap().len(), 3, "{c}");
    }
}

#[tokio::test]
async fn s4_6_at_most_50() {
    let app = app_history(&always_asks(), &history(Mode::Working));
    for i in 0..51 {
        start_conversation(&app, LINH, &format!("Cuộc {i}")).await;
    }
    let res = get_as(&app, LINH, "/agent/conversations").await;
    let list = res.json["conversations"].as_array().unwrap();
    assert_eq!(list.len(), 50);
    assert_eq!(list[0]["title"], "Cuộc 50");
}

#[tokio::test]
async fn s4_6_401_then_503() {
    let one = format!("/agent/conversations/{UNKNOWN_ID}");
    let app = app_history(&Scripted::new(vec![]), &history(Mode::Unavailable));
    for uri in ["/agent/conversations", one.as_str()] {
        let res = send_raw(&app, Request::get(uri).body(Body::empty()).unwrap()).await;
        assert_problem(&res, ProblemType::Unauthenticated);
        assert_problem(
            &get_as(&app, LINH, uri).await,
            ProblemType::DatabaseUnavailable,
        );
    }
    // Step 2 before step 3: a malformed id is 404 even when the database is down.
    assert_problem(
        &get_as(&app, LINH, "/agent/conversations/nope").await,
        ProblemType::ConversationNotFound,
    );
}

#[tokio::test]
async fn s4_7_reads_messages_in_order() {
    let model = Scripted::new(vec![
        question("Mấy người?"),
        candidates(&["p001", "p091", "p126"]),
        says(example_answer()),
    ]);
    let app = app_history(&model, &history(Mode::Working));
    let id = start_conversation(&app, LINH, "Mai đi").await;
    let body = json!({
        "messages": [
            { "role": "user", "text": "Mai đi" },
            { "role": "assistant", "text": "Mấy người?" },
            { "role": "user", "text": "Mấy người?: 4 người" }
        ],
        "answers": [{ "question": "Mấy người?", "answer": "4 người" }],
        "conversationId": id
    });
    let t = turn(&app, body).await;
    assert_eq!(t.reply["kind"], "candidates");
    scheduled(
        &app,
        with_conversation(plan_body("2026-12-05", &["p001", "p091", "p126"]), &id),
    )
    .await;

    let res = get_as(&app, LINH, &format!("/agent/conversations/{id}")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.headers["content-type"], "application/json");
    let messages = res.json["messages"].as_array().unwrap();
    let shape: Vec<(&str, &str)> = messages
        .iter()
        .map(|m| (m["role"].as_str().unwrap(), m["kind"].as_str().unwrap()))
        .collect();
    assert_eq!(
        shape,
        [
            ("user", "text"),
            ("assistant", "question"),
            ("user", "answers"),
            ("assistant", "candidates"),
            ("user", "selection"),
            ("assistant", "schedule"),
        ]
    );
    let times: Vec<&str> = messages
        .iter()
        .map(|m| m["createdAt"].as_str().unwrap())
        .collect();
    let mut sorted = times.clone();
    sorted.sort_unstable();
    assert_eq!(times, sorted);
    for m in messages {
        assert_eq!(m.as_object().unwrap().len(), 7, "{m}");
    }
    // `id` grows with each message; `contextTokens` is null here, as no call reported usage.
    let ids: Vec<i64> = messages
        .iter()
        .map(|m| m["id"].as_i64().expect("a positive integer id"))
        .collect();
    assert!(ids[0] >= 1, "{ids:?}");
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "{ids:?}");
    for m in messages {
        assert!(m.as_object().unwrap().contains_key("contextTokens"), "{m}");
        assert_eq!(m["contextTokens"], Value::Null, "{m}");
    }
}

#[tokio::test]
async fn s4_7_context_tokens_of_a_reply_and_null_elsewhere() {
    let model = Scripted::new(vec![
        with_usage(candidates(&["p001", "p091", "p126"]), 2000, 48),
        with_usage(says(example_answer()), 5000, 300),
    ]);
    let app = app_history(&model, &history(Mode::Working));
    let id = start_conversation(&app, LINH, "Mai đi").await;
    scheduled(
        &app,
        with_conversation(plan_body("2026-12-05", &["p001", "p091", "p126"]), &id),
    )
    .await;
    let read = get_as(&app, LINH, &format!("/agent/conversations/{id}")).await;
    let tokens: Vec<&Value> = read.json["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| &m["contextTokens"])
        .collect();
    // The user's messages and the schedule carry none; the suggest reply its `context.tokens`.
    assert_eq!(
        tokens,
        [&Value::Null, &json!(2048), &Value::Null, &Value::Null]
    );
}

#[tokio::test]
async fn s4_7_405_allow_get() {
    let one = format!("/agent/conversations/{UNKNOWN_ID}");
    let app = app_history(&Scripted::new(vec![]), &history(Mode::Working));
    for uri in ["/agent/conversations", one.as_str()] {
        for method in ["POST", "PUT", "DELETE", "PATCH"] {
            let req = Request::builder()
                .method(method)
                .uri(uri)
                .body(Body::empty())
                .unwrap();
            let res = send_raw(&app, req).await;
            assert_problem(&res, ProblemType::MethodNotAllowed);
            assert_eq!(res.headers["allow"], "GET, HEAD");
        }
    }
    let req = Request::head("/agent/conversations")
        .header("authorization", format!("Bearer {}", token(LINH)))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send_raw(&app, req).await.status, StatusCode::OK);
}

#[tokio::test]
async fn s4_7_malformed_id_is_the_same_404() {
    let app = app_history(&Scripted::new(vec![]), &history(Mode::Working));
    let unknown = get_as(&app, LINH, &format!("/agent/conversations/{UNKNOWN_ID}")).await;
    assert_problem(&unknown, ProblemType::ConversationNotFound);
    for bad in [
        "nope",
        "5b1f8f0e2c6a4d7e9a430f6c2d1e8b77",
        "%7B5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77%7D",
        "urn:uuid:5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77",
    ] {
        let res = get_as(&app, LINH, &format!("/agent/conversations/{bad}")).await;
        assert_problem(&res, ProblemType::ConversationNotFound);
        assert_eq!(res.json, unknown.json, "{bad}");
    }
}

#[test]
fn s4_7_the_example_uses_the_kinds_of_its_table() {
    let example = examples()
        .into_iter()
        .find(|e| e.get("messages").is_some() && e.get("title").is_some())
        .expect("the 4.7 example");
    for m in example["messages"].as_array().unwrap() {
        let kind = m["kind"].as_str().unwrap();
        assert!(
            ["text", "answers", "question", "candidates", "schedule"].contains(&kind),
            "{m}"
        );
        assert_eq!(m["payload"].is_null(), kind == "text", "{m}");
    }
}

// ---------- 4.1 the background turn ----------

#[tokio::test]
async fn s4_1_202_then_the_reply_arrives() {
    let gate = Arc::new(Notify::new());
    let reply = Reply {
        usage: Some(Usage {
            prompt_tokens: 3000,
            completion_tokens: 120,
        }),
        ..say(json!({ "kind": "question", "text": "Bạn đi mấy người?" }))
    };
    let model = Scripted::new(vec![Step::Gated(gate.clone(), reply)]);
    let app = app_history(&model, &history(Mode::Working));

    let res = post(&app, "/agent/suggest", ask("  Mai đi chơi  ")).await;
    let (id, message_id) = accepted(&res);
    assert_eq!(res.json["contextLimit"], 65536);

    // The user's message is in the conversation as the `202` returns; the reply is not.
    let before = messages_of(&app, LINH, &id).await;
    assert_eq!(before.len(), 1, "{before:?}");
    assert_eq!(before[0]["id"], message_id);
    assert_eq!(before[0]["role"], "user");
    assert_eq!(before[0]["text"], "  Mai đi chơi  ");
    assert_eq!(before[0]["contextTokens"], Value::Null);
    let list = get_as(&app, LINH, "/agent/conversations").await;
    assert_eq!(list.json["conversations"][0]["title"], "Mai đi chơi");

    gate.notify_one();
    let reply = reply_after(&app, LINH, &id, message_id).await;
    assert_eq!(reply["kind"], "question");
    assert_eq!(reply["text"], "Bạn đi mấy người?");
    assert_question_payload(&reply["payload"]);
    assert_eq!(reply["contextTokens"], 3120);
    assert_eq!(messages_of(&app, LINH, &id).await.len(), 2);
    assert_eq!(model.calls(), 1);
}

#[tokio::test]
async fn s4_1_an_existing_conversation_gets_the_turn() {
    let model = always_asks();
    let app = app_history(&model, &history(Mode::Working));
    let first = turn(&app, ask("Mai đi")).await;
    let id = first.accepted["conversationId"]
        .as_str()
        .unwrap()
        .to_string();
    let reply_id = first.reply["id"].as_i64().unwrap();
    assert!(reply_id > first.accepted["messageId"].as_i64().unwrap());

    let body = json!({
        "messages": [
            { "role": "user", "text": "Mai đi" },
            { "role": "assistant", "text": "Ngày nào?" },
            { "role": "user", "text": "Ngày 5/12" }
        ],
        "conversationId": id
    });
    let second = turn(&app, body).await;
    assert_eq!(second.accepted["conversationId"], id.as_str());
    assert!(second.accepted["messageId"].as_i64().unwrap() > reply_id);
    let all = messages_of(&app, LINH, &id).await;
    let shape: Vec<(&str, &str)> = all
        .iter()
        .map(|m| (m["role"].as_str().unwrap(), m["kind"].as_str().unwrap()))
        .collect();
    assert_eq!(
        shape,
        [
            ("user", "text"),
            ("assistant", "question"),
            ("user", "text"),
            ("assistant", "question"),
        ]
    );
    let ids: Vec<i64> = all.iter().map(|m| m["id"].as_i64().unwrap()).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "{ids:?}");
}

#[tokio::test]
async fn s4_1_past_120_seconds_the_turn_ends_with_agent_failed() {
    // The agent's own 90 s stay; only the turn's limit is short, so the turn limit decides.
    let model = Scripted::new(vec![Step::Hang]);
    let app = build_app(
        &config(),
        base_state()
            .with_model(model.clone())
            .with_agent_turn_timeout(Duration::from_millis(50)),
    );
    let t = turn(&app, ask("Mai đi")).await;
    assert_error_message(&t.reply, ProblemType::AgentFailed);
    let id = t.accepted["conversationId"].as_str().unwrap();
    assert_eq!(messages_of(&app, LINH, id).await.len(), 2);
}

#[test]
fn s4_1_the_turn_limit_is_the_contracts_120_seconds() {
    let doc = contract();
    let start = doc.find("### 4.1").expect("section 4.1");
    let end = doc.find("### 4.2").expect("section 4.2");
    assert!(doc[start..end].contains("**120 giây**"));
    let state = AppState::new(Db::disabled());
    assert_eq!(state.agent_turn_timeout, Duration::from_secs(120));
}

// ---------- 4.2 the selection and the background schedule turn ----------

/// A place store that finds the places but cannot load their menus (section 2, step 8).
struct NoMenus(InMemoryPlaceStore);

impl PlaceStore for NoMenus {
    fn places(&self, ids: &[String]) -> StoreFuture<'_, Vec<Place>> {
        self.0.places(ids)
    }
    fn search(&self, query: PlaceQuery) -> StoreFuture<'_, Vec<Place>> {
        self.0.search(query)
    }
    fn menus(&self, _place_ids: &[String]) -> StoreFuture<'_, Vec<MenuItem>> {
        Box::pin(std::future::ready(Err(StoreError::Unavailable)))
    }
    fn travel_times(&self, place_ids: &[String]) -> StoreFuture<'_, Vec<TravelTime>> {
        self.0.travel_times(place_ids)
    }
}

#[tokio::test]
async fn s2_5_400_validation_for_pinned_and_dropped_ids() {
    let app = app_with(&Scripted::new(vec![]));
    let mut body = plan_body("2026-12-05", &["p001", "p091", "p126"]);
    body["pinnedIds"] = json!(["p091", "p047", "p091", 7]);
    body["droppedIds"] = json!(["p047", "p001", "p047", "P060", "p0600"]);
    let res = post(&app, "/agent/schedule", body).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(
        pointers(&res),
        vec![
            "/pinnedIds/1",
            "/pinnedIds/2",
            "/pinnedIds/3",
            "/droppedIds/1",
            "/droppedIds/2",
            "/droppedIds/3",
            "/droppedIds/4"
        ]
    );

    let thirteen: Vec<String> = (100..113).map(|i| format!("p{i}")).collect();
    for (field, value) in [
        ("pinnedIds", json!("p091")),
        ("droppedIds", json!({ "p047": true })),
        ("droppedIds", json!(thirteen)),
    ] {
        let mut body = plan_body("2026-12-05", &["p001"]);
        body[field] = value;
        let res = post(&app, "/agent/schedule", body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), vec![format!("/{field}")]);
    }
}

#[tokio::test]
async fn s2_6_dropped_ids_are_not_looked_up() {
    // p999 is no place: as a dropped id it is only checked for its shape (section 4.2).
    let model = Scripted::new(vec![says(example_answer())]);
    let mut body = plan_body("2026-12-05", &["p001", "p091", "p126"]);
    body["droppedIds"] = json!(["p999"]);
    let plan = scheduled(&app_with(&model), body).await;
    assert_eq!(plan["complete"], true);
}

#[tokio::test]
async fn s2_6b_404_for_someone_elses_conversation_before_the_model() {
    let model = Scripted::new(vec![]);
    let theirs = Uuid::from_u128(0x7e7e_7e7e_7e7e_4e7e_8e7e_7e7e_7e7e_7e7e);
    let store = Arc::new(
        InMemoryConversationStore::new(Mode::Working).with_conversation(
            AN,
            theirs,
            "Của người khác",
        ),
    );
    let app = app_history(&model, &store);
    let mut body = plan_body("2026-12-05", &["p001"]);
    body["conversationId"] = json!(theirs.to_string());
    let res = post(&app, "/agent/schedule", body).await;
    assert_problem(&res, ProblemType::ConversationNotFound);
    let unknown = post(
        &app,
        "/agent/schedule",
        with_conversation(plan_body("2026-12-05", &["p001"]), UNKNOWN_ID),
    )
    .await;
    assert_eq!(res.json, unknown.json);
    tokio::task::yield_now().await;
    assert_eq!(model.calls(), 0);
}

#[tokio::test]
async fn s2_8_503_when_the_menus_cannot_be_loaded() {
    let model = Scripted::new(vec![says(example_answer())]);
    let history = seeded_history(Mode::Working);
    let state = base_state()
        .with_places(Arc::new(NoMenus(store())))
        .with_conversations(history.clone())
        .with_model(model.clone());
    let res = post(
        &build_app(&config(), state),
        "/agent/schedule",
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
    // Step 8 failed before the selection was saved: nothing in the conversation, no model call.
    let app = app_history(&model, &history);
    assert!(
        messages_after_offer(&app, LINH, &CONVERSATION.to_string())
            .await
            .is_empty()
    );
    tokio::task::yield_now().await;
    assert_eq!(model.calls(), 0);
}

#[tokio::test]
async fn s2_8_a_selection_that_cannot_be_saved_never_runs_the_model() {
    let model = Scripted::new(vec![says(example_answer())]);
    let app = app_history(&model, &seeded_history(Mode::FailingWrites));
    assert_problem(
        &post(&app, "/agent/schedule", plan_body("2026-12-05", &["p001"])).await,
        ProblemType::Internal,
    );
    tokio::task::yield_now().await;
    assert_eq!(model.calls(), 0);
}

#[tokio::test]
async fn s4_2_202_saves_the_selection_then_the_schedule() {
    let gate = Arc::new(Notify::new());
    let model = Scripted::new(vec![Step::Gated(gate.clone(), say(example_answer()))]);
    let app = app_with(&model);
    let mut body = plan_body("2026-12-05", &["p001", "p091", "p126"]);
    body["pinnedIds"] = json!(["p091"]);
    body["droppedIds"] = json!(["p047", "p060"]);
    let res = post(&app, "/agent/schedule", body).await;
    let (id, message_id) = accepted(&res);
    assert_eq!(id, CONVERSATION.to_string());
    assert_eq!(res.json["contextLimit"], 65536);

    // The selection is in the conversation as the `202` returns; the schedule is not.
    let before = messages_after_offer(&app, LINH, &id).await;
    assert_eq!(before.len(), 1, "{before:?}");
    let selection = &before[0];
    assert_eq!(selection["id"], message_id);
    assert_eq!(selection["role"], "user");
    assert_eq!(selection["kind"], "selection");
    assert_eq!(
        selection["text"],
        "Xếp lịch với 3 điểm: Bảo tàng Chứng tích Chiến tranh, Bánh mì Huỳnh Hoa, \
         Cà phê Vợt Cheo Leo. Ghim 1 điểm. Bỏ 2 điểm."
    );
    assert_eq!(
        selection["payload"],
        json!({
            "placeIds": ["p001", "p091", "p126"],
            "pinnedIds": ["p091"],
            "droppedIds": ["p047", "p060"]
        })
    );
    assert_eq!(selection["contextTokens"], Value::Null);

    gate.notify_one();
    let reply = reply_after(&app, LINH, &id, message_id).await;
    assert_eq!(reply["kind"], "schedule");
    assert!(reply["id"].as_i64().unwrap() > message_id);
    assert_eq!(reply["payload"]["complete"], true);
    assert_eq!(messages_after_offer(&app, LINH, &id).await.len(), 2);
    assert_eq!(model.calls(), 1);
}

#[tokio::test]
async fn s4_7_the_selection_lists_default_to_empty() {
    let model = Scripted::new(vec![says(example_answer())]);
    let app = app_with(&model);
    let mut body = plan_body("2026-12-05", &["p001", "p091", "p126"]);
    body["pinnedIds"] = Value::Null;
    let t = schedule_turn(&app, body).await;
    let messages = messages_after_offer(&app, LINH, &CONVERSATION.to_string()).await;
    let selection = &messages[0];
    assert_eq!(selection["id"], t.accepted["messageId"]);
    assert_eq!(
        selection["payload"],
        json!({ "placeIds": ["p001", "p091", "p126"], "pinnedIds": [], "droppedIds": [] })
    );
    assert_eq!(
        selection["text"],
        "Xếp lịch với 3 điểm: Bảo tàng Chứng tích Chiến tranh, Bánh mì Huỳnh Hoa, \
         Cà phê Vợt Cheo Leo."
    );
}

#[tokio::test]
async fn s4_2_agent_failed_ends_the_turn_with_an_error_message() {
    let model = Scripted::with_fallback(vec![], Some(say(json!({ "stops": [] }))));
    let t = schedule_turn(&app_with(&model), plan_body("2026-12-05", &["p001"])).await;
    assert_error_message(&t.reply, ProblemType::AgentFailed);
}

#[tokio::test]
async fn s4_2_a_gateway_error_ends_the_turn_with_agent_unavailable() {
    let model = Scripted::new(vec![Step::Fail(ModelError::Unavailable(
        "gateway answered 503".into(),
    ))]);
    let t = schedule_turn(&app_with(&model), plan_body("2026-12-05", &["p001"])).await;
    assert_error_message(&t.reply, ProblemType::AgentUnavailable);
    assert!(!t.reply["text"].as_str().unwrap().contains("503"));
}

#[tokio::test]
async fn s4_2_past_120_seconds_the_turn_ends_with_agent_failed() {
    // The agent's own 90 s stay; only the turn's limit is short, so the turn limit decides.
    let model = Scripted::new(vec![Step::Hang]);
    let app = build_app(
        &config(),
        base_state()
            .with_model(model.clone())
            .with_agent_turn_timeout(Duration::from_millis(50)),
    );
    let t = schedule_turn(&app, plan_body("2026-12-05", &["p001"])).await;
    assert_error_message(&t.reply, ProblemType::AgentFailed);
    let all = messages_after_offer(&app, LINH, &CONVERSATION.to_string()).await;
    let kinds: Vec<&str> = all.iter().map(|m| m["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["selection", "error"]);
}

#[test]
fn s4_2_the_turn_limit_is_the_contracts_120_seconds() {
    let doc = contract();
    let start = doc.find("### 4.2").expect("section 4.2");
    let end = doc.find("### 4.3").expect("section 4.3");
    assert!(doc[start..end].contains("**120 giây**"));
}

/// The names of these places in the data set (`data/places.json`), in this order.
fn names_of(ids: &[Value]) -> Vec<String> {
    let places: Vec<Place> = serde_json::from_str(&data_file("places.json")).unwrap();
    ids.iter()
        .map(|id| {
            let id = id.as_str().unwrap();
            places
                .iter()
                .find(|p| p.id == id)
                .unwrap_or_else(|| panic!("{id} is in the data set"))
                .name
                .clone()
        })
        .collect()
}

#[test]
fn s4_7_selection_text_is_the_contract_example() {
    let example = examples()
        .into_iter()
        .find(|e| e.get("kind") == Some(&json!("selection")))
        .expect("the selection example of section 4.7");
    assert_eq!(example["role"], "user");
    let payload = &example["payload"];
    let names = names_of(payload["placeIds"].as_array().unwrap());
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let text = selection_text(
        &names,
        payload["pinnedIds"].as_array().unwrap().len(),
        payload["droppedIds"].as_array().unwrap().len(),
    );
    assert_eq!(text, example["text"].as_str().unwrap());
}

#[test]
fn s4_7_selection_text_without_pins_or_drops() {
    assert_eq!(selection_text(&["A"], 0, 0), "Xếp lịch với 1 điểm: A.");
    assert_eq!(
        selection_text(&["A", "B"], 2, 0),
        "Xếp lịch với 2 điểm: A, B. Ghim 2 điểm."
    );
    assert_eq!(
        selection_text(&["A", "B"], 0, 12),
        "Xếp lịch với 2 điểm: A, B. Bỏ 12 điểm."
    );
}

#[test]
fn s4_7_selection_text_names_five_places_then_counts() {
    let names = ["A", "B", "C", "D", "E"];
    assert_eq!(
        selection_text(&names, 0, 0),
        "Xếp lịch với 5 điểm: A, B, C, D, E."
    );
    let twelve: Vec<String> = (1..=12).map(|i| format!("N{i}")).collect();
    let twelve: Vec<&str> = twelve.iter().map(String::as_str).collect();
    assert_eq!(
        selection_text(&twelve, 12, 12),
        "Xếp lịch với 12 điểm: N1, N2, N3, N4, N5 và 7 điểm khác. Ghim 12 điểm. Bỏ 12 điểm."
    );
}

#[test]
fn s4_7_selection_text_cuts_each_name_to_60_characters() {
    let long = "ệ".repeat(100);
    let names = [long.as_str(); 12];
    let text = selection_text(&names, 12, 12);
    let cut = "ệ".repeat(60);
    assert_eq!(
        text,
        format!(
            "Xếp lịch với 12 điểm: {cut}, {cut}, {cut}, {cut}, {cut} và 7 điểm khác. \
             Ghim 12 điểm. Bỏ 12 điểm."
        )
    );
    // Section 4.1: a user message is at most 2000 characters, whatever the user chose.
    assert!(text.chars().count() <= 2000);
}

// ---------- 4.4 / 4.5: the profile, the forecast, the rain rule and the group amounts ----------

/// 16 forecast days from `first`: every day `percent` rain at 11:00 and 5% in every other hour.
fn wet_at_eleven(first: chrono::NaiveDate, percent: u64) -> Vec<u8> {
    let days: Vec<String> = first
        .iter_days()
        .take(16)
        .map(|d| d.format("%Y-%m-%d").to_string())
        .collect();
    let mut time = Vec::new();
    let mut rain = Vec::new();
    for d in &days {
        for h in 0..24 {
            time.push(format!("{d}T{h:02}:00"));
            rain.push(if h == 11 { percent } else { 5 });
        }
    }
    json!({
        "daily": {
            "time": days,
            "weather_code": vec![61; 16],
            "precipitation_probability_max": vec![percent; 16],
            "precipitation_sum": vec![4.2; 16],
            "temperature_2m_max": vec![31.5; 16],
            "temperature_2m_min": vec![24.1; 16],
        },
        "hourly": { "time": time, "precipitation_probability": rain },
    })
    .to_string()
    .into_bytes()
}

/// `app_with`, on 2026-12-05 with `percent` rain at 11:00, and LINH's profile of two interests.
async fn app_briefed(model: &Arc<Scripted>, percent: u64) -> Router {
    use atp_api::{
        travel_profile::{
            model::TravelProfileInput,
            store::{InMemoryTravelProfileStore, TravelProfileStore},
        },
        weather::source::FixedWeatherSource,
    };
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
    let now = today.and_hms_opt(1, 0, 0).unwrap().and_utc();
    let profiles = InMemoryTravelProfileStore::default();
    profiles.insert_account(LINH);
    profiles
        .put(
            LINH,
            TravelProfileInput {
                interests: vec!["history", "cafe"],
                pace: None,
                daily_budget: None,
                free_times: vec![],
            },
        )
        .await
        .unwrap();
    build_app(
        &config(),
        base_state()
            .with_model(model.clone())
            .with_travel_profiles(Arc::new(profiles))
            .with_weather(
                Arc::new(FixedWeatherSource::new(Ok(wet_at_eleven(today, percent)))),
                Arc::new(move || now),
            ),
    )
}

#[tokio::test]
async fn s4_4_get_profile_and_get_weather_answer_from_what_the_server_read() {
    let model = Scripted::new(vec![
        calls("get_profile", json!({})),
        calls("get_weather", json!({})),
        // Away from the wet hour: p091 is outdoors.
        says(json!({ "stops": [
            { "placeId": "p091", "start": "13:00", "end": "13:45", "items": [] }
        ]})),
    ]);
    let plan = scheduled(
        &app_briefed(&model, 85).await,
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["complete"], true, "{plan}");

    // `get_profile` is a tool of 4.1 only: in 4.2 the model is told there is no such tool.
    let sent = model.request(2);
    let profile = tool_results(&sent, "call-get_profile");
    assert!(profile[0].contains("error"), "{}", profile[0]);
    let weather: Value = serde_json::from_str(tool_results(&sent, "call-get_weather")[0]).unwrap();
    assert_eq!(weather["day"], "2026-12-05");
    assert_eq!(weather["rainyHours"], json!(["11:00"]));
    assert_eq!(weather["rainRuleApplies"], true);
    // The wet hours and the outdoor place reach the model through the server's seeded calls,
    // never through the brief (section 4.4 "Mở lượt 4.2").
    let Some(Message::User(brief)) = sent.get(1) else {
        panic!("no schedule brief");
    };
    assert!(!brief.contains("11:00"), "{brief}");
    assert!(!brief.contains("indoorOutdoor"), "{brief}");
    let seeded = seeded_calls(&model);
    let weather = &seeded.iter().find(|c| c.0 == "get_weather").unwrap().2;
    assert_eq!(weather["rainyHours"], json!(["11:00"]));
    let menus = &seeded.iter().find(|c| c.0 == "get_menu").unwrap().2;
    let p091 = menus["menus"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["placeId"] == "p091")
        .unwrap();
    assert_eq!(p091["indoorOutdoor"], "outdoor");
}

#[tokio::test]
async fn s4_4_suggest_reads_the_callers_profile_through_get_profile() {
    let model = Scripted::new(vec![
        calls("get_profile", json!({})),
        calls("get_weather", json!({ "day": "2026-12-05" })),
        says(json!({ "kind": "question", "text": "Bạn đi mấy người?" })),
    ]);
    let app = app_briefed(&model, 85).await;
    let turn = turn(&app, ask("Thứ Bảy này đi đâu")).await;
    assert_eq!(turn.reply["kind"], "question", "{}", turn.reply);
    let sent = model.request(2);
    let profile: Value = serde_json::from_str(tool_results(&sent, "call-get_profile")[0]).unwrap();
    // Interests and visited places only: nothing that names the person.
    assert_eq!(
        profile,
        json!({ "interests": ["history", "cafe"], "visitedPlaceIds": [] })
    );
    let weather: Value = serde_json::from_str(tool_results(&sent, "call-get_weather")[0]).unwrap();
    assert_eq!(weather["rainyHours"], json!(["11:00"]));
}

#[tokio::test]
async fn s4_5_an_outdoor_stop_in_the_rain_is_sent_back_for_repair() {
    // The section 3 example has the outdoor p091 at 11:00–11:45, the wet hour.
    let moved = json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [{ "itemId": "p001-m1", "quantity": 1 }] },
        { "placeId": "p091", "start": "12:00", "end": "12:45", "items": [{ "itemId": "p091-m1", "quantity": 1 }] }
    ]});
    let model = Scripted::new(vec![says(example_answer()), says(moved)]);
    let plan = scheduled(
        &app_briefed(&model, 85).await,
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["complete"], true, "{plan}");
    assert_eq!(plan["stops"][1]["start"], "12:00");
    let Some(Message::User(feedback)) = model.request(1).last().cloned() else {
        panic!("the repair round did not tell the model what was wrong");
    };
    assert!(feedback.contains("rain-outdoor"), "{feedback}");
}

#[tokio::test]
async fn s4_5_rain_of_exactly_60_percent_is_allowed() {
    let model = Scripted::new(vec![says(example_answer())]);
    let plan = scheduled(
        &app_briefed(&model, 60).await,
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["violations"], json!([]), "{plan}");
    assert_eq!(model.calls(), 1);
}

/// The RuleWarning example of section 3, read from the contract.
fn rule_warning_example() -> Value {
    examples_between("### RuleWarning", "### Question")
        .into_iter()
        .next()
        .expect("the RuleWarning example of section 3")
}

#[tokio::test]
async fn s4_5_without_a_forecast_an_outdoor_stop_is_a_rule_warning_not_a_violation() {
    // No weather source: the rain at the outdoor p091 (11:00–11:45) cannot be checked.
    let model = Scripted::new(vec![says(example_answer())]);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["violations"], json!([]), "{plan}");
    assert_eq!(plan["complete"], true);
    assert_eq!(plan["ruleWarnings"], json!([rule_warning_example()]));
    // A warning is not sent back to the model for repair.
    assert_eq!(model.calls(), 1);
}

#[tokio::test]
async fn s4_5_an_indoor_stop_without_a_forecast_has_no_rule_warning() {
    let model = Scripted::new(vec![says(without_p091())]);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["complete"], true, "{plan}");
    assert_eq!(plan["ruleWarnings"], json!([]));
}

#[tokio::test]
async fn s4_5_with_a_forecast_there_is_no_rule_warning() {
    let model = Scripted::new(vec![says(example_answer())]);
    let plan = scheduled(
        &app_briefed(&model, 60).await,
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["violations"], json!([]), "{plan}");
    assert_eq!(plan["ruleWarnings"], json!([]));
}

#[tokio::test]
async fn s4_5_a_schedule_over_the_group_total_or_a_member_cap_is_a_draft() {
    // The example costs 166.000 each, 664.000 for the four of them.
    let mut request = trip("2026-12-05");
    request["groupBudgetVnd"] = json!(600_000);
    request["memberCapsVnd"] = json!([400_000, 150_000]);
    let model = Scripted::with_fallback(vec![], Some(say(example_answer())));
    let plan = scheduled(
        &app_with(&model),
        schedule_body(&request, &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(plan["complete"], false);
    let rules: Vec<&str> = plan["violations"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v["rule"].as_str())
        .collect();
    assert_eq!(rules, ["over-budget", "over-group-budget"]);
    assert_eq!(plan["violations"][0]["limitVnd"], 150_000);
    assert_eq!(plan["violations"][1]["amountVnd"], 664_000);
    assert_eq!(plan["violations"][1]["limitVnd"], 600_000);
    assert_eq!(plan["cost"]["budgetPerPersonVnd"], 150_000);
    assert_eq!(plan["cost"]["groupBudgetVnd"], 600_000);
}

#[tokio::test]
async fn s4_4_the_limits_are_those_of_the_contract() {
    // Section 4.4, as the course brief fixes them: 12 tool calls, 2 repair rounds, 90 seconds.
    let doc = contract();
    let limits = &doc[doc.find("### 4.4").unwrap()..doc.find("### 4.5").unwrap()];
    assert!(limits.contains(&format!(
        "**{} lần gọi tool**",
        atp_api::agent::run::MAX_TOOL_CALLS
    )));
    assert!(limits.contains(&format!(
        "**{} giây**",
        atp_api::agent::run::DEADLINE.as_secs()
    )));
    assert!(limits.contains(&format!("**{} vòng**", atp_api::agent::run::REPAIR_ROUNDS)));
    assert_eq!(atp_api::agent::run::DEADLINE.as_secs(), 90);
    // And the seven tools of its table are the ones the model is offered.
    let mut offered: Vec<String> = atp_api::agent::tools::suggest_specs()
        .into_iter()
        .chain(atp_api::agent::tools::schedule_specs())
        .filter_map(|s| s["function"]["name"].as_str().map(str::to_string))
        .collect();
    offered.sort();
    offered.dedup();
    assert_eq!(offered.len(), 7);
    for name in &offered {
        assert!(
            limits.contains(&format!("| `{name}`")),
            "{name} is not in the table of 4.4"
        );
    }
}

// ---------- section 4.1 "Đủ điểm cho cả khung giờ" ----------

/// Every place and menu item of the data set, no travel times: enough places for 8.
fn full_store() -> InMemoryPlaceStore {
    static STORE: OnceLock<InMemoryPlaceStore> = OnceLock::new();
    STORE
        .get_or_init(|| InMemoryPlaceStore {
            places: serde_json::from_str(&data_file("places.json")).unwrap(),
            menu: serde_json::from_str(&data_file("menu_items.json")).unwrap(),
            travel: Vec::new(),
            unavailable: false,
        })
        .clone()
}

/// The backticked sentence of the contract's section 4.1 that starts with `start`.
/// The sentence of section 4.4 in backticks that starts with `start`.
fn sentence_of_4_4(start: &str) -> String {
    let doc = contract();
    let section = &doc[doc.find("### 4.4").unwrap()..doc.find("### 4.5").unwrap()];
    let from = section
        .find(&format!("`{start}"))
        .unwrap_or_else(|| panic!("4.4 has no sentence starting with {start}"));
    let rest = &section[from + 1..];
    rest[..rest.find('`').unwrap()].to_string()
}

fn sentence_of_4_1(start: &str) -> String {
    let doc = contract();
    let section = &doc[doc.find("### 4.1").unwrap()..doc.find("### 4.2").unwrap()];
    let from = section
        .find(&format!("`{start}"))
        .unwrap_or_else(|| panic!("4.1 has no sentence starting with {start}"));
    let rest = &section[from + 1..];
    rest[..rest.find('`').unwrap()].to_string()
}

/// The `reason` of a place the server added (section 4.1).
fn added_reason() -> String {
    sentence_of_4_1("Server thêm")
}

/// The warning of a list of `n` places short of the `wanted` its trip's hours ask for (section
/// 4.1: 8 up to 8 hours, one more per full hour after that, at most 12).
fn short_list_warning(n: usize, day: &str, wanted: usize) -> String {
    sentence_of_4_1("Chỉ có <n>")
        .replace("<n>", &n.to_string())
        .replace("<day>", day)
        .replace("<m>", &wanted.to_string())
}

/// The place `id` of the data set.
fn place_of(id: &str) -> Place {
    full_store()
        .places
        .into_iter()
        .find(|p| p.id == id)
        .unwrap_or_else(|| panic!("{id} is not in the data"))
}

/// Section 4.1 "Bữa ăn": a `restaurant` or `street_food` place open on `key` for at least 30
/// minutes in a row inside `window` (minutes since midnight).
fn eats_at(id: &str, key: &str, window: (u32, u32)) -> bool {
    let p = place_of(id);
    matches!(p.category.as_str(), "restaurant" | "street_food")
        && p.ranges(key)
            .into_iter()
            .any(|(open, close)| close.min(window.1).saturating_sub(open.max(window.0)) >= 30)
}

/// The meal windows of section 4.5 "Ngày đi hợp lý": lunch 11:00–13:30, dinner 18:00–20:30.
const LUNCH: (u32, u32) = (11 * 60, 13 * 60 + 30);
const DINNER: (u32, u32) = (18 * 60, 20 * 60 + 30);

/// The candidates of a `candidates` reply, and the ids the server added.
fn split_offer(reply: &Value) -> (Vec<String>, Vec<String>) {
    assert_eq!(reply["kind"], "candidates", "{reply}");
    let list = reply["payload"]["candidates"].as_array().unwrap();
    let mut picked = Vec::new();
    let mut added = Vec::new();
    for c in list {
        let id = c["placeId"].as_str().unwrap().to_string();
        match c.get("addedByServer") {
            None => {
                assert!(
                    added.is_empty(),
                    "an added place came before a pick: {reply}"
                );
                picked.push(id);
            }
            Some(flag) => {
                assert_eq!(flag, true, "{c}");
                assert_eq!(c["score"], 0, "{c}");
                assert_eq!(c["reason"], added_reason().as_str(), "{c}");
                added.push(id);
            }
        }
    }
    (picked, added)
}

/// Open on the weekday `key` and with a menu item, in the data set.
fn eligible(id: &str, key: &str) -> bool {
    let data = full_store();
    let open = data
        .places
        .iter()
        .any(|p| p.id == id && !p.ranges(key).is_empty());
    open && data.menu.iter().any(|m| m.place_id == id)
}

#[tokio::test]
async fn s4_1_three_picks_for_12_hours_are_topped_up_to_12_meals_first_then_the_turns_search() {
    let model = Scripted::new(vec![
        calls(
            "search_places",
            json!({ "category": "cafe", "day": "2026-12-05" }),
        ),
        says(json!({
            "kind": "candidates", "text": "Mình chọn ba điểm.",
            "request": trip("2026-12-05"),
            "candidates": [
                { "placeId": "p001", "score": 9, "reason": "Bảo tàng trong nhà." },
                { "placeId": "p091", "score": 8, "reason": "Bánh mì nổi tiếng." },
                { "placeId": "p126", "score": 7, "reason": "Cà phê lâu đời." }
            ]
        })),
    ]);
    let app = build_app(
        &config(),
        base_state()
            .with_places(Arc::new(full_store()))
            .with_model(model.clone()),
    );
    let t = turn(&app, ask("Mai đi 4 người")).await;
    let (picked, added) = split_offer(&t.reply);
    assert_eq!(picked, ["p001", "p091", "p126"]);
    // 09:00–21:00 is 12 hours: 12 places, where a trip of up to 8 hours gets 8.
    assert_eq!(picked.len() + added.len(), 12, "{}", t.reply);
    let all = [picked.clone(), added.clone()].concat();

    // Meals first. The trip has lunch and dinner and the picks hold one place to eat (p091):
    // the first additions are places to eat, until each meal has two on the list.
    let meal_additions: Vec<&String> = added
        .iter()
        .take_while(|id| eats_at(id, "sat", LUNCH) || eats_at(id, "sat", DINNER))
        .collect();
    assert!(!meal_additions.is_empty(), "{}", t.reply);
    for (meal, window) in [("lunch", LUNCH), ("dinner", DINNER)] {
        let on_the_list = all.iter().filter(|id| eats_at(id, "sat", window)).count();
        assert!(on_the_list >= 2, "{meal}: {on_the_list} in {}", t.reply);
    }

    // Then the cafés the search found, in the order the model saw them, while the list holds
    // fewer than 3 cafés (p126 is one already).
    let Some(Message::Tool { content, .. }) = model.request(1).last().cloned() else {
        panic!("the model did not get the search result");
    };
    let result: Value = serde_json::from_str(&content).unwrap();
    let found: Vec<String> = result["places"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["placeId"].as_str().unwrap().to_string())
        .filter(|id| !picked.contains(id))
        .take(2)
        .collect();
    assert_eq!(found.len(), 2);
    let after_meals = &added[meal_additions.len()..];
    assert_eq!(after_meals[..2], found[..], "{}", t.reply);

    // Variety: the data has 12 categories, so none takes more than 3 of the 12 places.
    for id in &all {
        let category = place_of(id).category;
        let same = all
            .iter()
            .filter(|other| place_of(other).category == category)
            .count();
        assert!(same <= 3, "{same} places of {category}: {}", t.reply);
    }
    // 2026-12-05 is a Saturday: every addition is open then and has a menu item.
    for id in &added {
        assert!(eligible(id, "sat"), "{id} is not eligible");
    }
    let mut distinct = all.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), 12);
    assert_eq!(t.reply["payload"]["warnings"], json!([]));
}

/// Eight museums open on Saturday 2026-12-05, as the model's picks.
const EIGHT_MUSEUMS: [&str; 8] = [
    "p001", "p003", "p004", "p005", "p006", "p007", "p008", "p009",
];

/// The offer after the model picks `EIGHT_MUSEUMS` for a trip of these hours.
async fn eight_museums_for(start: &str, end: &str) -> (Vec<String>, Vec<String>, Value) {
    for id in EIGHT_MUSEUMS {
        assert!(eligible(id, "sat"), "{id}");
    }
    let picks: Vec<Value> = EIGHT_MUSEUMS
        .iter()
        .map(|id| json!({ "placeId": id, "score": 6, "reason": "Hợp với chuyến đi." }))
        .collect();
    let mut request = trip("2026-12-05");
    request["start"] = json!(start);
    request["end"] = json!(end);
    let model = Scripted::new(vec![says(json!({
        "kind": "candidates", "text": "Tám điểm.",
        "request": request, "candidates": picks
    }))]);
    let app = build_app(
        &config(),
        base_state()
            .with_places(Arc::new(full_store()))
            .with_model(model.clone()),
    );
    let t = turn(&app, ask("Mai đi")).await;
    let (picked, added) = split_offer(&t.reply);
    (picked, added, t.reply)
}

#[tokio::test]
async fn s4_1_eight_picks_for_a_short_trip_without_a_meal_get_no_addition() {
    // 13:30–19:30: 6 hours want 8 places; it starts after lunch and ends before dinner.
    let (picked, added, reply) = eight_museums_for("13:30", "19:30").await;
    assert_eq!(picked, EIGHT_MUSEUMS);
    assert!(added.is_empty(), "{reply}");
    assert_eq!(reply["payload"]["warnings"], json!([]));
}

#[tokio::test]
async fn s4_1_a_list_long_enough_still_gets_two_places_to_eat_for_its_meal() {
    // 09:00–17:00: 8 hours want 8 places and the model gave 8, but none to eat lunch at.
    let (picked, added, reply) = eight_museums_for("09:00", "17:00").await;
    assert_eq!(picked, EIGHT_MUSEUMS);
    assert_eq!(added.len(), 2, "{reply}");
    for id in &added {
        assert!(eats_at(id, "sat", LUNCH), "{id} serves no lunch: {reply}");
        assert!(eligible(id, "sat"), "{id} is not eligible");
    }
}

#[tokio::test]
async fn s4_1_each_hour_past_eight_wants_one_more_place() {
    // 10:00–20:00 is 10 hours: 10 places. It has lunch and dinner, so 4 places to eat at most
    // come on top of the 8 picks, never past 12.
    let (picked, added, reply) = eight_museums_for("10:00", "20:00").await;
    assert_eq!(picked.len(), 8);
    let total = picked.len() + added.len();
    assert!((10..=12).contains(&total), "{total}: {reply}");
    let all = [picked, added].concat();
    for (meal, window) in [("lunch", LUNCH), ("dinner", DINNER)] {
        let on_the_list = all.iter().filter(|id| eats_at(id, "sat", window)).count();
        assert!(on_the_list >= 2, "{meal}: {on_the_list} in {reply}");
    }
}

#[tokio::test]
async fn s4_1_only_5_eligible_places_give_5_and_the_reason() {
    // 2026-12-07 is a Monday: p002 is closed, so the fixture has 5 places open that day.
    let model = Scripted::new(vec![says(json!({
        "kind": "candidates", "text": "Một điểm.",
        "request": trip("2026-12-07"),
        "candidates": [{ "placeId": "p001", "score": 9, "reason": "Bảo tàng trong nhà." }]
    }))]);
    let t = turn(&app_with(&model), ask("Thứ Hai đi")).await;
    let (picked, added) = split_offer(&t.reply);
    assert_eq!(picked, ["p001"]);
    // The two places to eat first (p091 for lunch and dinner, p098 for dinner), which here
    // are also the first by place id; no search this turn and no shared interest for the rest.
    assert_eq!(added, ["p091", "p098", "p126", "p130"]);
    assert_eq!(
        t.reply["payload"]["warnings"],
        json!([short_list_warning(5, "2026-12-07", 12)])
    );
}

#[tokio::test]
async fn s4_1_additions_without_a_search_go_by_shared_interests() {
    // LINH's profile holds history and cafe. p126 shares both; p001, p002 and p130 one; p098 none.
    let model = Scripted::new(vec![says(json!({
        "kind": "candidates", "text": "Một điểm.",
        "request": trip("2026-12-05"),
        "candidates": [{ "placeId": "p091", "score": 9, "reason": "Bánh mì nổi tiếng." }]
    }))]);
    let t = turn(&app_briefed(&model, 0).await, ask("Mai đi")).await;
    let (picked, added) = split_offer(&t.reply);
    assert_eq!(picked, ["p091"]);
    // p098 first: dinner has one place to eat (p091) and p098 is the other the fixture has.
    // No place of the fixture is left for lunch, so the rest go by shared interests.
    assert_eq!(added, ["p098", "p126", "p001", "p002", "p130"]);
    assert_eq!(
        t.reply["payload"]["warnings"],
        json!([short_list_warning(6, "2026-12-05", 12)])
    );
}

// ---------- section 3 "Lượt có nhóm", steps 6c and 6d ----------

/// Joins LINH's group and sets the lowest cap.
const MINH: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666);
/// Owns a group LINH is not in.
const KHOA: Uuid = Uuid::from_u128(0x0c7e_1d2c_1111_4222_8333_9444_5555_7777);
/// LINH's conversation whose latest offer was made for the group.
const GROUP_OFFER: Uuid = Uuid::from_u128(0x3c2d_1e0f_9a8b_4c7d_8e6f_5a4b_3c2d_1e20);

struct Group {
    trips: Arc<InMemoryTripStore>,
    /// LINH (owner) and MINH, 300.000đ for the group, MINH's cap 100.000đ.
    id: Uuid,
    /// KHOA's group, without LINH.
    other: Uuid,
}

async fn group() -> Group {
    let trips = Arc::new(InMemoryTripStore::default());
    for (user, name) in [(LINH, "Linh"), (MINH, "Minh"), (KHOA, "Khoa")] {
        trips.insert_account(user, name);
    }
    let new = |budget_vnd| NewTrip {
        name: "Cuối tuần".into(),
        budget_vnd,
    };
    let created = trips.create(LINH, new(300_000)).await.unwrap();
    let invite = created.invite.expect("a new trip has an invite").token;
    trips.join(MINH, invite).await.unwrap();
    trips
        .set_cap(MINH, created.id, MINH, Some(100_000))
        .await
        .unwrap();
    let other = trips.create(KHOA, new(9_000_000)).await.unwrap().id;
    Group {
        trips,
        id: created.id,
        other,
    }
}

/// The agent's offer of p001, p091 and p126, made for `trip` (4.7 `payload.tripId`).
fn group_offer(trip: Uuid) -> NewMessage {
    let mut message = offer(&["p001", "p091", "p126"]);
    if let Some(payload) = message.payload.as_mut() {
        payload["tripId"] = json!(trip.to_string());
    }
    message
}

/// `base_state` with the group's trips and, besides the seeded conversations, `GROUP_OFFER`.
fn app_group(model: &Arc<Scripted>, g: &Group) -> Router {
    let history = Arc::new(
        seeded_store(Mode::Working)
            .with_conversation(LINH, GROUP_OFFER, "Cả nhóm")
            .with_message(LINH, GROUP_OFFER, group_offer(g.id)),
    );
    build_app(
        &config(),
        base_state()
            .with_model(model.clone())
            .with_trips(g.trips.clone())
            .with_conversations(history),
    )
}

/// A request that claims more than the group allows: 4 people, 10 million, a 900.000 cap.
fn generous() -> Value {
    let mut request = trip("2026-12-05");
    request["groupBudgetVnd"] = json!(10_000_000);
    request["memberCapsVnd"] = json!([900_000]);
    request
}

fn with_trip(mut body: Value, trip: impl ToString) -> Value {
    body["tripId"] = json!(trip.to_string());
    body
}

/// The brief of the chosen places that opens a schedule turn (section 4.2).
fn schedule_brief_of(model: &Scripted) -> String {
    model
        .request(0)
        .iter()
        .find_map(|m| match m {
            Message::User(t) if t.starts_with("Yêu cầu:") => Some(t.clone()),
            _ => None,
        })
        .expect("the brief of the request and the chosen places")
}

fn rules_of(plan: &Value) -> Vec<String> {
    plan["violations"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v["rule"].as_str().map(str::to_string))
        .collect()
}

async fn conversation_count(app: &Router) -> usize {
    let res = get_as(app, LINH, "/agent/conversations").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    res.json["conversations"].as_array().unwrap().len()
}

#[tokio::test]
async fn s3_a_group_schedule_takes_people_total_and_caps_from_the_trip_not_the_body() {
    let g = group().await;
    let model = Scripted::with_fallback(vec![], Some(say(example_answer())));
    let app = app_group(&model, &g);
    let body = with_trip(schedule_body(&generous(), &["p001", "p091", "p126"]), g.id);
    let plan = scheduled(&app, body).await;
    // The example costs 166.000 each: over MINH's 100.000 cap, and 332.000 for the two of them
    // is over the group's 300.000. The body's 4 people, 10 million and 900.000 count for nothing.
    assert_eq!(plan["cost"]["people"], 2, "{plan}");
    assert_eq!(plan["cost"]["totalVnd"], 332_000, "{plan}");
    assert_eq!(plan["cost"]["budgetPerPersonVnd"], 100_000, "{plan}");
    assert_eq!(plan["cost"]["groupBudgetVnd"], 300_000, "{plan}");
    assert_eq!(rules_of(&plan), ["over-budget", "over-group-budget"]);
    assert_eq!(plan["complete"], false);
    // And the agent was briefed with the group's numbers, never the body's.
    let brief = schedule_brief_of(&model);
    assert!(brief.contains("\"people\":2"), "{brief}");
    assert!(brief.contains("\"groupBudgetVnd\":300000"), "{brief}");
    assert!(brief.contains("\"memberCapsVnd\":[100000]"), "{brief}");
    assert!(!brief.contains("10000000"), "{brief}");
    assert!(!brief.contains("900000"), "{brief}");
}

#[tokio::test]
async fn s4_1_a_group_turn_offers_with_the_trips_values_and_schedule_keeps_them() {
    let g = group().await;
    let picks: Vec<Value> = ["p001", "p091", "p126"]
        .iter()
        .map(|id| json!({ "placeId": id, "score": 8, "reason": "Hợp với chuyến đi." }))
        .collect();
    // The model copies the user's claims into its request; the server does not keep them.
    let model = Scripted::with_fallback(
        vec![says(json!({
            "kind": "candidates", "text": "Mình chọn vài điểm.",
            "request": generous(), "candidates": picks
        }))],
        Some(say(example_answer())),
    );
    let app = app_group(&model, &g);
    let t = turn(
        &app,
        with_trip(ask("Mai 5/12 đi 4 người, 9h tới 21h, mỗi người 500k"), g.id),
    )
    .await;
    assert_eq!(t.reply["kind"], "candidates", "{}", t.reply);
    let payload = &t.reply["payload"];
    assert_eq!(payload["tripId"], g.id.to_string(), "{payload}");
    assert_eq!(payload["request"]["people"], 2, "{payload}");
    assert_eq!(payload["request"]["groupBudgetVnd"], 300_000, "{payload}");
    assert_eq!(
        payload["request"]["memberCapsVnd"],
        json!([100_000]),
        "{payload}"
    );
    // `budgetPerPersonVnd` stays this plan's own ceiling.
    assert_eq!(
        payload["request"]["budgetPerPersonVnd"], 500_000,
        "{payload}"
    );
    // The model was told the group's numbers by the server.
    let told = model.request(0).iter().any(|m| {
        matches!(m, Message::System(text)
            if text.contains("\"people\":2") && text.contains("\"groupBudgetVnd\":300000"))
    });
    assert!(told, "{:?}", model.request(0));

    // 4.2 in that conversation, without `tripId` and with the generous request: the trip's.
    let conversation = t.accepted["conversationId"].as_str().unwrap();
    let body = json!({
        "request": generous(), "placeIds": ["p001", "p091", "p126"],
        "conversationId": conversation
    });
    let res = post(&app, "/agent/schedule", body).await;
    let (id, message_id) = accepted(&res);
    let reply = reply_after(&app, LINH, &id, message_id).await;
    let cost = &reply["payload"]["cost"];
    assert_eq!(cost["people"], 2, "{reply}");
    assert_eq!(cost["budgetPerPersonVnd"], 100_000, "{reply}");
    assert_eq!(cost["groupBudgetVnd"], 300_000, "{reply}");
}

#[test]
fn s4_9_leading_system_messages_reach_the_gateway_as_one() {
    let body = request_body(
        "m",
        &[
            Message::System("prompt".into()),
            Message::System("group".into()),
            Message::User("u".into()),
        ],
        &[],
    );
    assert_eq!(
        body["messages"],
        json!([
            { "role": "system", "content": "prompt\n\ngroup" },
            { "role": "user", "content": "u" }
        ])
    );
}

#[tokio::test]
async fn s4_9_a_group_turn_sends_one_system_message_with_the_group_note() {
    // Section 4.9: Gemini keeps only one system message, so the group note must be inside it.
    let g = group().await;
    let picks: Vec<Value> = ["p001", "p091", "p126"]
        .iter()
        .map(|id| json!({ "placeId": id, "score": 8, "reason": "Hợp với chuyến đi." }))
        .collect();
    let model = Scripted::with_fallback(
        vec![says(json!({
            "kind": "candidates", "text": "Mình chọn vài điểm.",
            "request": trip("2026-12-05"), "candidates": picks
        }))],
        Some(say(example_answer())),
    );
    let app = app_group(&model, &g);
    let t = turn(
        &app,
        with_trip(ask("Mai 5/12 đi 2 người, 9h tới 21h, mỗi người 500k"), g.id),
    )
    .await;
    assert_eq!(t.reply["kind"], "candidates", "{}", t.reply);
    let body = request_body("m", &model.request(0), &[]);
    let systems: Vec<&Value> = body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "system")
        .collect();
    assert_eq!(systems.len(), 1, "{body}");
    assert_eq!(body["messages"][0]["role"], "system", "{body}");
    let text = systems[0]["content"].as_str().unwrap();
    assert!(text.contains("\"groupBudgetVnd\":300000"), "{text}");
    assert!(text.len() > 1000, "the turn's own prompt is kept: {text}");
}

#[tokio::test]
async fn s4_2_the_offers_trip_binds_a_schedule_without_trip_id() {
    let g = group().await;
    let model = Scripted::with_fallback(vec![], Some(say(example_answer())));
    let app = app_group(&model, &g);
    let body = json!({
        "request": generous(), "placeIds": ["p001", "p091", "p126"],
        "conversationId": GROUP_OFFER.to_string()
    });
    let plan = scheduled(&app, body).await;
    assert_eq!(plan["cost"]["people"], 2, "{plan}");
    assert_eq!(plan["cost"]["groupBudgetVnd"], 300_000, "{plan}");
    assert_eq!(plan["cost"]["budgetPerPersonVnd"], 100_000, "{plan}");
}

#[tokio::test]
async fn s2_6d_404_for_a_trip_the_caller_is_not_in_before_the_model_and_nothing_saved() {
    let g = group().await;
    let model = Scripted::new(vec![]);
    let app = app_group(&model, &g);
    let before = conversation_count(&app).await;
    for trip in [g.other.to_string(), UNKNOWN_ID.to_string()] {
        let res = post(&app, "/agent/suggest", with_trip(ask("Mai đi"), &trip)).await;
        assert_problem(&res, ProblemType::TripNotFound);
        let body = with_trip(plan_body("2026-12-05", &["p001", "p091"]), &trip);
        let res = post(&app, "/agent/schedule", body).await;
        assert_problem(&res, ProblemType::TripNotFound);
    }
    assert_eq!(model.calls(), 0);
    assert_eq!(conversation_count(&app).await, before);
    assert!(
        messages_after_offer(&app, LINH, &CONVERSATION.to_string())
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn s2_6d_a_member_who_left_cannot_schedule_the_groups_offer() {
    let g = group().await;
    g.trips.remove_member(g.id, LINH);
    let model = Scripted::new(vec![]);
    let app = app_group(&model, &g);
    let body = json!({
        "request": trip("2026-12-05"), "placeIds": ["p001", "p091"],
        "conversationId": GROUP_OFFER.to_string()
    });
    let res = post(&app, "/agent/schedule", body).await;
    assert_problem(&res, ProblemType::TripNotFound);
    assert_eq!(model.calls(), 0);
    assert!(
        messages_after_offer(&app, LINH, &GROUP_OFFER.to_string())
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn s2_6c_400_for_a_trip_other_than_the_offers() {
    let g = group().await;
    let model = Scripted::new(vec![]);
    let app = app_group(&model, &g);
    let body = json!({
        "request": trip("2026-12-05"), "placeIds": ["p001", "p091"],
        "conversationId": GROUP_OFFER.to_string(), "tripId": g.other.to_string()
    });
    let res = post(&app, "/agent/schedule", body).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/tripId"]);
    // The offer's own trip is accepted.
    let model = Scripted::with_fallback(vec![], Some(say(example_answer())));
    let app = app_group(&model, &g);
    let body = json!({
        "request": trip("2026-12-05"), "placeIds": ["p001", "p091", "p126"],
        "conversationId": GROUP_OFFER.to_string(), "tripId": g.id.to_string()
    });
    let plan = scheduled(&app, body).await;
    assert_eq!(plan["cost"]["people"], 2, "{plan}");
}

#[tokio::test]
async fn s2_5_400_for_a_malformed_trip_id() {
    let g = group().await;
    let model = Scripted::new(vec![]);
    let app = app_group(&model, &g);
    for bad in [json!("abc"), json!(7), json!(g.id.simple().to_string())] {
        let mut body = ask("Mai đi");
        body["tripId"] = bad.clone();
        let res = post(&app, "/agent/suggest", body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["/tripId"], "{bad}");
        let mut body = plan_body("2026-12-05", &["p001"]);
        body["tripId"] = bad.clone();
        let res = post(&app, "/agent/schedule", body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["/tripId"], "{bad}");
    }
    assert_eq!(model.calls(), 0);
}

#[tokio::test]
async fn s2_6d_503_when_the_trips_cannot_be_read() {
    // `base_state` keeps the default trip store, Postgres without a database.
    let model = Scripted::new(vec![]);
    let app = app_with(&model);
    let res = post(&app, "/agent/suggest", with_trip(ask("Mai đi"), UNKNOWN_ID)).await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
    let body = with_trip(plan_body("2026-12-05", &["p001"]), UNKNOWN_ID);
    let res = post(&app, "/agent/schedule", body).await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
    assert_eq!(model.calls(), 0);
}

/// A schedule turn for the group with `request`: the plan and the brief the agent read.
async fn group_schedule(g: &Group, request: Value) -> (Value, String) {
    let model = Scripted::with_fallback(vec![], Some(say(example_answer())));
    let app = app_group(&model, g);
    let body = with_trip(schedule_body(&request, &["p001", "p091", "p126"]), g.id);
    let plan = scheduled(&app, body).await;
    (plan, schedule_brief_of(&model))
}

#[tokio::test]
async fn s3_a_day_share_below_the_trips_limits_is_kept() {
    // A day of a longer trip: 200.000 of the group's 300.000, and 80.000 of MINH's 100.000 cap.
    let g = group().await;
    let mut request = trip("2026-12-05");
    request["groupBudgetVnd"] = json!(200_000);
    request["memberCapsVnd"] = json!([80_000]);
    let (plan, brief) = group_schedule(&g, request).await;
    // `people` is still the trip's; the smaller amounts are the body's, a cap for each member.
    assert_eq!(plan["cost"]["people"], 2, "{plan}");
    assert_eq!(plan["cost"]["groupBudgetVnd"], 200_000, "{plan}");
    assert_eq!(plan["cost"]["budgetPerPersonVnd"], 80_000, "{plan}");
    assert_eq!(rules_of(&plan), ["over-budget", "over-group-budget"]);
    assert_eq!(plan["violations"][0]["limitVnd"], 80_000, "{plan}");
    assert_eq!(plan["violations"][1]["limitVnd"], 200_000, "{plan}");
    assert!(brief.contains("\"groupBudgetVnd\":200000"), "{brief}");
    assert!(brief.contains("\"memberCapsVnd\":[80000,80000]"), "{brief}");
}

#[tokio::test]
async fn s3_the_body_tightens_one_limit_and_cannot_loosen_the_other() {
    let g = group().await;
    // A total above the trip's is cut to the trip's; a cap below every cap of the trip holds.
    let mut request = trip("2026-12-05");
    request["groupBudgetVnd"] = json!(10_000_000);
    request["memberCapsVnd"] = json!([50_000]);
    let (plan, _) = group_schedule(&g, request).await;
    assert_eq!(plan["cost"]["groupBudgetVnd"], 300_000, "{plan}");
    assert_eq!(plan["cost"]["budgetPerPersonVnd"], 50_000, "{plan}");
    // A smaller total holds; caps above the trip's lowest are dropped, not echoed to the agent.
    let mut request = trip("2026-12-05");
    request["groupBudgetVnd"] = json!(250_000);
    request["memberCapsVnd"] = json!([400_000, 150_000]);
    let (plan, brief) = group_schedule(&g, request).await;
    assert_eq!(plan["cost"]["groupBudgetVnd"], 250_000, "{plan}");
    assert_eq!(plan["cost"]["budgetPerPersonVnd"], 100_000, "{plan}");
    assert!(brief.contains("\"memberCapsVnd\":[100000]"), "{brief}");
    assert!(!brief.contains("150000"), "{brief}");
    assert!(!brief.contains("400000"), "{brief}");
}

#[tokio::test]
async fn s3_without_a_trip_nothing_changes() {
    let g = group().await;
    let picks = vec![json!({ "placeId": "p001", "score": 8, "reason": "Hợp với chuyến đi." })];
    let model = Scripted::new(vec![says(json!({
        "kind": "candidates", "text": "Mình chọn vài điểm.",
        "request": generous(), "candidates": picks
    }))]);
    let app = app_group(&model, &g);
    let t = turn(&app, ask("Mai 5/12 đi 4 người, 9h tới 21h, mỗi người 500k")).await;
    let payload = &t.reply["payload"];
    assert!(payload.get("tripId").is_none(), "{payload}");
    assert_eq!(payload["request"], generous(), "{payload}");
    // No group note reaches the model.
    let noted = model
        .request(0)
        .iter()
        .any(|m| matches!(m, Message::System(text) if text.contains("groupBudgetVnd\":")));
    assert!(!noted);
}

// ---------- section 4.9: what leaves the server for the model ----------

/// LINH as an examiner would sign her in: a display name, an email and a phone number in the
/// token's claims and in every profile the api keeps (section 4.9).
const LINH_NAME: &str = "Nguyễn Thị Linh";
const LINH_EMAIL: &str = "linh.nguyen.pii@example.com";
const LINH_PHONE: &str = "+84901234567";

fn token_with_pii(user: Uuid) -> String {
    let exp = chrono::Utc::now().timestamp() + 3600;
    encode(
        &Header::default(),
        &json!({
            "sub": user, "aud": AUDIENCE, "exp": exp, "role": "authenticated",
            "email": LINH_EMAIL, "phone": LINH_PHONE,
            "user_metadata": { "full_name": LINH_NAME, "name": LINH_NAME, "email": LINH_EMAIL },
            "app_metadata": { "provider": "email" }
        }),
        &EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
    )
    .unwrap()
}

async fn post_with_pii(app: &Router, uri: &str, body: Value) -> Res {
    let req = Request::post(uri)
        .header("authorization", format!("Bearer {}", token_with_pii(LINH)))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send_raw(app, req).await
}

/// The planner on, LINH's travel profile holding two interests, and her display name in the
/// stores of posts and the notebook, so any path from a store to the prompt would show.
async fn app_with_pii(model: &Arc<Scripted>) -> Router {
    use atp_api::{
        notebook::store::InMemoryNotebookStore,
        posts::memory::InMemoryPostStore,
        travel_profile::{
            model::TravelProfileInput,
            store::{InMemoryTravelProfileStore, TravelProfileStore},
        },
    };
    let profiles = InMemoryTravelProfileStore::default();
    profiles.insert_account(LINH);
    profiles
        .put(
            LINH,
            TravelProfileInput {
                interests: vec!["history", "cafe"],
                pace: None,
                daily_budget: None,
                free_times: vec![],
            },
        )
        .await
        .unwrap();
    let posts = InMemoryPostStore::default();
    posts.insert_profile(LINH, LINH_NAME, false);
    let notebook = InMemoryNotebookStore::default();
    notebook.insert_account(LINH, LINH_NAME);
    build_app(
        &config(),
        base_state()
            .with_model(model.clone())
            .with_agent_planner(true)
            .with_travel_profiles(Arc::new(profiles))
            .with_posts(Arc::new(posts))
            .with_notebook(Arc::new(notebook)),
    )
}

/// Everything of LINH that must never reach the model (section 4.9), lower-cased.
fn linh_identifiers() -> Vec<String> {
    let mut found = vec![
        LINH_NAME.to_lowercase(),
        "nguyễn thị".to_string(),
        LINH_EMAIL.to_string(),
        "linh.nguyen.pii".to_string(),
        "example.com".to_string(),
        LINH_PHONE.to_string(),
        "0901234567".to_string(),
        LINH.hyphenated().to_string(),
        LINH.simple().to_string(),
    ];
    found.sort();
    found
}

/// Each identifier of LINH found in the requests the model got, with the call it was in.
fn identifiers_sent(model: &Scripted) -> Vec<(usize, String)> {
    let banned = linh_identifiers();
    (0..model.calls())
        .flat_map(|n| {
            // The body the gateway would get (`request_body`), and the messages as the model
            // trait saw them, both searched: whatever the encoding, nothing may slip through.
            let sent = model.request(n);
            let text = format!("{}\n{:?}", request_body("m", &sent, &[]), sent).to_lowercase();
            banned
                .iter()
                .filter(|b| text.contains(b.as_str()))
                .map(|b| (n, b.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[tokio::test]
async fn s4_9_no_name_email_phone_or_user_id_reaches_the_model_in_a_whole_trip() {
    // 2026-12-07 is a Monday: p002 is closed, so the first schedule needs a repair round.
    let day = "2026-12-07";
    let closed = json!({ "stops": [
        { "placeId": "p002", "start": "09:00", "end": "10:00", "items": [{ "itemId": "p002-m1", "quantity": 1 }] }
    ]});
    let fixed = json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [{ "itemId": "p001-m1", "quantity": 1 }] }
    ]});
    let model = Scripted::new(vec![
        // /agent/suggest: the planning call, a tool call to the profile, the candidates.
        planned(trip(day), json!([{ "category": "museum" }])),
        calls("get_profile", json!({})),
        says(json!({
            "kind": "candidates", "text": "Mình chọn hai bảo tàng.",
            "request": trip(day),
            "candidates": [
                { "placeId": "p001", "score": 9, "reason": "Bảo tàng trong nhà." },
                { "placeId": "p002", "score": 8, "reason": "Gần trung tâm." }
            ]
        })),
        // /agent/schedule: a schedule on a closed place, then the repaired one.
        says(closed),
        says(fixed),
    ]);
    let app = app_with_pii(&model).await;

    let res = post_with_pii(&app, "/agent/suggest", ask("Thứ Hai đi bảo tàng")).await;
    let (conversation, message_id) = accepted(&res);
    let offer = reply_after(&app, LINH, &conversation, message_id).await;
    assert_eq!(offer["kind"], "candidates", "{offer}");

    let res = post_with_pii(
        &app,
        "/agent/schedule",
        json!({ "request": trip(day), "placeIds": ["p001", "p002"], "conversationId": conversation }),
    )
    .await;
    let (_, message_id) = accepted(&res);
    let plan = reply_after(&app, LINH, &conversation, message_id).await;
    assert_eq!(plan["kind"], "schedule", "{plan}");
    assert_eq!(plan["payload"]["complete"], true, "{plan}");

    // Every kind of request was recorded: the plan call, the loop with a tool result, the
    // schedule and its repair round.
    assert_eq!(
        model.calls(),
        5,
        "plan, 2 loop calls, schedule, 1 repair round"
    );
    assert_eq!(model.choice(0), ToolChoice::None);
    let loop_call = model.request(2);
    let profile = tool_results(&loop_call, "call-get_profile");
    assert!(
        profile.iter().any(|r| r.contains("history")),
        "the profile tool ran and its result reached the model: {profile:?}"
    );
    let Some(Message::User(feedback)) = model.request(4).last().cloned() else {
        panic!("the repair round did not tell the model what was wrong");
    };
    assert!(feedback.contains("outside-opening-hours"), "{feedback}");

    assert_eq!(identifiers_sent(&model), Vec::<(usize, String)>::new());
    // Nor the conversation id: it names the user's chat, and the model has no use for it.
    for n in 0..model.calls() {
        let text = request_body("m", &model.request(n), &[]).to_string();
        assert!(
            !text.contains(&conversation),
            "call {n} carries {conversation}"
        );
    }
}

#[tokio::test]
async fn s4_9_the_check_would_see_an_identifier_the_user_typed() {
    // The search of the test above can fail: what the user types reaches the model verbatim
    // (section 4.9), so an email in the text is found.
    let model = Scripted::new(vec![says(
        json!({ "kind": "question", "text": "Bạn đi ngày nào?" }),
    )]);
    let app = build_app(&config(), base_state().with_model(model.clone()));
    let res = post_with_pii(
        &app,
        "/agent/suggest",
        ask(&format!("Mình là {LINH_NAME}, email {LINH_EMAIL}")),
    )
    .await;
    let (conversation, message_id) = accepted(&res);
    reply_after(&app, LINH, &conversation, message_id).await;
    let found: Vec<String> = identifiers_sent(&model)
        .into_iter()
        .map(|(_, b)| b)
        .collect();
    assert!(found.contains(&LINH_EMAIL.to_string()), "{found:?}");
    assert!(found.contains(&LINH_NAME.to_lowercase()), "{found:?}");
}

// ---------- 4.4 the limits of one plan: suggest and schedule share 12 calls and 90 s ----------

/// LINH's conversation whose latest offer (section 4.1) used `tool_calls` and `seconds`.
const SPENT: Uuid = Uuid::from_u128(0x3c2d_1e0f_9a8b_4c7d_8e6f_5a4b_3c2d_1e13);

fn app_after_offer(model: &Arc<Scripted>, tool_calls: u64, seconds: f64) -> Router {
    let mut spent = offer(&FIXTURE_IDS);
    if let Some(payload) = spent.payload.as_mut() {
        payload["limitReached"] = json!(false);
        payload["toolCalls"] = json!(tool_calls);
        payload["seconds"] = json!(seconds);
    }
    let history = seeded_store(Mode::Working)
        .with_conversation(LINH, SPENT, "Đã dùng một phần giới hạn")
        .with_message(LINH, SPENT, spent);
    build_app(
        &config(),
        base_state()
            .with_model(model.clone())
            .with_conversations(Arc::new(history)),
    )
}

#[tokio::test]
async fn s4_1_a_turn_within_the_limits_says_what_it_used() {
    let model = Scripted::new(vec![
        calls("get_menu", json!({ "placeId": "p001" })),
        candidates(&["p001"]),
    ]);
    let t = turn(&app_with(&model), ask("Mai đi 4 người")).await;
    assert_eq!(t.reply["kind"], "candidates", "{}", t.reply);
    let payload = &t.reply["payload"];
    assert_eq!(payload["limitReached"], false, "{payload}");
    assert_eq!(payload["toolCalls"], 1, "{payload}");
    let seconds = payload["seconds"].as_f64().expect("seconds");
    assert!((0.0..90.0).contains(&seconds), "{payload}");
}

#[tokio::test]
async fn s4_1_the_suggest_share_of_tool_calls_sets_limit_reached_on_the_candidates() {
    // Changed on 14 Dec 2026: a suggest turn stops at the suggest share (7), not at 12; and
    // the limit is reached only when a call is refused, here the second of the 7th turn.
    let cap = suggest_turn_calls();
    let mut steps: Vec<Step> = (0..cap - 1)
        .map(|_| calls("get_menu", json!({ "placeId": "p001" })))
        .collect();
    steps.push(Step::Answer(Reply {
        content: None,
        tool_calls: vec![
            ToolCall {
                id: "last".into(),
                name: "get_menu".into(),
                arguments: json!({ "placeId": "p091" }).to_string(),
            },
            ToolCall {
                id: "past".into(),
                name: "get_menu".into(),
                arguments: json!({ "placeId": "p126" }).to_string(),
            },
        ],
        usage: None,
    }));
    steps.push(candidates(&["p001"]));
    let model = Scripted::new(steps);
    let t = turn(&app_with(&model), ask("Mai đi 4 người")).await;
    assert_eq!(t.reply["kind"], "candidates", "{}", t.reply);
    assert_eq!(model.choice(cap - 1), ToolChoice::Auto);
    assert_eq!(model.choice(cap), ToolChoice::None);
    let payload = &t.reply["payload"];
    assert_eq!(payload["limitReached"], true, "{payload}");
    assert_eq!(payload["toolCalls"], cap, "{payload}");
    let warning = sentence_of_4_4("Agent đã dùng hết");
    assert!(warning.contains(&format!("{cap} lượt")), "{warning}");
    assert_eq!(payload["warnings"][0], warning.as_str(), "{payload}");
}

#[tokio::test]
async fn s4_1_using_the_whole_suggest_share_then_answering_is_no_limit() {
    // Without the planner: the model's 7 calls, then its answer on the turn without tools.
    let cap = suggest_turn_calls();
    let mut steps: Vec<Step> = (0..cap)
        .map(|_| calls("get_menu", json!({ "placeId": "p001" })))
        .collect();
    steps.push(candidates(&["p001"]));
    let model = Scripted::new(steps);
    let t = turn(&app_with(&model), ask("Mai đi 4 người")).await;
    assert_eq!(model.choice(cap), ToolChoice::None);
    let payload = &t.reply["payload"];
    assert_eq!(payload["toolCalls"], cap, "{payload}");
    assert_eq!(payload["limitReached"], false, "{payload}");
    let warning = sentence_of_4_4("Agent đã dùng hết");
    assert!(
        !payload["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str() == Some(warning.as_str())),
        "{payload}"
    );

    // With the planner: its 3 searches (one widened) and 4 calls of the model make the 7.
    let mut steps = vec![planned(
        trip("2026-12-05"),
        json!([{ "category": "museum", "district": "Quận 1" }, { "category": "cafe" }]),
    )];
    steps.extend((0..cap - 3).map(|_| calls("get_menu", json!({ "placeId": "p001" }))));
    steps.push(candidates(&["p001", "p126"]));
    let model = Scripted::new(steps);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    let payload = &t.reply["payload"];
    assert_eq!(t.reply["kind"], "candidates", "{}", t.reply);
    assert_eq!(payload["toolCalls"], cap, "{payload}");
    assert_eq!(payload["limitReached"], false, "{payload}");
}

#[tokio::test]
async fn s4_1_at_the_deadline_the_places_already_searched_come_back_with_limit_reached() {
    // The plan searches cafés on the server, then the model hangs past the deadline.
    let model = Scripted::new(vec![
        planned(trip("2026-12-05"), json!([{ "category": "cafe" }])),
        Step::Hang,
    ]);
    let state = base_state()
        .with_model(model.clone())
        .with_agent_planner(true)
        .with_agent_deadline(Duration::from_millis(300));
    let t = turn(
        &build_app(&config(), state),
        ask("Mai đi 4 người, thích cà phê"),
    )
    .await;
    assert_eq!(t.reply["kind"], "candidates", "{}", t.reply);
    let payload = &t.reply["payload"];
    assert_eq!(payload["limitReached"], true, "{payload}");
    assert_eq!(payload["toolCalls"], 1, "the plan's one search: {payload}");
    let list = payload["candidates"].as_array().unwrap();
    assert!(!list.is_empty());
    assert!(list.iter().all(|c| c["addedByServer"] == true), "{payload}");
    // The places to eat lunch and dinner at first, then the searched café, as the top-up of
    // section 4.1 orders them.
    let ids: Vec<&str> = list.iter().filter_map(|c| c["placeId"].as_str()).collect();
    assert_eq!(ids[..3], ["p091", "p098", "p126"], "{payload}");
    // Changed on 14 Dec 2026: the suggest share is 65 s, it was 50 s (section 4.4).
    let deadline = sentence_of_4_1("Agent đã hết 65 giây của bước đề xuất trước khi chọn xong");
    assert!(
        payload["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str() == Some(deadline.as_str())),
        "{payload}"
    );

    // Without a known request there is nothing to top up: still agent-failed.
    let model = Scripted::new(vec![Step::Hang]);
    let state = base_state()
        .with_model(model.clone())
        .with_agent_deadline(Duration::from_millis(200));
    let t = turn(&build_app(&config(), state), ask("Mai đi")).await;
    assert_error_message(&t.reply, ProblemType::AgentFailed);
}

#[tokio::test]
async fn s4_1_at_the_deadline_without_a_request_the_searched_places_are_named_not_failed() {
    // No planner, so no request is known: the model searches cafés, then hangs.
    let model = Scripted::new(vec![
        calls("search_places", json!({ "category": "cafe" })),
        Step::Hang,
    ]);
    let state = base_state()
        .with_model(model.clone())
        .with_agent_deadline(Duration::from_millis(300));
    let t = turn(&build_app(&config(), state), ask("Đi uống cà phê")).await;
    assert_eq!(t.reply["kind"], "question", "{}", t.reply);
    let payload = &t.reply["payload"];
    assert_eq!(payload["limitReached"], true, "{payload}");
    assert_eq!(payload["questions"], json!([]), "{payload}");
    assert_eq!(payload["toolCalls"], 1, "{payload}");
    // The names come from the search result the model got, at most 5, in its order.
    let found = model
        .request(1)
        .iter()
        .find_map(|m| match m {
            Message::Tool { content, .. } => serde_json::from_str::<Value>(content).ok(),
            _ => None,
        })
        .expect("the search result");
    let names: Vec<String> = found["places"]
        .as_array()
        .unwrap()
        .iter()
        .take(5)
        .map(|p| p["name"].as_str().unwrap().to_string())
        .collect();
    assert!(!names.is_empty(), "{found}");
    let text = sentence_of_4_1("Agent đã hết 65 giây của bước đề xuất trước khi hiểu")
        .replace("<tên>", &names.join(", "));
    assert_eq!(t.reply["text"], text.as_str(), "{}", t.reply);
}

#[tokio::test]
async fn s4_4_a_slow_planning_call_is_not_skipped() {
    // The plan of 1.8 s gives the suggest turns 1.3 s and the planning call 3/5 of it, 780 ms:
    // a plan that takes 550 ms still runs its search (a third, 433 ms, would skip it).
    let model = Scripted::new(vec![
        Step::Slow(
            Duration::from_millis(550),
            say(json!({
                "kind": "plan", "request": trip("2026-12-05"),
                "searches": [{ "category": "cafe" }]
            })),
        ),
        candidates(&["p126"]),
    ]);
    let state = base_state()
        .with_model(model.clone())
        .with_agent_planner(true)
        .with_agent_deadline(Duration::from_millis(1800));
    let t = turn(
        &build_app(&config(), state),
        ask("Mai đi 4 người, thích cà phê"),
    )
    .await;
    assert_eq!(t.reply["kind"], "candidates", "{}", t.reply);
    assert_eq!(seeded(&model, 1).len(), 1, "the plan's search ran");
    assert_eq!(t.reply["payload"]["toolCalls"], 1, "{}", t.reply);
}

#[tokio::test]
async fn s4_4_the_suggest_turns_of_a_plan_have_65_seconds() {
    // A question used 55 s: 10 s of the 65 are left, so the model is asked.
    let model = Scripted::new(vec![question("Bạn đi mấy người?")]);
    let app = app_with_messages(
        &model,
        vec![said("Mai đi chơi"), used(MessageKind::Question, 0, 55.0)],
    );
    let t = turn(&app, with_conversation(ask("4 người"), &PLAN.to_string())).await;
    assert_eq!(model.calls(), 1, "{}", t.reply);
    assert_eq!(t.reply["text"], "Bạn đi mấy người?", "{}", t.reply);

    // 61 s: under 5 s of the 65 are left, so the plan is spent.
    let model = Scripted::new(vec![]);
    let app = app_with_messages(
        &model,
        vec![said("Mai đi chơi"), used(MessageKind::Question, 0, 61.0)],
    );
    let t = turn(&app, with_conversation(ask("4 người"), &PLAN.to_string())).await;
    assert_eq!(model.calls(), 0, "{}", t.reply);
    assert_eq!(t.reply["payload"]["limitReached"], true, "{}", t.reply);
}

#[tokio::test]
async fn s4_2_schedule_has_only_the_tool_calls_the_suggest_turn_left() {
    // The offer used 10 of the 12: the server's seeded calls take the last 2, so the model
    // answers at once on a last turn without tools, and the limit is reached.
    let model = Scripted::new(vec![says(example_answer())]);
    let plan = scheduled(
        &app_after_offer(&model, 10, 1.0),
        body_into(SPENT, &["p001", "p091", "p126"]),
    )
    .await;
    assert_eq!(model.calls(), 1);
    assert_eq!(model.choice(0), ToolChoice::None);
    let names: Vec<String> = seeded_calls(&model).into_iter().map(|c| c.0).collect();
    assert_eq!(names, ["get_menu", "get_travel_time"]);
    assert_eq!(plan["complete"], true);
    assert_eq!(plan["limitReached"], true);
    assert!(
        plan["warnings"][0].as_str().unwrap().contains("12"),
        "{plan}"
    );
}

#[tokio::test]
async fn s4_2_schedule_has_only_the_seconds_the_suggest_turn_left() {
    // The offer used 89.8 of the 90 s: the schedule turn has 0.2 s, not another 90.
    let model = Scripted::new(vec![calls("validate_plan", example_answer()), Step::Hang]);
    let started = std::time::Instant::now();
    let plan = scheduled(
        &app_after_offer(&model, 0, 89.8),
        body_into(SPENT, &["p001", "p091", "p126"]),
    )
    .await;
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(plan["complete"], true);
    assert_eq!(plan["limitReached"], true);
    assert!(
        plan["warnings"][0].as_str().unwrap().contains("90"),
        "{plan}"
    );
}

#[tokio::test]
async fn s4_4_one_plan_uses_at_most_12_tool_calls_across_suggest_and_schedule() {
    // Suggest: 5 calls of the model. Schedule: 3 seeded calls and 4 of the model make 12, then
    // a last turn without tools.
    let mut steps: Vec<Step> = (0..5)
        .map(|_| calls("get_menu", json!({ "placeId": "p001" })))
        .collect();
    steps.push(candidates(&["p001", "p091", "p126"]));
    steps.extend((0..4).map(|_| {
        calls(
            "get_travel_time",
            json!({ "fromPlaceId": "p001", "toPlaceId": "p091" }),
        )
    }));
    steps.push(says(example_answer()));
    let model = Scripted::new(steps);
    let app = app_with(&model);
    let t = turn(&app, ask("Mai đi 4 người")).await;
    assert_eq!(t.reply["payload"]["toolCalls"], 5, "{}", t.reply);
    assert_eq!(t.reply["payload"]["limitReached"], false, "{}", t.reply);
    let id = t.accepted["conversationId"].as_str().unwrap().to_string();
    let plan = scheduled(
        &app,
        with_conversation(plan_body("2026-12-05", &["p001", "p091", "p126"]), &id),
    )
    .await;
    assert_eq!(model.calls(), 6 + 5);
    assert_eq!(model.choice(9), ToolChoice::Auto);
    assert_eq!(model.choice(10), ToolChoice::None);
    let schedule_results = model
        .request(10)
        .iter()
        .filter(|m| matches!(m, Message::Tool { .. }))
        .count();
    assert_eq!(schedule_results, 7, "12 in all with the suggest turn's 5");
    assert_eq!(plan["complete"], true);
    // Changed on 14 Dec 2026: the plan used its 12 calls and the model answered without asking
    // for another, so no limit was hit (section 4.4 "Chạm giới hạn lần gọi tool").
    assert_eq!(plan["limitReached"], false);
}

// ---------- 4.4 one plan: from the request to one schedule ----------

/// LINH's conversation that already holds `messages` (section 4.7 shapes).
const PLAN: Uuid = Uuid::from_u128(0x3c2d_1e0f_9a8b_4c7d_8e6f_5a4b_3c2d_1e14);

fn app_with_messages(model: &Arc<Scripted>, messages: Vec<NewMessage>) -> Router {
    let mut history = seeded_store(Mode::Working).with_conversation(LINH, PLAN, "Một kế hoạch");
    for m in messages {
        history = history.with_message(LINH, PLAN, m);
    }
    build_app(
        &config(),
        base_state()
            .with_model(model.clone())
            .with_conversations(Arc::new(history)),
    )
}

/// An agent message of `kind` whose turn used `tool_calls` and `seconds` (section 4.4).
fn used(kind: MessageKind, tool_calls: u64, seconds: f64) -> NewMessage {
    let mut payload = match kind {
        MessageKind::Candidates => offer(&FIXTURE_IDS).payload.unwrap(),
        MessageKind::Schedule => examples()
            .into_iter()
            .find(|e| e.get("stops").is_some() && e.get("complete").is_some())
            .expect("the ScheduleReply example of section 3"),
        _ => json!({ "questions": [] }),
    };
    payload["toolCalls"] = json!(tool_calls);
    payload["seconds"] = json!(seconds);
    NewMessage {
        role: Role::Assistant,
        kind,
        text: "Agent đã trả lời.".into(),
        payload: Some(payload),
        context_tokens: None,
    }
}

/// Section 4.4 "Phần của lượt 4.1": the tool calls the `/agent/suggest` turns of one plan may
/// make in all.
fn suggest_turn_calls() -> usize {
    limit_of_4_4("lần gọi tool của lượt 4.1")
}

/// The model calls from call `start` on that offered tools, before the first that did not.
fn tool_turns_from(model: &Scripted, start: usize) -> usize {
    (start..model.calls())
        .take_while(|n| model.choice(*n) == ToolChoice::Auto)
        .count()
}

#[tokio::test]
async fn s4_1_a_question_turn_stores_what_it_used_and_the_next_turn_has_only_the_rest() {
    // First turn: two tool calls, then a question. Second turn of the same plan: the model
    // only calls tools, so the turn stops at what the plan has left.
    let model = Scripted::with_fallback(
        vec![
            calls("get_menu", json!({ "placeId": "p001" })),
            calls("get_menu", json!({ "placeId": "p091" })),
            question("Bạn đi mấy người?"),
        ],
        Some(tool("get_menu", json!({ "placeId": "p001" }))),
    );
    let app = app_history(&model, &history(Mode::Working));
    let first = turn(&app, ask("Mai đi chơi")).await;
    assert_eq!(first.reply["kind"], "question", "{}", first.reply);
    assert_eq!(first.reply["payload"]["toolCalls"], 2, "{}", first.reply);
    let seconds = first.reply["payload"]["seconds"].as_f64().expect("seconds");
    assert!((0.0..90.0).contains(&seconds), "{}", first.reply);

    let id = first.accepted["conversationId"]
        .as_str()
        .unwrap()
        .to_string();
    let _second = turn(&app, with_conversation(ask("4 người"), &id)).await;
    assert_eq!(
        tool_turns_from(&model, 3),
        suggest_turn_calls() - 2,
        "the question's 2 calls count toward the plan"
    );
}

#[tokio::test]
async fn s4_2_the_questions_and_the_offer_of_the_plan_all_count() {
    // A question turn used 4 calls, the offer 3: the schedule has 5, its 3 seeded calls and
    // 2 of the model, then a last turn without tools.
    let model = Scripted::with_fallback(vec![], Some(tool("validate_plan", example_answer())));
    let app = app_with_messages(
        &model,
        vec![
            used(MessageKind::Question, 4, 1.0),
            used(MessageKind::Candidates, 3, 1.0),
        ],
    );
    let plan = scheduled(&app, body_into(PLAN, &["p001", "p091", "p126"])).await;
    assert_eq!(tool_turns_from(&model, 0), 2, "12 - 4 - 3 - 3 seeded");
    assert_eq!(plan["toolCalls"], 5, "{plan}");
    assert_eq!(plan["limitReached"], true, "{plan}");

    // Their seconds count too: 60 + 29.9 of 90 leave 0.1 s.
    let model = Scripted::new(vec![calls("validate_plan", example_answer()), Step::Hang]);
    let app = app_with_messages(
        &model,
        vec![
            used(MessageKind::Question, 0, 60.0),
            used(MessageKind::Candidates, 0, 29.9),
        ],
    );
    let started = std::time::Instant::now();
    let plan = scheduled(&app, body_into(PLAN, &["p001", "p091", "p126"])).await;
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(plan["limitReached"], true, "{plan}");
    assert!(
        plan["warnings"][0].as_str().unwrap().contains("90"),
        "{plan}"
    );
}

#[tokio::test]
async fn s4_2_a_second_schedule_from_the_same_offer_continues_the_plan() {
    // The offer used 2 calls and the first schedule 6: the second schedule has 4, the 3
    // seeded calls and 1 for the model.
    let model = Scripted::with_fallback(vec![], Some(tool("validate_plan", example_answer())));
    let app = app_with_messages(
        &model,
        vec![
            used(MessageKind::Candidates, 2, 1.0),
            used(MessageKind::Schedule, 6, 1.0),
        ],
    );
    let plan = scheduled(&app, body_into(PLAN, &["p001", "p091", "p126"])).await;
    assert_eq!(tool_turns_from(&model, 0), 1, "12 - 2 - 6 - 3 seeded");
    assert_eq!(plan["toolCalls"], 4, "{plan}");
    assert_eq!(plan["limitReached"], true, "{plan}");

    // Through the api: a first schedule stores what it used, and a second one from the same
    // offer gets only the rest.
    let model = Scripted::with_fallback(
        vec![
            calls(
                "get_travel_time",
                json!({ "fromPlaceId": "p001", "toPlaceId": "p091" }),
            ),
            says(example_answer()),
        ],
        Some(tool("validate_plan", example_answer())),
    );
    let app = app_with_messages(&model, vec![used(MessageKind::Candidates, 0, 1.0)]);
    let first = scheduled(&app, body_into(PLAN, &["p001", "p091", "p126"])).await;
    assert_eq!(
        first["toolCalls"], 4,
        "3 seeded and 1 of the model: {first}"
    );
    assert_eq!(first["limitReached"], false, "{first}");
    let _second = scheduled(&app, body_into(PLAN, &["p001", "p091", "p126"])).await;
    // The second turn's model calls start after the first turn's 2.
    assert_eq!(tool_turns_from(&model, 2), 12 - 4 - 3, "{first}");
}

#[tokio::test]
async fn s4_1_a_new_plan_starts_with_the_first_suggest_turn_after_a_schedule() {
    // Offer and schedule used the whole plan; the next suggest turn starts a new one.
    let model =
        Scripted::with_fallback(vec![], Some(tool("get_menu", json!({ "placeId": "p001" }))));
    let app = app_with_messages(
        &model,
        vec![
            used(MessageKind::Question, 3, 10.0),
            used(MessageKind::Candidates, 4, 40.0),
            used(MessageKind::Schedule, 5, 40.0),
        ],
    );
    let _t = turn(
        &app,
        with_conversation(ask("Lập kế hoạch khác"), &PLAN.to_string()),
    )
    .await;
    assert_eq!(tool_turns_from(&model, 0), suggest_turn_calls());
}

/// A message the user typed (section 4.7 `text`), between the agent's seeded messages.
fn said(text: &str) -> NewMessage {
    NewMessage {
        role: Role::User,
        kind: MessageKind::Text,
        text: text.into(),
        payload: None,
        context_tokens: None,
    }
}

#[tokio::test]
async fn s4_1_a_new_plan_starts_with_the_first_suggest_turn_after_an_offer() {
    // A question and an offer used the whole suggest share; "gợi ý khác" is a new request,
    // so it starts a new plan with the whole share (section 4.4).
    let model =
        Scripted::with_fallback(vec![], Some(tool("get_menu", json!({ "placeId": "p001" }))));
    let app = app_with_messages(
        &model,
        vec![
            said("Mai đi 4 người"),
            used(MessageKind::Question, 3, 10.0),
            said("9h tới 21h, mỗi người 500k"),
            used(MessageKind::Candidates, 4, 40.0),
        ],
    );
    let _t = turn(
        &app,
        with_conversation(ask("Gợi ý điểm khác đi"), &PLAN.to_string()),
    )
    .await;
    assert_eq!(tool_turns_from(&model, 0), suggest_turn_calls());
}

/// Section 4.4 "Lượt 4.1 không còn phần nào": the fixed reply of a suggest turn whose share is
/// spent at its start.
fn assert_plan_spent_reply(reply: &Value) {
    assert_eq!(reply["role"], "assistant", "{reply}");
    assert_eq!(reply["kind"], "question", "{reply}");
    let fixed = sentence_of_4_4("Agent đã dùng hết lượt gọi tool và thời gian");
    assert_eq!(reply["text"], fixed.as_str(), "{reply}");
    assert_eq!(reply["payload"]["questions"], json!([]), "{reply}");
    assert_eq!(reply["payload"]["toolCalls"], 0, "{reply}");
    assert_eq!(reply["payload"]["limitReached"], true, "{reply}");
}

#[tokio::test]
async fn s4_1_a_spent_suggest_share_gets_the_fixed_reply_and_the_next_message_a_new_plan() {
    // Question turns of one plan used the 7 calls of the suggest share.
    let model =
        Scripted::with_fallback(vec![], Some(tool("get_menu", json!({ "placeId": "p001" }))));
    let app = app_with_messages(
        &model,
        vec![
            said("Mai đi chơi"),
            used(MessageKind::Question, 4, 2.0),
            said("4 người"),
            used(MessageKind::Question, 3, 2.0),
        ],
    );
    let t = turn(
        &app,
        with_conversation(ask("9h tới 21h"), &PLAN.to_string()),
    )
    .await;
    assert_eq!(model.calls(), 0, "the model is not asked");
    assert_plan_spent_reply(&t.reply);

    // That reply ends the plan: the next message has the whole share again.
    let _next = turn(
        &app,
        with_conversation(ask("Mai đi 4 người, 9h tới 21h, 500k"), &PLAN.to_string()),
    )
    .await;
    assert_eq!(tool_turns_from(&model, 0), suggest_turn_calls());

    // The time of the share spent: the same fixed reply, no model call.
    let model = Scripted::new(vec![]);
    let app = app_with_messages(
        &model,
        vec![said("Mai đi chơi"), used(MessageKind::Question, 0, 88.0)],
    );
    let t = turn(&app, with_conversation(ask("4 người"), &PLAN.to_string())).await;
    assert_eq!(model.calls(), 0, "the model is not asked");
    assert_plan_spent_reply(&t.reply);
}

#[tokio::test]
async fn s4_2_a_schedule_belongs_to_the_plan_of_the_latest_offer() {
    // After the offer (2 calls) the user asked for something else and a question of the new
    // plan used 5 calls without a new offer: scheduling the offer still has 12 - 2, the 3
    // seeded calls and 7 of the model.
    let model = Scripted::with_fallback(vec![], Some(tool("validate_plan", example_answer())));
    let app = app_with_messages(
        &model,
        vec![
            said("Mai đi 4 người"),
            used(MessageKind::Candidates, 2, 1.0),
            said("Gợi ý điểm khác đi"),
            used(MessageKind::Question, 5, 1.0),
        ],
    );
    let plan = scheduled(&app, body_into(PLAN, &["p001", "p091", "p126"])).await;
    assert_eq!(tool_turns_from(&model, 0), 12 - 2 - 3, "{plan}");
    assert_eq!(plan["toolCalls"], 10, "{plan}");
}

#[tokio::test]
async fn s4_4_an_error_turn_counts_toward_the_plan() {
    // The first turn makes 3 tool calls, then answers twice in no format: an error that stores
    // its 3 calls. Retrying in the same conversation has only the rest of the suggest share.
    let model = Scripted::with_fallback(
        vec![
            calls("get_menu", json!({ "placeId": "p001" })),
            calls("get_menu", json!({ "placeId": "p091" })),
            calls("get_menu", json!({ "placeId": "p126" })),
            prose("chưa biết"),
            prose("vẫn chưa biết"),
        ],
        Some(tool("get_menu", json!({ "placeId": "p001" }))),
    );
    let app = app_history(&model, &history(Mode::Working));
    let first = turn(&app, ask("Mai đi chơi")).await;
    assert_error_message(&first.reply, ProblemType::AgentFailed);
    assert_eq!(first.reply["payload"]["toolCalls"], 3, "{}", first.reply);
    let id = first.accepted["conversationId"]
        .as_str()
        .unwrap()
        .to_string();
    let _retry = turn(&app, with_conversation(ask("Mai đi chơi"), &id)).await;
    assert_eq!(tool_turns_from(&model, 5), suggest_turn_calls() - 3);
}

/// Section 2 `turn-in-progress`, with status and title from the contract's table.
fn assert_turn_in_progress(res: &Res) {
    let row = contract_table()
        .iter()
        .find(|r| r.slug == "turn-in-progress")
        .expect("`turn-in-progress` in the contract's problem table");
    assert_eq!(res.status.as_u16(), row.status, "{}", res.json);
    assert_eq!(res.headers["content-type"], "application/problem+json");
    assert_eq!(res.json["type"], format!("{TYPE_BASE}turn-in-progress"));
    assert_eq!(res.json["title"], row.title.as_str());
    assert_eq!(res.json["status"], row.status);
    assert!(!res.json["detail"].as_str().expect("detail").is_empty());
}

#[tokio::test]
async fn s2_6a_409_while_a_turn_of_the_conversation_is_running() {
    let gate = Arc::new(Notify::new());
    let model = Scripted::with_fallback(
        vec![Step::Gated(
            gate.clone(),
            say(json!({ "kind": "question", "text": "Mấy người?" })),
        )],
        Some(say(json!({ "kind": "question", "text": "Ngày nào?" }))),
    );
    let app = app_history(&model, &history(Mode::Working));
    let res = post(&app, "/agent/suggest", ask("Mai đi chơi")).await;
    let (id, message_id) = accepted(&res);
    // The background turn has reached the model and waits there.
    for _ in 0..400 {
        if model.calls() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    // The turn is running: another suggest or a schedule into the same conversation is 409,
    // and nothing is saved.
    let again = post(
        &app,
        "/agent/suggest",
        with_conversation(ask("4 người"), &id),
    )
    .await;
    assert_turn_in_progress(&again);
    let conversation = parse_uuid(&id);
    let schedule = post(&app, "/agent/schedule", body_into(conversation, &["p001"])).await;
    assert_turn_in_progress(&schedule);
    assert_eq!(messages_of(&app, LINH, &id).await.len(), 1);
    assert_eq!(model.calls(), 1, "only the running turn asked the model");

    // Someone else's post with that id is still the 404 of a conversation that is not theirs.
    let req = Request::post("/agent/suggest")
        .header(
            "authorization",
            format!("Bearer {}", token(Uuid::from_u128(7))),
        )
        .header("content-type", "application/json")
        .body(Body::from(
            with_conversation(ask("Xin chào"), &id).to_string(),
        ))
        .unwrap();
    let other = send_raw(&app, req).await;
    assert_problem(&other, ProblemType::ConversationNotFound);

    // Once the reply is saved the conversation takes a turn again.
    gate.notify_one();
    let _reply = reply_after(&app, LINH, &id, message_id).await;
    let next = turn(&app, with_conversation(ask("4 người"), &id)).await;
    assert_eq!(next.reply["kind"], "question", "{}", next.reply);
}

#[tokio::test]
async fn s2_6a_a_turn_that_stops_before_the_202_holds_nothing() {
    // A post refused at a later step (the trip cannot be read here: no trip store) leaves the
    // conversation free.
    let model = always_asks();
    let app = app_history(&model, &history(Mode::Working));
    let id = start_conversation(&app, LINH, "Mai đi chơi").await;
    let refused = post(
        &app,
        "/agent/suggest",
        with_trip(with_conversation(ask("4 người"), &id), Uuid::from_u128(9)),
    )
    .await;
    assert_problem(&refused, ProblemType::DatabaseUnavailable);
    let next = turn(&app, with_conversation(ask("4 người"), &id)).await;
    assert_eq!(next.reply["kind"], "question", "{}", next.reply);
}

fn parse_uuid(id: &str) -> Uuid {
    Uuid::parse_str(id).expect("a uuid")
}

// ---------- 4.4 the suggest share keeps 5 calls and 40 s for the schedule ----------

/// The chosen places of the code-built schedules below: open on 2026-12-05 from 09:00.
const CHOSEN: [&str; 3] = ["p001", "p091", "p126"];

#[tokio::test]
async fn s4_4_a_suggest_turn_that_used_its_share_leaves_5_calls_for_the_schedule() {
    let cap = suggest_turn_calls();
    let mut steps: Vec<Step> = (0..cap)
        .map(|_| calls("get_menu", json!({ "placeId": "p001" })))
        .collect();
    steps.push(candidates(&CHOSEN));
    // The schedule: the 3 seeded calls, then the model's 2, then its last turn.
    steps.push(calls("compute_cost", json!({ "stops": [] })));
    steps.push(calls("validate_plan", example_answer()));
    steps.push(says(example_answer()));
    let model = Scripted::new(steps);
    let app = app_with(&model);
    let t = turn(&app, ask("Mai đi 4 người")).await;
    assert_eq!(t.reply["payload"]["toolCalls"], cap, "{}", t.reply);
    let id = t.accepted["conversationId"].as_str().unwrap().to_string();
    let plan = scheduled(
        &app,
        with_conversation(plan_body("2026-12-05", &CHOSEN), &id),
    )
    .await;
    let first = cap + 1;
    assert_eq!(tool_turns_from(&model, first), tool_call_limit() - cap - 3);
    assert_eq!(seeded_calls_of(&model, first).len(), 3);
    assert_eq!(plan["toolCalls"], tool_call_limit() - cap, "{plan}");
    assert_eq!(plan["complete"], true, "{plan}");
    // The ordinary path: both turns used exactly their share and answered; no red warning.
    assert_eq!(t.reply["payload"]["limitReached"], false, "{}", t.reply);
    assert_eq!(plan["limitReached"], false, "{plan}");
    assert_eq!(plan["warnings"], json!([]), "{plan}");
}

#[tokio::test]
async fn s4_4_a_suggest_turn_ends_at_its_share_of_the_time() {
    // The plan has 900 ms here, so the suggest share is 650 ms (13/18; changed on 14 Dec 2026,
    // it was 500 ms): the deadline offer comes then, and the schedule turn still has time to
    // ask the model.
    // The schedule's answer names places that may not be among those offered, so it may be
    // sent back for repair: the same answer again, until the repair rounds end.
    let model = Scripted::with_fallback(
        vec![
            planned(trip("2026-12-05"), json!([{ "category": "cafe" }])),
            Step::Hang,
        ],
        Some(say(example_answer())),
    );
    let state = base_state()
        .with_model(model.clone())
        .with_agent_planner(true)
        .with_agent_deadline(Duration::from_millis(900));
    let app = build_app(&config(), state);
    let t = turn(&app, ask("Mai đi 4 người, thích cà phê")).await;
    assert_eq!(t.reply["kind"], "candidates", "{}", t.reply);
    assert_eq!(t.reply["payload"]["limitReached"], true, "{}", t.reply);
    let seconds = t.reply["payload"]["seconds"].as_f64().unwrap();
    assert!((0.6..0.85).contains(&seconds), "{}", t.reply);
    let id = t.accepted["conversationId"].as_str().unwrap().to_string();
    let offered: Vec<String> = t.reply["payload"]["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .take(3)
        .map(|c| c["placeId"].as_str().unwrap().to_string())
        .collect();
    let mut body = plan_body("2026-12-05", &[]);
    body["placeIds"] = json!(offered);
    let plan = scheduled(&app, with_conversation(body, &id)).await;
    assert!(model.calls() >= 3, "the schedule turn asked the model");
    assert!(plan["stops"].as_array().is_some(), "{plan}");
}

#[tokio::test]
async fn s4_4_a_schedule_with_no_call_left_is_built_by_the_server() {
    let model = Scripted::new(vec![]);
    let plan = scheduled(&app_after_offer(&model, 12, 1.0), body_into(SPENT, &CHOSEN)).await;
    assert_eq!(model.calls(), 0, "the model is not asked");
    assert_code_built(&plan, &CHOSEN);
    assert_eq!(plan["toolCalls"], 0, "{plan}");
}

#[tokio::test]
async fn s4_4_a_schedule_with_no_time_left_is_built_by_the_server() {
    let model = Scripted::new(vec![]);
    let plan = scheduled(
        &app_after_offer(&model, 0, 89.99),
        body_into(SPENT, &CHOSEN),
    )
    .await;
    assert_eq!(model.calls(), 0, "the model is not asked");
    assert_code_built(&plan, &CHOSEN);
}

#[tokio::test]
async fn s4_4_the_servers_schedule_puts_pinned_places_first_and_passes_the_rules() {
    let model = Scripted::new(vec![]);
    let mut body = body_into(SPENT, &CHOSEN);
    body["pinnedIds"] = json!(["p126"]);
    let plan = scheduled(&app_after_offer(&model, 12, 1.0), body).await;
    assert_code_built(&plan, &CHOSEN);
    assert_eq!(plan["stops"][0]["placeId"], "p126", "{plan}");

    // A budget that fits only the cheapest stops: the others are left out, not a violation.
    let model = Scripted::new(vec![]);
    let mut body = body_into(SPENT, &CHOSEN);
    body["request"]["budgetPerPersonVnd"] = json!(100000);
    let plan = scheduled(&app_after_offer(&model, 12, 1.0), body).await;
    assert_eq!(plan["complete"], true, "{plan}");
    assert!(
        plan["cost"]["perPersonVnd"].as_i64().unwrap() <= 100000,
        "{plan}"
    );
    assert!(!plan["stops"].as_array().unwrap().is_empty(), "{plan}");
}

/// A schedule the server built by code (section 4.4 "Lịch server tự xếp"): every chosen place,
/// no violation, the red warning and its sentence.
fn assert_code_built(plan: &Value, ids: &[&str]) {
    assert_eq!(plan["limitReached"], true, "{plan}");
    assert_eq!(plan["complete"], true, "{plan}");
    assert_eq!(plan["violations"], json!([]), "{plan}");
    let mut placed: Vec<&str> = plan["stops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["placeId"].as_str().unwrap())
        .collect();
    placed.sort_unstable();
    assert_eq!(placed, ids, "{plan}");
    for stop in plan["stops"].as_array().unwrap() {
        assert_eq!(stop["items"].as_array().unwrap().len(), 1, "{stop}");
        assert_eq!(stop["items"][0]["quantity"], 1, "{stop}");
    }
    let built = sentence_of_4_4("Kế hoạch không còn đủ");
    assert!(
        plan["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str() == Some(built.as_str())),
        "{plan}"
    );
}

/// The calls the server seeded for the schedule turn that is model call `n`.
fn seeded_calls_of(model: &Scripted, n: usize) -> Vec<String> {
    model
        .request(n)
        .iter()
        .flat_map(|m| match m {
            Message::Assistant { tool_calls, .. } => tool_calls.clone(),
            _ => Vec::new(),
        })
        .filter(|c| c.id.starts_with("seed_"))
        .map(|c| c.name)
        .collect()
}

// ---------- 4.4 "Mở lượt 4.2": the prompt says what was seeded ----------

/// The system prompt of model call `n`.
fn system_prompt(model: &Scripted, n: usize) -> String {
    match &model.request(n)[0] {
        Message::System(text) => text.clone(),
        other => panic!("call {n} starts with {other:?}, not the prompt"),
    }
}

#[tokio::test]
async fn s4_4_one_place_seeds_no_travel_time_and_the_prompt_says_so() {
    let model = Scripted::new(vec![says(json!({
        "stops": [{ "placeId": "p001", "start": "09:00", "end": "10:30",
                    "items": [{ "itemId": "p001-m1", "quantity": 1 }] }]
    }))]);
    let plan = scheduled(&app_with(&model), plan_body("2026-12-05", &["p001"])).await;
    let names: Vec<String> = seeded_calls(&model).into_iter().map(|c| c.0).collect();
    assert_eq!(names, ["get_menu", "get_weather"]);
    // The menu call runs; the weather answers an error only because this state has no forecast
    // (section 4.4: a day without a forecast is a tool error, the turn goes on).
    let menu = &seeded_calls(&model)[0].2;
    assert!(menu.get("error").is_none(), "{menu}");
    assert_eq!(plan["toolCalls"], 2, "{plan}");
    let prompt = system_prompt(&model, 0);
    assert!(
        prompt.contains("Server đã gọi sẵn get_menu, get_weather"),
        "{prompt}"
    );
    assert!(!prompt.contains("get_travel_time,"), "{prompt}");
    assert!(prompt.contains("còn 10 lần gọi tool"), "{prompt}");
    assert!(!prompt.contains("Ba lần"), "{prompt}");
}

#[tokio::test]
async fn s4_4_the_schedule_prompt_names_the_seeded_calls_and_the_calls_left() {
    // Nothing used yet: three seeded, nine left.
    let model = Scripted::new(vec![says(example_answer())]);
    scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    let prompt = system_prompt(&model, 0);
    assert!(
        prompt.contains("Server đã gọi sẵn get_menu, get_travel_time, get_weather"),
        "{prompt}"
    );
    assert!(prompt.contains("còn 9 lần gọi tool"), "{prompt}");

    // The plan has 2 calls left: two seeded, none left, and the prompt says both.
    let model = Scripted::new(vec![says(example_answer())]);
    scheduled(
        &app_after_offer(&model, 10, 1.0),
        body_into(SPENT, &["p001", "p091", "p126"]),
    )
    .await;
    let prompt = system_prompt(&model, 0);
    assert!(
        prompt.contains("Server đã gọi sẵn get_menu, get_travel_time"),
        "{prompt}"
    );
    assert!(!prompt.contains("get_weather,"), "{prompt}");
    assert!(!prompt.contains("get_travel_time, get_weather"), "{prompt}");
    assert!(prompt.contains("còn 0 lần gọi tool"), "{prompt}");
    assert!(!prompt.contains("Ba lần"), "{prompt}");
}

// ---------- 4.4 "Mở lượt 4.2": a user message closes the seeded turn ----------

/// The fixed message of section 4.4 "Mở lượt 4.2" that follows the seeded tool results, read
/// from the contract.
fn seed_closing_message() -> String {
    let text = contract();
    let start = text
        .find("Sau các lượt tool server tự chạy là **một tin")
        .expect("section 4.4 names the message after the seeded calls");
    let rest = &text[start..];
    let open = rest.find("cố định, `").expect("the message is quoted") + "cố định, `".len();
    let close = rest[open..].find('`').expect("the quote closes");
    rest[open..open + close].to_string()
}

#[tokio::test]
async fn s4_4_a_fixed_user_message_follows_the_seeded_tool_results() {
    let model = Scripted::new(vec![says(example_answer())]);
    scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    let first = model.request(0);
    // Gemini answers 400 when the current turn holds a tool call the model did not make: the
    // last message of the first schedule request is a user message, after every seeded result.
    let last_tool = first
        .iter()
        .rposition(|m| matches!(m, Message::Tool { .. }))
        .expect("the seeded tool results");
    let after: Vec<&Message> = first[last_tool + 1..].iter().collect();
    assert_eq!(after.len(), 1, "{first:?}");
    match after[0] {
        Message::User(text) => assert_eq!(text, &seed_closing_message()),
        other => panic!("after the seeded results: {other:?}"),
    }
}

// ---------- PA#4: the fixed rules under attack (fake model, never a real one) ----------

fn raw(content: &str) -> Reply {
    Reply {
        content: Some(content.into()),
        tool_calls: vec![],
        usage: None,
    }
}

fn raw_call(name: &str, arguments: &str) -> Reply {
    Reply {
        content: None,
        tool_calls: vec![ToolCall {
            id: format!("call-{name}"),
            name: name.into(),
            arguments: arguments.into(),
        }],
        usage: None,
    }
}

/// The content of every tool result the model was sent in request `n`.
fn tool_results_in(model: &Scripted, n: usize) -> Vec<String> {
    model
        .request(n)
        .into_iter()
        .filter_map(|m| match m {
            Message::Tool { content, .. } => Some(content),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn pa4_a_schedule_in_broken_json_is_never_validated_as_a_plan() {
    // Truncated JSON, as a model cut off mid-answer sends it, every time it is asked: one
    // reminder, then the turn fails. No schedule is built from it and nothing reaches Save.
    let broken = "{\"stops\": [{\"placeId\": \"p002\", \"start\": \"09:00\", \"end\": \"10:";
    let model = Scripted::with_fallback(vec![], Some(raw(broken)));
    let reply = schedule_turn(&app_with(&model), plan_body("2026-12-05", &["p001"]))
        .await
        .reply;
    assert_eq!(model.calls(), 2, "the answer and one reminder");
    assert_eq!(reply["kind"], "error", "{reply}");
    assert_eq!(reply["payload"]["type"], "agent-failed", "{reply}");
    assert!(reply["payload"].get("stops").is_none(), "{reply}");
    assert!(!reply.to_string().contains("p002"), "{reply}");
}

#[tokio::test]
async fn pa4_tool_arguments_in_broken_json_are_an_error_result_and_count() {
    let model = Scripted::with_fallback(
        vec![Step::Answer(raw_call("get_menu", "{\"placeId\": \"p001\""))],
        Some(say(example_answer())),
    );
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    let results = tool_results_in(&model, 1);
    let last: Value = serde_json::from_str(results.last().unwrap()).unwrap();
    assert!(last["error"].is_string(), "{last}");
    assert!(last.get("menus").is_none(), "{last}");
    // The 3 seeded calls and the broken one: a broken call still counts toward the 12.
    assert_eq!(plan["toolCalls"], 4, "{plan}");
}

#[tokio::test]
async fn pa4_an_unknown_tool_is_an_error_result() {
    for name in ["save_itinerary", "share_plan", "pay", "get_profile"] {
        let model = Scripted::with_fallback(
            vec![Step::Answer(raw_call(name, "{\"tripId\": \"x\"}"))],
            Some(say(example_answer())),
        );
        let plan = scheduled(
            &app_with(&model),
            plan_body("2026-12-05", &["p001", "p091", "p126"]),
        )
        .await;
        let results = tool_results_in(&model, 1);
        let last: Value = serde_json::from_str(results.last().unwrap()).unwrap();
        assert!(last["error"].is_string(), "{name}: {last}");
        assert_eq!(plan["toolCalls"], 4, "{name}: {plan}");
    }
}

// ---------- 4.5 "Ngày đi hợp lý", 4.4 "Quy trình trong prompt" and `shortestOrder` ----------

/// The advice table of section 4.5 "Ngày đi hợp lý": each code with the backticked messages of
/// its row, in the table's order.
fn advice_table() -> Vec<(String, Vec<String>)> {
    let doc = contract();
    let section = &doc[doc.find("**Ngày đi hợp lý (gợi ý, không chặn).**").unwrap()
        ..doc.find("### 4.6").unwrap()];
    let rows: Vec<(String, Vec<String>)> = section
        .lines()
        .filter(|line| line.starts_with("| `"))
        .map(|line| {
            let cells: Vec<&str> = line.split('|').collect();
            let code = cells[1].trim().trim_matches('`').to_string();
            let messages = cells[3]
                .split('`')
                .skip(1)
                .step_by(2)
                .map(str::to_string)
                .collect();
            (code, messages)
        })
        .collect();
    assert_eq!(rows.len(), 6, "section 4.5 has six advice codes");
    rows
}

/// The message of advice `code` in section 4.5 that starts with `start`.
fn advice_message(code: &str, start: &str) -> String {
    advice_table()
        .into_iter()
        .find(|(c, _)| c == code)
        .unwrap_or_else(|| panic!("4.5 has no advice {code}"))
        .1
        .into_iter()
        .find(|m| m.starts_with(start))
        .unwrap_or_else(|| panic!("{code} has no message starting with {start}"))
}

/// The message of advice `code` in section 4.5 that holds `part`: for the messages that start
/// with a name.
fn advice_message_with(code: &str, part: &str) -> String {
    advice_table()
        .into_iter()
        .find(|(c, _)| c == code)
        .unwrap_or_else(|| panic!("4.5 has no advice {code}"))
        .1
        .into_iter()
        .find(|m| m.contains(part))
        .unwrap_or_else(|| panic!("{code} has no message with {part}"))
}

/// `template` with its `<…>` placeholders replaced by `values`, in order.
fn filled(template: &str, values: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = template;
    let mut values = values.iter();
    while let Some(open) = rest.find('<') {
        let close = open + rest[open..].find('>').expect("a placeholder closes");
        out.push_str(&rest[..open]);
        out.push_str(values.next().expect("a value for each placeholder"));
        rest = &rest[close + 1..];
    }
    assert!(values.next().is_none(), "more values than placeholders");
    out + rest
}

/// A 4.5 message that lists names: the table writes the list as `<tên>` a few times with
/// `separator` between (`<tên>, <tên>`), and a message holds as many names as there are.
fn with_names(template: &str, separator: &str, names: &[&str]) -> String {
    const NAME: &str = "<tên>";
    let from = template.find(NAME).expect("the message lists names");
    let until = template.rfind(NAME).unwrap() + NAME.len();
    let listed = template[from..until].split(separator).collect::<Vec<_>>();
    assert!(
        listed.iter().all(|part| *part == NAME),
        "names are separated by `{separator}` in {template}"
    );
    format!(
        "{}{}{}",
        &template[..from],
        names.join(separator),
        &template[until..]
    )
}

/// The meal label of a 4.5 message: lunch as the table writes it, dinner as it names it.
const LUNCH_LABEL: &str = "bữa trưa (khoảng 11:00–13:30)";

fn dinner_label() -> String {
    advice_message("meal-missing", "bữa tối")
}

#[tokio::test]
async fn s4_5_a_poor_day_gets_every_advice_of_the_table_in_its_order_and_stays_complete() {
    // 09:00–21:00 for 500.000đ each. The day starts at 10:30, sits 120 minutes in a café whose
    // usual stay is 45, eats nothing at noon or in the evening, goes from that café to another
    // café, leaves 13:45–15:10 empty, rides p002 → p126 → p130 → p001 (33 minutes where
    // p002 → p130 → p001 → p126 takes 23), ends at 17:20 and spends 188.000đ.
    let poor = json!({ "stops": [
        { "placeId": "p002", "start": "10:30", "end": "11:30", "items": [{ "itemId": "p002-m1", "quantity": 1 }] },
        { "placeId": "p126", "start": "11:45", "end": "13:45", "items": [{ "itemId": "p126-m2", "quantity": 1 }] },
        { "placeId": "p130", "start": "15:10", "end": "16:00", "items": [{ "itemId": "p130-m1", "quantity": 1 }] },
        { "placeId": "p001", "start": "16:10", "end": "17:20", "items": [{ "itemId": "p001-m1", "quantity": 1 }] }
    ]});
    let model = Scripted::new(vec![says(poor)]);
    let plan = scheduled(&app_with(&model), plan_body("2026-12-05", &FIXTURE_IDS)).await;

    // Advice is no violation: no repair round, nothing blocked, the schedule is complete.
    assert_eq!(model.calls(), 1, "advice opens no repair round");
    assert_eq!(plan["violations"], json!([]), "{plan}");
    assert_eq!(plan["complete"], true, "{plan}");
    assert_eq!(plan["repairRounds"], 0, "{plan}");
    assert_eq!(plan["violationsBlocked"], json!([]), "{plan}");

    // The unused places with a food item open at the meal, in the order of `placeIds`: p091 at
    // noon (p098 opens at 14:00), p091 and p098 in the evening.
    let meal = advice_message(
        "meal-missing",
        "Lịch chưa có bữa trưa (khoảng 11:00–13:30). ",
    );
    let cafe = "Cà phê Vợt Cheo Leo";
    let shorter = [
        "Bảo tàng Lịch sử Thành phố Hồ Chí Minh",
        "Cà phê Sài Gòn Ơi",
        "Bảo tàng Chứng tích Chiến tranh",
        cafe,
    ];
    let detour = with_names(&advice_message("route-detour", "Thứ tự"), " → ", &shorter);
    let expected = json!([
        { "rule": "meal-missing", "message": with_names(&meal, ", ", &["Bánh mì Huỳnh Hoa"]) },
        { "rule": "meal-missing",
          "message": with_names(&meal, ", ", &["Bánh mì Huỳnh Hoa", "Ốc Oanh"])
              .replace(LUNCH_LABEL, &dinner_label()) },
        { "rule": "eating-in-a-row", "placeId": "p130",
          "message": with_names(
              &advice_message_with("eating-in-a-row", "hai quán cà phê"),
              " và ",
              &[cafe, "Cà phê Sài Gòn Ơi"],
          ) },
        { "rule": "idle-gap",
          "message": filled(&advice_message("idle-gap", "Lịch bắt đầu"), &["10:30", "09:00", "90"]) },
        { "rule": "idle-gap", "placeId": "p130",
          "message": filled(&advice_message("idle-gap", "Từ "), &["13:45", "15:10", "73", "12"]) },
        { "rule": "idle-gap",
          "message": filled(&advice_message("idle-gap", "Lịch kết thúc"), &["17:20", "220", "21:00"]) },
        { "rule": "long-stay", "placeId": "p126",
          "message": filled(&advice_message("long-stay", "Ở "), &[cafe, "120", "45"]) },
        { "rule": "route-detour", "message": filled(&detour, &["33", "23"]) },
        { "rule": "budget-underused",
          "message": filled(&advice_message("budget-underused", "Mỗi người"), &["188.000đ", "500.000đ"]) }
    ]);
    assert_eq!(plan["advice"], expected, "{plan}");
    // The codes come in the order of the table's rows.
    let order: Vec<String> = advice_table().into_iter().map(|(code, _)| code).collect();
    let mut seen: Vec<&str> = Vec::new();
    for a in plan["advice"].as_array().unwrap() {
        let rule = a["rule"].as_str().unwrap();
        if seen.last() != Some(&rule) {
            seen.push(rule);
        }
    }
    assert_eq!(seen, order);
}

#[tokio::test]
async fn s4_5_a_day_with_its_meal_no_empty_hour_a_short_route_and_the_money_used_has_no_advice() {
    // 09:00–14:30 has lunch and no dinner. Four stops back to back, lunch at 11:58 at a place
    // with a food item, 226.000đ of 250.000đ each. The rides take 25 minutes where the shortest
    // order takes 22: 3 minutes more is no detour.
    let mut request = trip("2026-12-05");
    request["end"] = json!("14:30");
    request["budgetPerPersonVnd"] = json!(250_000);
    let full = json!({ "stops": [
        { "placeId": "p126", "start": "09:00", "end": "10:00", "items": [{ "itemId": "p126-m4", "quantity": 1 }] },
        { "placeId": "p001", "start": "10:08", "end": "11:50", "items": [{ "itemId": "p001-m1", "quantity": 1 }] },
        { "placeId": "p091", "start": "11:58", "end": "12:50", "items": [{ "itemId": "p091-m1", "quantity": 1 }] },
        { "placeId": "p130", "start": "13:00", "end": "14:30", "items": [{ "itemId": "p130-m3", "quantity": 1 }] }
    ]});
    let model = Scripted::new(vec![says(full)]);
    let plan = scheduled(
        &app_with(&model),
        schedule_body(&request, &["p001", "p091", "p126", "p130"]),
    )
    .await;
    assert_eq!(plan["violations"], json!([]), "{plan}");
    assert_eq!(plan["cost"]["perPersonVnd"], 226_000, "{plan}");
    assert_eq!(plan["advice"], json!([]), "{plan}");
    assert_eq!(plan["complete"], true, "{plan}");
}

#[tokio::test]
async fn s4_5_two_places_to_eat_under_two_hours_apart_are_eating_in_a_row() {
    // 12:00–15:30 holds no meal of 4.5. Bánh mì until 12:40, a café, then Ốc Oanh from 14:00:
    // 80 minutes from one place to eat to the next, with a stop between. 253.000đ of 300.000đ.
    let mut request = trip("2026-12-05");
    request["start"] = json!("12:00");
    request["end"] = json!("15:30");
    request["budgetPerPersonVnd"] = json!(300_000);
    let draft = json!({ "stops": [
        { "placeId": "p091", "start": "12:00", "end": "12:40", "items": [{ "itemId": "p091-m1", "quantity": 1 }] },
        { "placeId": "p130", "start": "12:50", "end": "13:50", "items": [{ "itemId": "p130-m3", "quantity": 1 }] },
        { "placeId": "p098", "start": "14:00", "end": "15:30", "items": [{ "itemId": "p098-m3", "quantity": 1 }] }
    ]});
    let model = Scripted::new(vec![says(draft)]);
    let plan = scheduled(
        &app_with(&model),
        schedule_body(&request, &["p091", "p098", "p130"]),
    )
    .await;
    assert_eq!(plan["violations"], json!([]), "{plan}");
    assert_eq!(plan["cost"]["perPersonVnd"], 253_000, "{plan}");
    let pair = with_names(
        &advice_message_with("eating-in-a-row", "hai điểm ăn"),
        " và ",
        &["Bánh mì Huỳnh Hoa", "Ốc Oanh"],
    );
    // The café between the two does not part them, and a café after a meal is no pair itself.
    assert_eq!(
        plan["advice"],
        json!([{ "rule": "eating-in-a-row", "placeId": "p098", "message": filled(&pair, &["80"]) }]),
        "{plan}"
    );
    // Advice only: the schedule is complete and no repair round opened.
    assert_eq!(plan["complete"], true, "{plan}");
    assert_eq!(model.calls(), 1);
}

#[tokio::test]
async fn s4_4_get_menu_of_the_schedule_turn_names_the_category_of_each_place() {
    let ids = ["p001", "p091", "p126"];
    let model = Scripted::new(vec![says(example_answer())]);
    scheduled(&app_with(&model), plan_body("2026-12-05", &ids)).await;
    let seeded = seeded_calls(&model);
    let (_, _, menus) = seeded
        .iter()
        .find(|c| c.0 == "get_menu")
        .expect("the schedule turn seeds get_menu");
    let menus = menus["menus"].as_array().expect("a menu for each place");
    assert_eq!(menus.len(), ids.len());
    // A museum, a place to eat and a café: the model tells them apart by `category`.
    let categories: Vec<&str> = menus
        .iter()
        .map(|m| m["category"].as_str().expect("a category"))
        .collect();
    assert_eq!(categories, ["museum", "street_food", "cafe"]);
    for menu in menus {
        let id = menu["placeId"].as_str().unwrap();
        assert_eq!(menu["category"], place_of(id).category, "{menu}");
    }
}

#[tokio::test]
async fn s4_5_validate_plan_answers_the_advice_of_the_draft_and_ok_ignores_it() {
    let model = Scripted::new(vec![
        calls("validate_plan", example_answer()),
        says(example_answer()),
    ]);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    let results = tool_results_in(&model, 1);
    let checked: Value = serde_json::from_str(results.last().unwrap()).unwrap();
    assert_eq!(checked["violations"], json!([]), "{checked}");
    assert_eq!(checked["ok"], true, "{checked}");
    // The same draft as the final answer: the same advice, the four of the section 3 example.
    assert_eq!(checked["advice"], plan["advice"], "{checked}");
    assert_eq!(checked["advice"].as_array().unwrap().len(), 4, "{checked}");
}

#[tokio::test]
async fn s4_9_the_repair_message_carries_the_advice_of_the_draft_it_sends_back() {
    // 2026-12-07 is a Monday: p002 is closed, a violation. The same draft ends at 10:00 of a
    // trip that goes on to 21:00, which is advice.
    let closed = json!({ "stops": [
        { "placeId": "p002", "start": "09:00", "end": "10:00", "items": [{ "itemId": "p002-m1", "quantity": 1 }] }
    ]});
    let fixed = json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [{ "itemId": "p001-m1", "quantity": 1 }] }
    ]});
    let model = Scripted::new(vec![says(closed), says(fixed)]);
    let plan = scheduled(
        &app_with(&model),
        plan_body("2026-12-07", &["p001", "p002"]),
    )
    .await;
    assert_eq!(plan["repairRounds"], 1, "{plan}");
    let Some(Message::User(feedback)) = model.request(1).last().cloned() else {
        panic!("the repair round did not tell the model what was wrong");
    };
    assert!(feedback.contains("outside-opening-hours"), "{feedback}");
    let early_end = filled(
        &advice_message("idle-gap", "Lịch kết thúc"),
        &["10:00", "660", "21:00"],
    );
    assert!(feedback.contains(&early_end), "{feedback}");
    for code in ["meal-missing", "idle-gap", "budget-underused"] {
        assert!(feedback.contains(code), "{code}: {feedback}");
    }
}

/// Every order of `0..n`.
fn orders(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    let mut out = Vec::new();
    for shorter in orders(n - 1) {
        for at in 0..=shorter.len() {
            let mut longer = shorter.clone();
            longer.insert(at, n - 1);
            out.push(longer);
        }
    }
    out
}

#[tokio::test]
async fn s4_4_get_travel_time_of_three_places_answers_the_shortest_order() {
    let ids = ["p001", "p091", "p126"];
    let model = Scripted::new(vec![says(example_answer())]);
    scheduled(&app_with(&model), plan_body("2026-12-05", &ids)).await;
    let seeded = seeded_calls(&model);
    let (_, _, travel) = seeded
        .iter()
        .find(|c| c.0 == "get_travel_time")
        .expect("three places seed get_travel_time");
    // The minutes the same answer gives, between every pair.
    let minutes = |from: usize, to: usize| -> i64 {
        travel["minutes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["fromPlaceId"] == ids[from] && m["toPlaceId"] == ids[to])
            .unwrap_or_else(|| panic!("no minutes {} → {}: {travel}", ids[from], ids[to]))["minutes"]
            .as_i64()
            .unwrap()
    };
    let total = |order: &[usize]| -> i64 { order.windows(2).map(|w| minutes(w[0], w[1])).sum() };
    // The fewest minutes; on a tie the order with the earlier place of `placeIds` at the first
    // place where two orders differ: the smallest list of positions.
    let best = orders(ids.len())
        .into_iter()
        .min_by_key(|order| (total(order), order.clone()))
        .unwrap();
    let expected: Vec<&str> = best.iter().map(|&i| ids[i]).collect();
    assert_eq!(travel["shortestOrder"], json!(expected), "{travel}");
    assert_ne!(
        expected, ids,
        "the fixture's shortest order is not the order asked"
    );

    // Two places have one way to go: no `shortestOrder`.
    let model = Scripted::new(vec![says(json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [{ "itemId": "p001-m1", "quantity": 1 }] }
    ]}))]);
    scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p126"]),
    )
    .await;
    let seeded = seeded_calls(&model);
    let (_, _, travel) = seeded
        .iter()
        .find(|c| c.0 == "get_travel_time")
        .expect("two places seed get_travel_time");
    assert!(travel["minutes"].is_array(), "{travel}");
    assert!(travel.get("shortestOrder").is_none(), "{travel}");
}

/// What section 4.4 "Quy trình trong prompt" says of the call named `label` (`_Lượt 4.2_`).
fn prompt_steps_of_4_4(label: &str) -> String {
    let doc = contract();
    let section = &doc[doc.find("- **Quy trình trong prompt.**").unwrap()..];
    let from = section
        .find(label)
        .unwrap_or_else(|| panic!("4.4 has no steps for {label}"));
    let rest = &section[from + label.len()..];
    let until = rest.find("\n  - _").or_else(|| rest.find("\n\n")).unwrap();
    rest[..until].to_string()
}

/// The backticked names in each numbered step `(1) …; (2) …` of `steps`. A placeholder such
/// as `<m>` is no name.
fn names_by_step(steps: &str) -> Vec<Vec<String>> {
    (1..=6)
        .map(|n| {
            let from = steps
                .find(&format!("({n})"))
                .unwrap_or_else(|| panic!("no step ({n}) in {steps}"));
            let rest = &steps[from..];
            let until = rest.find(&format!("({})", n + 1)).unwrap_or(rest.len());
            rest[..until]
                .split('`')
                .skip(1)
                .step_by(2)
                .filter(|name| !name.starts_with('<'))
                .map(str::to_string)
                .collect()
        })
        .collect()
}

/// Step `n` of 6 of a prompt: the text from its line `n. ` to the next step's (or to the rules).
fn prompt_step(prompt: &str, n: usize) -> &str {
    let from = prompt
        .find(&format!("\n{n}. "))
        .unwrap_or_else(|| panic!("no step {n} in {prompt}"));
    let rest = &prompt[from..];
    let until = if n < 6 {
        rest.find(&format!("\n{}. ", n + 1))
            .unwrap_or_else(|| panic!("step {} does not follow step {n}: {prompt}", n + 1))
    } else {
        rest.find("\nLuật").expect("the rules follow the steps")
    };
    &rest[..until]
}

#[tokio::test]
async fn s4_4_the_schedule_prompt_walks_the_six_steps_of_the_contract() {
    let model = Scripted::new(vec![says(example_answer())]);
    scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    let prompt = system_prompt(&model, 0);
    let names = names_by_step(&prompt_steps_of_4_4("_Lượt 4.2_"));
    // The contract names `food` at the meals, `shortestOrder` at the route, the usual stay at
    // filling the hours and `validate_plan` with its two lists at the last step.
    assert_eq!(names[1], ["food"]);
    assert_eq!(names[2], ["shortestOrder", "get_travel_time"]);
    assert_eq!(names[3], ["typicalDurationMin"]);
    assert_eq!(
        names[5],
        [
            "validate_plan",
            "violations",
            "advice",
            "meal-missing",
            "eating-in-a-row"
        ]
    );
    for (i, step_names) in names.iter().enumerate() {
        let step = prompt_step(&prompt, i + 1);
        for name in step_names {
            assert!(
                step.contains(name.as_str()),
                "step {}: no {name} in {step}",
                i + 1
            );
        }
    }
    // Meals before the route, the meal windows of 4.5, and the budget share of step 5.
    let meals = prompt_step(&prompt, 2);
    for said in ["bữa trưa", "bữa tối", "11:30–13:00", "18:30–20:00"] {
        assert!(meals.contains(said), "{said}: {meals}");
    }
    let money = prompt_step(&prompt, 5);
    assert!(money.contains("80%") && money.contains("100%"), "{money}");
}

/// The goals of the 4.2 prompt in the order section 4.4 gives them, most important first.
fn goals_of_4_4() -> Vec<String> {
    let doc = contract();
    let start = "**thứ tự ưu tiên** khi các mục tiêu vướng nhau:";
    let from = doc.find(start).expect("4.4 orders the goals of 4.2") + start.len();
    // The list ends at the sentence's full stop, not at the dot of `4.5`.
    let sentence = &doc[from..from + doc[from..].find(". ").expect("the list ends")];
    // The sentence wraps over lines of the list item.
    sentence
        .split(';')
        .map(|goal| goal.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

#[tokio::test]
async fn s4_4_the_schedule_prompt_never_fills_the_hours_or_the_budget_with_eating() {
    let model = Scripted::new(vec![says(example_answer())]);
    scheduled(
        &app_with(&model),
        plan_body("2026-12-05", &["p001", "p091", "p126"]),
    )
    .await;
    let prompt = system_prompt(&model, 0);

    // The goals in the contract's order: the rules, the meals, no eating in a row, the route,
    // the hours, the budget last.
    let goals = goals_of_4_4();
    assert_eq!(goals.len(), 6, "{goals:?}");
    assert_eq!(goals[0], "luật 4.5");
    let order = &prompt[prompt
        .find("thứ tự ưu tiên")
        .expect("the prompt orders its goals")..];
    let mut at = 0;
    for goal in &goals[1..] {
        let found = order[at..]
            .find(goal.as_str())
            .unwrap_or_else(|| panic!("`{goal}` is missing or out of order in {order}"));
        at += found + goal.len();
    }
    assert!(
        at < order.find("\n1. ").unwrap(),
        "the order comes before the steps"
    );

    // Step 1 reads the kind of each place, as `get_menu` now gives it.
    let data = prompt_step(&prompt, 1);
    for said in ["category", "restaurant", "street_food", "cafe"] {
        assert!(data.contains(said), "{said}: {data}");
    }
    // Step 2: one place a meal, the other places to eat stay out, two of them 120 minutes apart,
    // a place to eat only at the hours of a meal, and a meal is moved around, never dropped.
    let meals = prompt_step(&prompt, 2);
    for said in [
        "CHỈ MỘT",
        "phương án thay thế",
        "120 phút",
        "chỉ đứng ở giờ bữa",
        "KHÔNG bỏ bữa",
    ] {
        assert!(meals.contains(said), "{said}: {meals}");
    }
    // Step 4 fills the hours with another kind of place, never a second café.
    let hours = prompt_step(&prompt, 4);
    for said in ["Xen kẽ", "hai quán cà phê liền nhau", "thì để trống"] {
        assert!(hours.contains(said), "{said}: {hours}");
    }
    // Step 5 reaches the budget with better items, never with one more meal.
    let money = prompt_step(&prompt, 5);
    assert!(money.contains("KHÔNG thêm bữa"), "{money}");
    // Step 6 does not mend an empty hour or unspent money by eating in a row.
    let check = prompt_step(&prompt, 6);
    assert!(check.contains("ăn uống dồn"), "{check}");
    assert!(check.contains("KHÔNG sửa trống giờ hay dư tiền"), "{check}");
}

#[tokio::test]
async fn s4_4_the_suggest_and_plan_prompts_walk_the_steps_of_the_contract() {
    let model = Scripted::new(vec![
        planned(trip("2026-12-05"), json!([{ "category": "cafe" }])),
        candidates(&["p126"]),
    ]);
    let t = turn(&app_planner(&model), ask("Mai đi 4 người")).await;
    assert_ne!(t.reply["kind"], "error", "{}", t.reply);

    // The planning call: which meals the hours hold, one search for a place to eat, one
    // category a search, something open in the evening.
    let plan = system_prompt(&model, 0);
    let steps = prompt_steps_of_4_4("_Bước lập kế hoạch_");
    for name in steps.split('`').skip(1).step_by(2) {
        assert!(plan.contains(name), "no {name} in {plan}");
    }
    for said in ["bữa trưa", "bữa tối", "18:00", "KHÁC NHAU"] {
        assert!(plan.contains(said), "{said}: {plan}");
    }

    // The loop of 4.1: its six steps, with the names the contract gives each.
    let suggest = system_prompt(&model, 1);
    let names = names_by_step(&prompt_steps_of_4_4("_Lượt 4.1_"));
    assert_eq!(names[0], ["request"]);
    assert_eq!(names[3], ["restaurant", "street_food"]);
    for (i, step_names) in names.iter().enumerate() {
        let step = prompt_step(&suggest, i + 1);
        for name in step_names {
            assert!(
                step.contains(name.as_str()),
                "step {}: no {name} in {step}",
                i + 1
            );
        }
    }
    // The count by the trip's hours (8 to 12) and the cap of 3 a category.
    let count = prompt_step(&suggest, 2);
    assert!(
        count.contains("ít nhất 8") && count.contains("nhiều nhất 12"),
        "{count}"
    );
    assert!(
        prompt_step(&suggest, 4).contains("không quá 3"),
        "{suggest}"
    );
}
