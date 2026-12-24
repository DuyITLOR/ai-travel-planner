//! The trace of an agent turn, docs/contract/agent.md section 4.10: what each `/agent/suggest`
//! and `/agent/schedule` turn records, through the router with a scripted model. Places come
//! from the real data set in an `InMemoryPlaceStore`, the history is an
//! `InMemoryConversationStore`, traces go to an `InMemoryTraceStore`: no network, no database,
//! no LLM. Background turns are awaited in bounded loops, never one fixed sleep.

use std::{
    collections::VecDeque,
    io::Write,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use atp_api::{
    AppState,
    admin::store::InMemoryAdminStore,
    agent::{
        conversations::{InMemoryConversationStore, MessageKind, Mode, NewMessage, Role},
        llm::{ChatModel, Message, ModelFuture, Reply, ToolCall, ToolChoice, Usage},
        model::{MenuItem, Place, TravelTime},
        store::InMemoryPlaceStore,
        trace::{RunRecord, Turn},
        trace_store::InMemoryTraceStore,
    },
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    companions::store::InMemoryCompanionStore,
    config::Config,
    db::Db,
    posts::memory::InMemoryPostStore,
};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde::Deserialize;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "agent-trace-test-secret-not-a-real-one";
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const ADMIN: Uuid = Uuid::from_u128(0xad00_0000_0000_4000_8000_0000_0000_0001);
/// LINH's conversation, where the agent offered every fixture place.
const CONVERSATION: Uuid = Uuid::from_u128(0x3c2d_1e0f_9a8b_4c7d_8e6f_5a4b_3c2d_1e0f);
const EMAIL: &str = "linh.trace@example.com";
const MODEL_NAME: &str = "test-model-1";

const FIXTURE_IDS: [&str; 3] = ["p001", "p091", "p126"];

fn data_file(name: &str) -> String {
    let path = format!("{}/../../data/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[derive(Deserialize)]
struct Matrix {
    place_ids: Vec<String>,
    minutes: Vec<Vec<i64>>,
}

fn places() -> InMemoryPlaceStore {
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

fn trip() -> Value {
    json!({
        "day": "2026-12-05", "start": "09:00", "end": "21:00", "people": 4,
        "budgetPerPersonVnd": 500000, "interests": ["bảo tàng", "cà phê"]
    })
}

fn offer() -> NewMessage {
    let candidates: Vec<Value> = FIXTURE_IDS
        .iter()
        .map(|id| json!({ "placeId": id, "name": id, "score": 80, "reason": "Hợp sở thích." }))
        .collect();
    NewMessage {
        role: Role::Assistant,
        kind: MessageKind::Candidates,
        text: "Đây là các điểm hợp nhất.".into(),
        payload: Some(json!({ "request": trip(), "candidates": candidates, "warnings": [] })),
        context_tokens: None,
    }
}

/// A state with the fixture places, LINH's `CONVERSATION`, `model` and `traces`.
fn state(model: &Arc<Scripted>, traces: Arc<InMemoryTraceStore>) -> AppState {
    let history = InMemoryConversationStore::new(Mode::Working)
        .with_conversation(LINH, CONVERSATION, "Mai đi bảo tàng")
        .with_message(LINH, CONVERSATION, offer());
    AppState::new(Db::disabled())
        .with_places(Arc::new(places()))
        .with_auth(JwtVerifier::new(Some(SECRET)))
        .with_conversations(Arc::new(history))
        .with_model(model.clone())
        .with_model_name(MODEL_NAME)
        .with_traces(traces)
}

/// The token carries an email the way Supabase's does; nothing of it may reach a trace.
fn token(user: Uuid) -> String {
    let exp = chrono::Utc::now().timestamp() + 3600;
    encode(
        &Header::default(),
        &json!({
            "sub": user, "aud": AUDIENCE, "exp": exp, "role": "authenticated", "email": EMAIL
        }),
        &EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
    )
    .unwrap()
}

// ---------- the scripted model ----------

enum Step {
    Answer(Reply),
    /// Never answers, like a gateway that hangs.
    Hang,
}

/// Plays its steps in order; no network, no model.
struct Scripted(Mutex<VecDeque<Step>>);

impl Scripted {
    fn new(steps: Vec<Step>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(steps.into())))
    }
}

impl ChatModel for Scripted {
    fn complete<'a>(
        &'a self,
        _messages: &'a [Message],
        _tools: &'a [Value],
        _choice: ToolChoice,
        _timeout: Duration,
    ) -> ModelFuture<'a> {
        match self.0.lock().unwrap().pop_front() {
            Some(Step::Answer(r)) => Box::pin(std::future::ready(Ok(r))),
            Some(Step::Hang) => Box::pin(std::future::pending()),
            None => panic!("the script ran out"),
        }
    }
}

fn usage(prompt_tokens: u64, completion_tokens: u64) -> Option<Usage> {
    Some(Usage {
        prompt_tokens,
        completion_tokens,
    })
}

fn says(v: Value, tokens: Option<Usage>) -> Step {
    Step::Answer(Reply {
        content: Some(v.to_string()),
        tool_calls: Vec::new(),
        usage: tokens,
    })
}

/// One reply calling each `(name, raw arguments)`.
fn calls(list: &[(&str, &str)], tokens: Option<Usage>) -> Step {
    Step::Answer(Reply {
        content: None,
        tool_calls: list
            .iter()
            .enumerate()
            .map(|(i, (name, arguments))| ToolCall {
                id: format!("call-{i}"),
                name: (*name).into(),
                arguments: (*arguments).into(),
            })
            .collect(),
        usage: tokens,
    })
}

/// A schedule that passes every rule of section 4.5 on 2026-12-05.
fn clean_draft() -> Value {
    json!({ "stops": [
        { "placeId": "p001", "start": "09:00", "end": "10:30", "items": [{ "itemId": "p001-m1", "quantity": 1 }] },
        { "placeId": "p091", "start": "11:00", "end": "11:45", "items": [{ "itemId": "p091-m1", "quantity": 1 }] },
        { "placeId": "p126", "start": "13:00", "end": "14:00", "items": [{ "itemId": "p126-m2", "quantity": 1 }] }
    ]})
}

/// Starts before the trip's 09:00.
fn early_draft() -> Value {
    json!({ "stops": [
        { "placeId": "p001", "start": "08:00", "end": "08:30", "items": [{ "itemId": "p001-m1", "quantity": 1 }] }
    ]})
}

// ---------- requests ----------

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn post(app: &Router, uri: &str, body: Value) -> Value {
    let req = Request::post(uri)
        .header("authorization", format!("Bearer {}", token(LINH)))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let (status, json) = send(app, req).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{json}");
    json
}

async fn get_as(app: &Router, user: Uuid, uri: &str) -> Value {
    let req = Request::get(uri)
        .header("authorization", format!("Bearer {}", token(user)))
        .body(Body::empty())
        .unwrap();
    let (status, json) = send(app, req).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {json}");
    json
}

/// The first agent message of conversation `id` after message `after`, polled 5 ms apart.
async fn reply_after(app: &Router, id: &str, after: i64) -> Value {
    for _ in 0..400 {
        let conversation = get_as(app, LINH, &format!("/agent/conversations/{id}")).await;
        let found = conversation["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["role"] == "assistant" && m["id"].as_i64().is_some_and(|i| i > after))
            .cloned();
        if let Some(m) = found {
            return m;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("conversation {id} got no agent message after {after}");
}

/// The one run `traces` holds once the turn has saved it, polled 5 ms apart.
async fn recorded(traces: &InMemoryTraceStore) -> RunRecord {
    for _ in 0..400 {
        let runs = traces.runs();
        if let Some(run) = runs.first() {
            assert_eq!(runs.len(), 1, "one run per turn");
            return run.clone();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("no run was recorded");
}

/// A schedule turn of all the fixture places: the agent message that ended it.
async fn schedule_turn(app: &Router) -> Value {
    let body = json!({
        "request": trip(), "placeIds": FIXTURE_IDS, "conversationId": CONVERSATION.to_string()
    });
    let accepted = post(app, "/agent/schedule", body).await;
    let id = accepted["conversationId"].as_str().unwrap();
    let after = accepted["messageId"].as_i64().unwrap();
    reply_after(app, id, after).await
}

fn kinds(run: &RunRecord) -> Vec<(String, String)> {
    run.steps
        .iter()
        .map(|s| (s.kind.clone(), s.name.clone()))
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(k, n)| ((*k).to_string(), (*n).to_string()))
        .collect()
}

// ---------- log capture ----------

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Captured {
    fn lines(&self) -> Vec<String> {
        String::from_utf8_lossy(&self.0.lock().unwrap())
            .lines()
            .map(str::to_string)
            .collect()
    }
}

/// Every log line of this test's thread, as the api's `fmt` subscriber writes them. The tests
/// run on tokio's current-thread runtime, so the background turn logs on this thread too.
fn capture_logs() -> (Captured, tracing::subscriber::DefaultGuard) {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .finish();
    (captured, tracing::subscriber::set_default(subscriber))
}

// ---------- section 4.10 ----------

#[tokio::test]
async fn s4_10_schedule_turn_records_model_tool_repair_and_validator_steps() {
    let model = Scripted::new(vec![
        calls(&[("get_menu", r#"{"placeIds":["p001"]}"#)], usage(1000, 50)),
        says(early_draft(), usage(1200, 80)),
        says(clean_draft(), usage(1400, 90)),
    ]);
    let traces = Arc::new(InMemoryTraceStore::default());
    let app = build_app(&config(), state(&model, traces.clone()));
    let reply = schedule_turn(&app).await;
    assert_eq!(reply["kind"], "schedule", "{reply}");
    let run = recorded(&traces).await;

    assert_eq!(
        kinds(&run),
        pairs(&[
            ("tool", "get_menu"),
            ("tool", "get_travel_time"),
            ("tool", "get_weather"),
            ("model", "model call"),
            ("tool", "get_menu"),
            ("model", "model call"),
            ("validator", "validate"),
            ("repair", "repair round 1"),
            ("model", "model call"),
            ("validator", "validate"),
        ])
    );
    let seqs: Vec<u32> = run.steps.iter().map(|s| s.seq).collect();
    assert_eq!(seqs, (0..10).collect::<Vec<u32>>());
    for s in &run.steps[..3] {
        assert_eq!(s.detail, json!({ "seeded": true }), "{s:?}");
        assert!(s.ok);
    }
    assert_eq!(run.steps[4].detail, json!({}), "the model's own call");
    assert!(run.steps[4].ok);
    assert_eq!(
        run.steps[3].detail,
        json!({ "outcome": "tool-calls", "promptTokens": 1000, "completionTokens": 50 })
    );
    let early = &run.steps[6];
    assert!(!early.ok);
    let rules = early.detail["violations"].clone();
    assert!(
        rules
            .as_array()
            .unwrap()
            .contains(&json!("outside-trip-window")),
        "{rules}"
    );
    assert_eq!(run.steps[7].detail, json!({ "rules": rules }));
    assert!(run.steps[9].ok);
    assert_eq!(run.steps[9].detail, json!({ "violations": [] }));
    for pair in run.steps.windows(2) {
        assert!(pair[0].start_ms <= pair[1].start_ms, "{pair:?}");
    }

    assert_eq!(run.turn, Turn::Schedule);
    assert_eq!(run.conversation_id, CONVERSATION);
    assert_eq!(run.user_id, LINH);
    assert_eq!(run.outcome, "complete");
    assert_eq!(run.model.as_deref(), Some(MODEL_NAME));
    assert_eq!(run.message_id, reply["id"].as_i64());
    assert_eq!((run.model_calls, run.repair_rounds), (3, 1));
    assert_eq!((run.prompt_tokens, run.completion_tokens), (3600, 220));
    // The trace and the message tell the same counts (CLAUDE.md: never two tool logs).
    assert_eq!(run.tool_calls, 4);
    assert_eq!(Some(run.tool_calls), reply["payload"]["toolCalls"].as_u64());
    assert_eq!(
        Some(run.repair_rounds),
        reply["payload"]["repairRounds"].as_u64()
    );
}

#[tokio::test]
async fn s4_10_a_call_with_bad_arguments_is_structure_not_ok() {
    let model = Scripted::new(vec![
        calls(
            &[
                // Outside 1–30: refused by the argument check of section 4.4.
                ("search_places", r#"{"limit":999}"#),
                // Not a JSON object.
                ("get_menu", "[1]"),
                // Right structure, but no such place: the tool's `{"error"}` is still `ok`.
                ("get_menu", r#"{"placeId":"p999"}"#),
            ],
            None,
        ),
        says(
            json!({ "kind": "question", "text": "Bạn đi mấy người?" }),
            None,
        ),
    ]);
    let traces = Arc::new(InMemoryTraceStore::default());
    let app = build_app(&config(), state(&model, traces.clone()));
    let accepted = post(
        &app,
        "/agent/suggest",
        json!({ "messages": [{ "role": "user", "text": "Mai đi bảo tàng" }] }),
    )
    .await;
    let id = accepted["conversationId"].as_str().unwrap();
    let reply = reply_after(&app, id, accepted["messageId"].as_i64().unwrap()).await;
    assert_eq!(reply["kind"], "question", "{reply}");
    let run = recorded(&traces).await;

    assert_eq!(run.turn, Turn::Suggest);
    assert_eq!(run.outcome, "question");
    let tools: Vec<_> = run.steps.iter().filter(|s| s.kind == "tool").collect();
    assert_eq!(tools.len(), 3, "{:?}", run.steps);
    assert_eq!(tools[0].name, "search_places");
    assert!(!tools[0].ok);
    assert!(
        tools[0].detail["error"]
            .as_str()
            .is_some_and(|e| !e.is_empty())
    );
    assert_eq!(tools[1].name, "get_menu");
    assert!(!tools[1].ok);
    assert!(tools[1].detail["error"].is_string());
    assert!(tools[2].ok, "{:?}", tools[2]);
    assert_eq!(tools[2].detail, json!({}));
    assert_eq!(run.tool_calls, 3);
    assert_eq!(Some(run.tool_calls), reply["payload"]["toolCalls"].as_u64());
}

#[tokio::test]
async fn s4_10_a_schedule_tool_with_bad_arguments_is_structure_not_ok() {
    let model = Scripted::new(vec![
        calls(
            &[
                // A JSON object, but `placeId` is not a string.
                ("get_menu", r#"{"placeId":5}"#),
                // A place that is not among the chosen ones.
                ("get_menu", r#"{"placeId":"p002"}"#),
                // Right arguments; the turn has no forecast, so the tool answers `{"error"}`
                // about the data, which is still a correct structure.
                ("get_weather", r#"{"day":"2026-12-05"}"#),
            ],
            None,
        ),
        says(clean_draft(), None),
    ]);
    let traces = Arc::new(InMemoryTraceStore::default());
    let app = build_app(&config(), state(&model, traces.clone()));
    let reply = schedule_turn(&app).await;
    assert_eq!(reply["kind"], "schedule", "{reply}");
    let run = recorded(&traces).await;

    let own: Vec<_> = run
        .steps
        .iter()
        .filter(|s| s.kind == "tool" && s.detail.get("seeded").is_none())
        .collect();
    assert_eq!(own.len(), 3, "{:?}", run.steps);
    assert!(!own[0].ok, "{:?}", own[0]);
    assert!(own[0].detail["error"].is_string());
    assert!(!own[1].ok, "{:?}", own[1]);
    assert!(own[2].ok, "{:?}", own[2]);
    assert_eq!(own[2].detail, json!({}));
}

#[tokio::test]
async fn s4_10_a_turn_past_the_timeout_still_saves_its_steps_with_outcome_timeout() {
    let (logs, _guard) = capture_logs();
    let model = Scripted::new(vec![Step::Hang]);
    let traces = Arc::new(InMemoryTraceStore::default());
    let app = build_app(
        &config(),
        state(&model, traces.clone()).with_agent_turn_timeout(Duration::from_millis(50)),
    );
    let reply = schedule_turn(&app).await;
    assert_eq!(reply["kind"], "error", "{reply}");
    let run = recorded(&traces).await;

    assert_eq!(run.outcome, "timeout");
    assert_eq!(
        kinds(&run),
        pairs(&[
            ("tool", "get_menu"),
            ("tool", "get_travel_time"),
            ("tool", "get_weather"),
        ]),
        "the seeded calls ran; the model call never answered"
    );
    assert_eq!(run.model_calls, 0);
    assert_eq!(run.message_id, reply["id"].as_i64());

    let run_id = format!("run_id={}", run.run_id);
    let last = logs
        .lines()
        .into_iter()
        .filter(|l| l.contains("agent run"))
        .collect::<Vec<_>>();
    assert_eq!(last.len(), 1, "{last:?}");
    assert!(last[0].contains(&run_id), "{}", last[0]);
    assert!(last[0].contains("outcome=\"timeout\""), "{}", last[0]);
}

#[tokio::test]
async fn s4_10_every_log_line_of_the_turn_carries_its_run_id() {
    let (logs, _guard) = capture_logs();
    let model = Scripted::new(vec![says(clean_draft(), None)]);
    let traces = Arc::new(InMemoryTraceStore::default());
    let app = build_app(&config(), state(&model, traces.clone()));
    schedule_turn(&app).await;
    let run = recorded(&traces).await;

    let run_id = format!("run_id={}", run.run_id);
    let lines = logs.lines();
    let turn_lines: Vec<&String> = lines
        .iter()
        .filter(|l| l.contains("model call") || l.contains("agent run"))
        .collect();
    assert_eq!(turn_lines.len(), 2, "{lines:#?}");
    for line in turn_lines {
        assert!(line.contains(&run_id), "{line}");
        assert!(
            line.contains(&format!("conversation_id={CONVERSATION}")),
            "{line}"
        );
        assert!(line.contains("turn=\"schedule\""), "{line}");
        assert!(!line.contains(EMAIL), "{line}");
    }
}

#[tokio::test]
async fn s4_10_a_failing_trace_store_does_not_lose_the_message() {
    let model = Scripted::new(vec![says(clean_draft(), None)]);
    let traces = Arc::new(InMemoryTraceStore::failing_writes());
    let app = build_app(&config(), state(&model, traces.clone()));
    let reply = schedule_turn(&app).await;
    assert_eq!(reply["kind"], "schedule", "{reply}");
    assert_eq!(reply["payload"]["complete"], true, "{reply}");
    assert!(traces.runs().is_empty());
}

#[tokio::test]
async fn s4_10_trace_and_admin_json_carry_no_email() {
    let model = Scripted::new(vec![says(early_draft(), None), says(clean_draft(), None)]);
    let traces = Arc::new(InMemoryTraceStore::default().with_conversation(
        LINH,
        CONVERSATION,
        "Mai đi bảo tàng",
        Some("Linh"),
    ));
    let posts = InMemoryPostStore::default();
    posts.insert_profile(ADMIN, "Quản trị", false);
    posts.set_admin(ADMIN, true);
    let posts = Arc::new(posts);
    let companions = Arc::new(InMemoryCompanionStore::default());
    let admin = Arc::new(InMemoryAdminStore::new(posts.clone(), companions.clone()));
    let app = build_app(
        &config(),
        state(&model, traces.clone())
            .with_posts(posts)
            .with_companions(companions)
            .with_admin(admin),
    );
    schedule_turn(&app).await;
    recorded(&traces).await;

    let list = get_as(&app, ADMIN, "/admin/agent-conversations").await;
    let detail = get_as(
        &app,
        ADMIN,
        &format!("/admin/agent-conversations/{CONVERSATION}"),
    )
    .await;
    for body in [&list, &detail] {
        assert!(!body.to_string().contains(EMAIL), "{body}");
    }
    let runs = detail["runs"].to_string();
    assert!(runs.contains("repair round 1"), "{runs}");
    // Only ids, names of tools, times, tokens and rule codes: no place name, no user text.
    for text in ["Mai đi", "Bảo tàng", "Chợ", "@"] {
        assert!(!runs.contains(text), "{text} in {runs}");
    }
}
