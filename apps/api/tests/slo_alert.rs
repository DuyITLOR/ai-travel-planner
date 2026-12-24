//! The SLO and its alert, docs/contract/agent.md section 4.11, through the router: real
//! `/agent/suggest` turns with a scripted model, runs and alerts in an `InMemoryTraceStore`
//! (seeded with earlier runs to shape the window), the webhook replaced by a `Notifier` that
//! records each body. No network, no socket, no database, no LLM.

use std::{
    collections::VecDeque,
    io::Write,
    sync::{Arc, Mutex},
    time::Duration,
};

use atp_api::{
    AppState,
    agent::{
        conversations::{InMemoryConversationStore, Mode},
        llm::{ChatModel, Message, ModelFuture, Reply, ToolChoice},
        trace::{RunRecord, TracedRun, Turn},
        trace_store::{AlertRecord, InMemoryTraceStore, TraceStore},
    },
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::Config,
    db::Db,
    logging::{JsonLayer, RunLogLayer, RunLogs},
    observe::{self, Notifier, NotifyFuture, Slo},
};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use chrono::{TimeDelta, Utc};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use tracing_subscriber::layer::SubscriberExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "slo-alert-test-secret-not-a-real-one";
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const EMAIL: &str = "linh.slo@example.com";
const TYPED: &str = "Mai đi bảo tàng với Linh";

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

fn token() -> String {
    let exp = Utc::now().timestamp() + 3600;
    encode(
        &Header::default(),
        &json!({
            "sub": LINH, "aud": AUDIENCE, "exp": exp, "role": "authenticated", "email": EMAIL
        }),
        &EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
    )
    .unwrap()
}

/// Answers every call with a question at once; no network, no model.
struct Asks;

impl ChatModel for Asks {
    fn complete<'a>(
        &'a self,
        _messages: &'a [Message],
        _tools: &'a [Value],
        _choice: ToolChoice,
        _timeout: Duration,
    ) -> ModelFuture<'a> {
        Box::pin(std::future::ready(Ok(Reply {
            content: Some(json!({ "kind": "question", "text": "Bạn đi mấy người?" }).to_string()),
            tool_calls: Vec::new(),
            usage: None,
        })))
    }
}

/// Records each webhook body and answers `taken`.
struct Recorder {
    bodies: Mutex<VecDeque<String>>,
    taken: bool,
}

impl Recorder {
    fn new(taken: bool) -> Arc<Self> {
        Arc::new(Self {
            bodies: Mutex::default(),
            taken,
        })
    }

    fn bodies(&self) -> Vec<String> {
        self.bodies.lock().unwrap().iter().cloned().collect()
    }
}

impl Notifier for Recorder {
    fn notify(&self, body: String) -> NotifyFuture<'_> {
        self.bodies.lock().unwrap().push_back(body);
        let taken = self.taken;
        Box::pin(async move { taken })
    }
}

/// A run of an earlier turn, `minutes_ago` before now, that took `elapsed_ms`.
fn earlier(minutes_ago: i64, elapsed_ms: u64) -> TracedRun {
    TracedRun::from(RunRecord {
        run_id: Uuid::new_v4(),
        conversation_id: Uuid::new_v4(),
        user_id: LINH,
        turn: Turn::Suggest,
        message_id: None,
        started_at: Utc::now() - TimeDelta::minutes(minutes_ago),
        elapsed_ms,
        outcome: "question".into(),
        model: None,
        tool_calls: 0,
        model_calls: 1,
        repair_rounds: 0,
        prompt_tokens: 0,
        completion_tokens: 0,
        steps: Vec::new(),
    })
}

struct World {
    app: Router,
    traces: Arc<InMemoryTraceStore>,
    run_logs: RunLogs,
}

fn world(traces: InMemoryTraceStore, notifier: Option<Arc<Recorder>>) -> World {
    let traces = Arc::new(traces);
    let run_logs = RunLogs::default();
    let mut state = AppState::new(Db::disabled())
        .with_auth(JwtVerifier::new(Some(SECRET)))
        .with_conversations(Arc::new(InMemoryConversationStore::new(Mode::Working)))
        .with_model(Arc::new(Asks))
        .with_traces(traces.clone())
        .with_run_logs(run_logs.clone());
    if let Some(n) = notifier {
        state = state.with_notifier(n);
    }
    World {
        app: build_app(&config(), state),
        traces,
        run_logs,
    }
}

/// `count` runs `minutes_ago` back, each `elapsed_ms` long.
fn with_runs(mut store: InMemoryTraceStore, count: usize, elapsed_ms: u64) -> InMemoryTraceStore {
    for i in 0..count {
        let minutes_ago = i64::try_from(i % 50).unwrap() + 1;
        store = store.with_traced_run(earlier(minutes_ago, elapsed_ms));
    }
    store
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
    fn lines(&self) -> Vec<Value> {
        String::from_utf8_lossy(&self.0.lock().unwrap())
            .lines()
            .map(|l| serde_json::from_str(l).expect("one JSON object per line"))
            .collect()
    }
}

/// The api's JSON lines and the run logs of `world`, on this test's thread (tokio's
/// current-thread runtime runs the background turn here too). Every test installs it before its
/// first request: `tracing` caches whether a log line is wanted when the line is first reached,
/// and a test thread without a subscriber could cache "never" for a line another test reads.
fn capture(world: &World) -> (Captured, tracing::subscriber::DefaultGuard) {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::registry()
        .with(RunLogLayer::new(world.run_logs.clone()))
        .with(JsonLayer::new(move || writer.clone()));
    (captured, tracing::subscriber::set_default(subscriber))
}

// ---------- turns ----------

/// One suggest turn in a new conversation, until its run is recorded; its run id.
async fn turn(world: &World) -> Uuid {
    let before = world.traces.runs().len();
    let req = Request::post("/agent/suggest")
        .header("authorization", format!("Bearer {}", token()))
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "messages": [{ "role": "user", "text": TYPED }] }).to_string(),
        ))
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
    for _ in 0..400 {
        let runs = world.traces.runs();
        if runs.len() > before {
            return runs.last().unwrap().run_id;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the turn recorded no run");
}

/// Lets the spawned SLO check and webhook task run.
async fn settle() {
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn alerts_until(traces: &InMemoryTraceStore, count: usize) -> Vec<AlertRecord> {
    for _ in 0..400 {
        let alerts = traces.alert_rows();
        if alerts.len() >= count {
            return alerts;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    traces.alert_rows()
}

fn fired_lines(lines: &[Value]) -> Vec<&Value> {
    lines
        .iter()
        .filter(|l| l["message"] == "slo alert fired")
        .collect()
}

// ---------- section 4.11 ----------

#[tokio::test]
async fn s4_11_fast_turns_fire_no_alert() {
    let notifier = Recorder::new(true);
    let world = world(InMemoryTraceStore::default(), Some(notifier.clone()));
    let (logs, _guard) = capture(&world);
    for _ in 0..5 {
        turn(&world).await;
    }
    settle().await;
    assert!(world.traces.alert_rows().is_empty());
    assert!(notifier.bodies().is_empty());
    assert!(fired_lines(&logs.lines()).is_empty());
}

#[tokio::test]
async fn s4_11_a_breach_fires_one_alert_then_resolves_once_the_slo_holds() {
    // Two of five turns over 60 s once this test's turn is recorded: 60% < 90%.
    let store = with_runs(InMemoryTraceStore::default(), 2, 61_000);
    let store = with_runs(store, 2, 1_000);
    let notifier = Recorder::new(true);
    let world = world(store, Some(notifier.clone()));
    let (logs, _guard) = capture(&world);

    let tripping = turn(&world).await;
    let alerts = alerts_until(&world.traces, 1).await;
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    let alert = &alerts[0];
    assert_eq!(alert.rule, "turn-latency");
    assert_eq!(alert.run_id, tripping);
    assert_eq!(alert.turns_in_window, 5);
    assert_eq!(alert.value_percent, 60.0);
    assert_eq!(
        (
            alert.target_percent,
            alert.turn_seconds,
            alert.window_minutes
        ),
        (90, 60, 60)
    );
    assert_eq!(alert.resolved_at, None);

    // One WARN line with the alert id, in the turn's span, after the run's logs were taken.
    settle().await;
    let lines = logs.lines();
    let fired = fired_lines(&lines);
    assert_eq!(fired.len(), 1, "{lines:#?}");
    assert_eq!(fired[0]["level"], "WARN");
    assert_eq!(fired[0]["service"], "atp-api");
    assert_eq!(fired[0]["fields"]["alert_id"], alert.id.to_string());
    assert_eq!(fired[0]["run_id"], tripping.to_string());
    let run = world
        .traces
        .traced_runs()
        .into_iter()
        .find(|r| r.record.run_id == tripping)
        .unwrap();
    assert!(
        run.logs.iter().all(|l| l.message != "slo alert fired"),
        "lines after the save stay on stdout: {:?}",
        run.logs
    );

    // The webhook got one body: numbers, rule, run id and time; no email, name or typed text.
    let bodies = notifier.bodies();
    assert_eq!(bodies.len(), 1);
    let body: Value = serde_json::from_str(&bodies[0]).unwrap();
    assert_eq!(keys(&body), ["content"]);
    let content = body["content"].as_str().unwrap();
    assert!(content.contains(&tripping.to_string()), "{content}");
    assert!(content.contains("turn-latency"), "{content}");
    assert!(content.contains("60%"), "{content}");
    for secret in [EMAIL, "Linh", TYPED, &LINH.to_string()] {
        assert!(!content.contains(secret), "{secret} in {content}");
    }
    assert!(world.traces.alert_rows()[0].notified, "the webhook took it");

    // A further slow turn while the alert is open fires nothing new.
    let store_now = world.traces.clone();
    store_now.record(earlier(1, 75_000)).await.unwrap();
    turn(&world).await;
    settle().await;
    assert_eq!(world.traces.alert_rows().len(), 1);
    assert_eq!(notifier.bodies().len(), 1);
    assert_eq!(fired_lines(&logs.lines()).len(), 1);

    // Enough fast turns put the window back within the SLO: the open alert is resolved.
    for _ in 0..40 {
        store_now.record(earlier(2, 500)).await.unwrap();
    }
    turn(&world).await;
    settle().await;
    let alerts = world.traces.alert_rows();
    assert_eq!(alerts.len(), 1);
    assert!(alerts[0].resolved_at.is_some(), "{alerts:?}");
    assert!(
        logs.lines()
            .iter()
            .any(|l| l["message"] == "slo alert resolved")
    );
}

fn keys(v: &Value) -> Vec<String> {
    let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
    k.sort_unstable();
    k
}

#[tokio::test]
async fn s4_11_a_failing_webhook_does_not_fail_the_turn() {
    let store = with_runs(InMemoryTraceStore::default(), 4, 61_000);
    let notifier = Recorder::new(false);
    let world = world(store, Some(notifier.clone()));
    let (_logs, _guard) = capture(&world);
    let tripping = turn(&world).await;
    let alerts = alerts_until(&world.traces, 1).await;
    settle().await;
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].run_id, tripping);
    assert_eq!(notifier.bodies().len(), 1);
    assert!(!world.traces.alert_rows()[0].notified);
    // The turn ended as usual: its run carries the reply's outcome.
    let run = world.traces.runs().into_iter().last().unwrap();
    assert_eq!(run.outcome, "question");
}

#[tokio::test]
async fn s4_11_without_a_webhook_the_alert_is_still_recorded() {
    let store = with_runs(InMemoryTraceStore::default(), 4, 61_000);
    let world = world(store, None);
    let (_logs, _guard) = capture(&world);
    turn(&world).await;
    let alerts = alerts_until(&world.traces, 1).await;
    assert_eq!(alerts.len(), 1);
    assert!(!alerts[0].notified);
}

#[tokio::test]
async fn s4_11_two_runs_checked_together_store_one_alert() {
    let store = Arc::new(with_runs(InMemoryTraceStore::default(), 5, 61_000));
    let world = world(InMemoryTraceStore::default(), None);
    let (_logs, _guard) = capture(&world);
    let traces: Arc<dyn TraceStore> = store.clone();
    let now = Utc::now();
    tokio::join!(
        observe::check_slo(
            traces.clone(),
            None,
            Slo::default(),
            now,
            Uuid::from_u128(1)
        ),
        observe::check_slo(
            traces.clone(),
            None,
            Slo::default(),
            now,
            Uuid::from_u128(2)
        ),
    );
    assert_eq!(store.alert_rows().len(), 1);
}
