//! What docs/contract/agent.md section 4.10 added to each run: its log lines (`logs`), its plan
//! (`planSeq`) and the limit that stopped it (`limitHit`), through the router with a scripted
//! model. Places come from the real data set in an `InMemoryPlaceStore`, the history is an
//! `InMemoryConversationStore`, runs go to an `InMemoryTraceStore`, log lines are captured by the
//! api's own `RunLogLayer`: no network, no database, no LLM.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use atp_api::{
    AppState,
    agent::{
        conversations::{InMemoryConversationStore, MessageKind, Mode, NewMessage, Role},
        llm::{ChatModel, Message, ModelFuture, Reply, ToolCall, ToolChoice, Usage},
        model::{MenuItem, Place, TravelTime},
        store::InMemoryPlaceStore,
        trace::TracedRun,
        trace_store::InMemoryTraceStore,
    },
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::Config,
    db::Db,
    logging::{RunLogLayer, RunLogs},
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
use tracing_subscriber::layer::SubscriberExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "agent-run-logs-test-secret-not-a-real-one";
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
/// LINH's conversation, where the agent offered every fixture place.
const CONVERSATION: Uuid = Uuid::from_u128(0x3c2d_1e0f_9a8b_4c7d_8e6f_5a4b_3c2d_1e0f);
const EMAIL: &str = "linh.logs@example.com";
const TYPED: &str = "Mai đi bảo tàng";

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

fn token() -> String {
    let exp = chrono::Utc::now().timestamp() + 3600;
    encode(
        &Header::default(),
        &json!({
            "sub": LINH, "aud": AUDIENCE, "exp": exp, "role": "authenticated", "email": EMAIL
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

fn says(v: Value, prompt_tokens: u64) -> Step {
    Step::Answer(Reply {
        content: Some(v.to_string()),
        tool_calls: Vec::new(),
        usage: Some(Usage {
            prompt_tokens,
            completion_tokens: 1,
        }),
    })
}

fn question() -> Value {
    json!({ "kind": "question", "text": "Bạn đi mấy người?" })
}

/// One reply calling `name` with `arguments`, `times` times.
fn calls(name: &str, arguments: &str, times: usize) -> Step {
    Step::Answer(Reply {
        content: None,
        tool_calls: (0..times)
            .map(|i| ToolCall {
                id: format!("call-{i}"),
                name: name.into(),
                arguments: arguments.into(),
            })
            .collect(),
        usage: None,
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

struct World {
    app: Router,
    traces: Arc<InMemoryTraceStore>,
    run_logs: RunLogs,
}

fn world(model: &Arc<Scripted>, deadline: Option<Duration>) -> World {
    let traces = Arc::new(InMemoryTraceStore::default());
    let run_logs = RunLogs::default();
    let history = InMemoryConversationStore::new(Mode::Working)
        .with_conversation(LINH, CONVERSATION, TYPED)
        .with_message(LINH, CONVERSATION, offer());
    let mut state = AppState::new(Db::disabled())
        .with_places(Arc::new(places()))
        .with_auth(JwtVerifier::new(Some(SECRET)))
        .with_conversations(Arc::new(history))
        .with_model(model.clone())
        .with_traces(traces.clone())
        .with_run_logs(run_logs.clone());
    if let Some(d) = deadline {
        state = state.with_agent_deadline(d);
    }
    World {
        app: build_app(&config(), state),
        traces,
        run_logs,
    }
}

/// A `RunLogLayer` filling `logs`, on this test's thread (tokio's current-thread runtime runs the
/// background turns here too). Every test installs one before its first request: `tracing`
/// caches whether a log line is wanted when the line is first reached, and a test thread without
/// a subscriber could cache "never" for a line another test captures.
fn capture(logs: &RunLogs) -> tracing::subscriber::DefaultGuard {
    let subscriber = tracing_subscriber::registry().with(RunLogLayer::new(logs.clone()));
    tracing::subscriber::set_default(subscriber)
}

// ---------- requests ----------

async fn post(world: &World, uri: &str, body: Value) {
    let req = Request::post(uri)
        .header("authorization", format!("Bearer {}", token()))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = world.app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(
        status,
        StatusCode::ACCEPTED,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
}

async fn suggest(world: &World, conversation: Option<Uuid>) {
    let mut body = json!({ "messages": [{ "role": "user", "text": TYPED }] });
    if let Some(id) = conversation {
        body["conversationId"] = json!(id.to_string());
    }
    post(world, "/agent/suggest", body).await;
}

async fn schedule(world: &World) {
    let body = json!({
        "request": trip(), "placeIds": FIXTURE_IDS, "conversationId": CONVERSATION.to_string()
    });
    post(world, "/agent/schedule", body).await;
}

/// The runs once `count` are recorded, polled 5 ms apart.
async fn runs(world: &World, count: usize) -> Vec<TracedRun> {
    for _ in 0..400 {
        let runs = world.traces.traced_runs();
        if runs.len() >= count {
            assert_eq!(runs.len(), count, "one run per turn");
            return runs;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("{count} runs were not recorded");
}

fn messages(run: &TracedRun) -> Vec<&str> {
    run.logs.iter().map(|l| l.message.as_str()).collect()
}

// ---------- section 4.10 `logs` ----------

#[tokio::test]
async fn s4_10_each_run_keeps_its_own_log_lines() {
    let model = Scripted::new(vec![says(question(), 111), says(question(), 222)]);
    let world = world(&model, None);
    let _guard = capture(&world.run_logs);
    // Two turns at once, in two new conversations: their lines interleave on this thread.
    suggest(&world, None).await;
    suggest(&world, None).await;
    let runs = runs(&world, 2).await;

    for run in &runs {
        let names = messages(run);
        assert_eq!(
            names.iter().filter(|m| **m == "model call").count(),
            1,
            "{names:?}"
        );
        assert_eq!(
            names.iter().filter(|m| **m == "agent run").count(),
            1,
            "{names:?}"
        );
        // The model call line of this run is the one with this run's tokens.
        let call = run.logs.iter().find(|l| l.message == "model call").unwrap();
        assert_eq!(
            call.fields["prompt_tokens"].as_u64(),
            Some(run.record.prompt_tokens),
            "{:?}",
            run.logs
        );
        let last = run.logs.iter().find(|l| l.message == "agent run").unwrap();
        assert_eq!(last.fields["outcome"], "question");
        assert_eq!(last.fields["endpoint"], "suggest");
        for line in &run.logs {
            assert!(line.time.ends_with('Z'), "{line:?}");
            assert!(
                ["TRACE", "DEBUG", "INFO", "WARN", "ERROR"].contains(&line.level.as_str()),
                "{line:?}"
            );
            assert!(line.target.starts_with("atp_api"), "{line:?}");
        }
        let text = serde_json::to_string(&run.logs).unwrap();
        for secret in [EMAIL, TYPED, &LINH.to_string()] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
    let tokens: Vec<u64> = runs.iter().map(|r| r.record.prompt_tokens).collect();
    assert!(tokens.contains(&111) && tokens.contains(&222), "{tokens:?}");
    assert!(
        world.run_logs.take(runs[0].record.run_id).is_empty(),
        "a saved run's buffer is gone"
    );
}

#[tokio::test]
async fn s4_10_a_run_keeps_only_the_lines_of_its_own_buffer() {
    let model = Scripted::new(vec![says(question(), 1)]);
    let world = world(&model, None);
    // A layer filling another buffer than the state's: the run's buffer stays empty.
    let _guard = capture(&RunLogs::default());
    suggest(&world, None).await;
    let runs = runs(&world, 1).await;
    assert!(runs[0].logs.is_empty());
}

// ---------- section 4.10 `planSeq` ----------

#[tokio::test]
async fn s4_10_plan_seq_is_0_then_1_after_a_schedule() {
    let model = Scripted::new(vec![says(clean_draft(), 1), says(question(), 1)]);
    let world = world(&model, None);
    let _guard = capture(&world.run_logs);
    schedule(&world).await;
    let first = runs(&world, 1).await;
    assert_eq!(first[0].plan_seq, Some(0));
    assert_eq!(first[0].record.outcome, "complete");
    assert_eq!(first[0].limit_hit, None);

    // The schedule ended plan 0: the next suggest turn starts plan 1.
    suggest(&world, Some(CONVERSATION)).await;
    let both = runs(&world, 2).await;
    assert_eq!(both[1].plan_seq, Some(1));
    assert_eq!(both[1].record.outcome, "question");
}

#[tokio::test]
async fn s4_10_a_new_conversation_is_plan_0() {
    let model = Scripted::new(vec![says(question(), 1)]);
    let world = world(&model, None);
    let _guard = capture(&world.run_logs);
    suggest(&world, None).await;
    assert_eq!(runs(&world, 1).await[0].plan_seq, Some(0));
}

// ---------- section 4.10 `limitHit` ----------

#[tokio::test]
async fn s4_10_limit_hit_is_tool_calls_when_a_call_is_refused() {
    // Eight calls in one reply: the suggest share runs 7 and refuses the eighth.
    let model = Scripted::new(vec![
        calls("get_menu", r#"{"placeId":"p001"}"#, 8),
        says(question(), 1),
    ]);
    let world = world(&model, None);
    let _guard = capture(&world.run_logs);
    suggest(&world, None).await;
    let run = runs(&world, 1).await.remove(0);
    assert_eq!(run.limit_hit.as_deref(), Some("tool-calls"));
    assert!(
        run.record
            .steps
            .iter()
            .any(|s| s.detail.get("refused").is_some()),
        "{:?}",
        run.record.steps
    );
}

#[tokio::test]
async fn s4_10_limit_hit_is_deadline_on_the_deadline() {
    // The model never answers: the plan's time runs out first, then the server builds the
    // schedule; the first limit is the one recorded.
    let model = Scripted::new(vec![Step::Hang]);
    let world = world(&model, Some(Duration::from_millis(300)));
    let _guard = capture(&world.run_logs);
    schedule(&world).await;
    let run = runs(&world, 1).await.remove(0);
    assert_eq!(run.limit_hit.as_deref(), Some("deadline"));
    assert!(
        ["complete", "draft"].contains(&run.record.outcome.as_str()),
        "{:?}",
        run.record
    );
}

#[tokio::test]
async fn s4_10_a_run_without_a_limit_has_none() {
    let model = Scripted::new(vec![says(question(), 1)]);
    let world = world(&model, None);
    let _guard = capture(&world.run_logs);
    suggest(&world, None).await;
    assert_eq!(runs(&world, 1).await[0].limit_hit, None);
}
