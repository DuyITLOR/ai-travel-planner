//! Contract tests for planning sessions, following docs/contract/itineraries.md (4.8
//! `POST /plan-sessions`, 3.2 "Phiên lập lịch", 4.1, 4.2). Section numbers in the test names
//! point at that file. Sessions, itineraries and place data live in memory, the clock is set by
//! the test and tokens are checked against a fixed secret: no network.

use std::{
    collections::HashMap,
    io::Write,
    sync::{Arc, Mutex, OnceLock},
};

use atp_api::{
    AppState,
    agent::{
        model::{MenuItem, Place, TravelTime},
        store::InMemoryPlaceStore,
    },
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::Config,
    db::Db,
    itineraries::store::InMemoryItineraryStore,
    logging::JsonLayer,
    problem::{ProblemType, TYPE_BASE},
    sessions::{Mode, store::InMemorySessionStore},
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode},
};
use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use tracing_subscriber::layer::SubscriberExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "plan-sessions-test-secret-not-a-real-one";
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const MINH: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666);

fn place(id: &str) -> Place {
    let hours: HashMap<String, Vec<Vec<String>>> =
        ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
            .into_iter()
            .map(|d| (d.to_string(), vec![vec!["08:00".into(), "22:00".into()]]))
            .collect();
    Place {
        id: id.into(),
        name: id.into(),
        category: "cafe".into(),
        district: "Quận 1".into(),
        indoor_outdoor: "indoor".into(),
        ticket_price_vnd: None,
        price_level: 1,
        typical_duration_min: 60,
        opening_hours: hours,
        interests: vec![],
    }
}

fn places() -> InMemoryPlaceStore {
    InMemoryPlaceStore {
        places: vec![place("p001")],
        menu: vec![MenuItem {
            item_id: "p001-a".into(),
            place_id: "p001".into(),
            name: "Cà phê".into(),
            kind: "drink".into(),
            price_vnd: 30_000,
        }],
        travel: vec![TravelTime {
            from_place_id: "p001".into(),
            to_place_id: "p001".into(),
            minutes: 0,
        }],
        unavailable: false,
    }
}

/// One stop from `start` to `end`; 08:00–21:00 is inside the trip and the opening hours.
fn body(start: &str, end: &str) -> Value {
    json!({
        "title": "Cà phê",
        "request": { "day": "2026-12-12", "start": "08:00", "end": "21:00", "people": 1,
                     "budgetPerPersonVnd": 500000, "interests": [] },
        "stops": [
            { "placeId": "p001", "start": start, "end": end,
              "items": [{ "itemId": "p001-a", "quantity": 1 }] },
        ],
    })
}

fn good() -> Value {
    body("09:00", "10:00")
}

/// Starts before the trip and before the place opens.
fn broken() -> Value {
    body("06:00", "07:00")
}

fn with_session(mut body: Value, id: &str, edits: i64) -> Value {
    body["session"] = json!({ "id": id, "edits": edits });
    body
}

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 23, 9, 0, 0)
        .single()
        .unwrap()
}

struct World {
    app: Router,
    sessions: Arc<InMemorySessionStore>,
    now: Arc<Mutex<DateTime<Utc>>>,
    /// The api's JSON lines on this test's thread. Every test installs it before its first
    /// request: `tracing` caches whether a line is wanted where it is first reached, and a test
    /// thread without a subscriber could cache "never" for a line another test reads.
    logs: Captured,
    _guard: tracing::subscriber::DefaultGuard,
}

impl World {
    fn advance(&self, by: TimeDelta) {
        let mut now = self.now.lock().unwrap();
        *now += by;
    }
}

fn world() -> World {
    let (logs, guard) = capture();
    let itineraries = Arc::new(InMemoryItineraryStore::default());
    for user in [LINH, MINH] {
        itineraries.insert_account(user);
    }
    let sessions = Arc::new(InMemorySessionStore::default());
    let now = Arc::new(Mutex::new(t0()));
    let clock_now = now.clone();
    let state = AppState::new(Db::disabled())
        .with_itineraries(itineraries)
        .with_sessions(sessions.clone())
        .with_places(Arc::new(places()))
        .with_clock(Arc::new(move || *clock_now.lock().unwrap()))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    let config = Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    };
    World {
        app: build_app(&config, state),
        sessions,
        now,
        logs,
        _guard: guard,
    }
}

fn token(user: Uuid) -> String {
    let exp = Utc::now().timestamp() + 3600;
    encode(
        &Header::default(),
        &json!({ "sub": user, "aud": AUDIENCE, "exp": exp, "role": "authenticated" }),
        &EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
    )
    .unwrap()
}

struct Res {
    status: StatusCode,
    headers: HeaderMap,
    json: Value,
}

async fn send_keyed(
    app: &Router,
    method: Method,
    path: &str,
    user: Option<Uuid>,
    body: Option<Value>,
    key: Option<&str>,
) -> Res {
    let mut b = Request::builder().method(method).uri(path);
    if let Some(user) = user {
        b = b.header("authorization", format!("Bearer {}", token(user)));
    }
    if let Some(key) = key {
        b = b.header("idempotency-key", key);
    }
    let body = match body {
        Some(v) => {
            b = b.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let res = app.clone().oneshot(b.body(body).unwrap()).await.unwrap();
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Res {
        status: parts.status,
        headers: parts.headers,
        json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

async fn send(app: &Router, method: Method, path: &str, user: Uuid, body: Option<Value>) -> Res {
    send_keyed(app, method, path, Some(user), body, None).await
}

/// `POST /plan-sessions` as `user`; the session id.
async fn open(w: &World, user: Uuid, mode: Value) -> String {
    let res = send(
        &w.app,
        Method::POST,
        "/plan-sessions",
        user,
        Some(json!({ "mode": mode })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    res.json["id"].as_str().unwrap().to_string()
}

fn stored(w: &World, id: &str) -> atp_api::sessions::Session {
    w.sessions
        .get(Uuid::parse_str(id).unwrap())
        .expect("a stored session")
}

/// Status and title of `slug` from the contract's table of section 2, not from the code.
fn contract_row(slug: &str) -> (u16, String) {
    static TABLE: OnceLock<Vec<(String, u16, String)>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/contract/itineraries.md"
        );
        let doc = std::fs::read_to_string(path).expect("the contract file");
        doc.lines()
            .filter_map(|line| {
                let cells: Vec<&str> = line.split('|').map(str::trim).collect();
                let slug = cells.get(1)?.strip_prefix('`')?.strip_suffix('`')?;
                let status: u16 = cells.get(2)?.parse().ok()?;
                Some((slug.to_string(), status, cells.get(3)?.to_string()))
            })
            .collect()
    });
    table
        .iter()
        .find(|(s, _, _)| s == slug)
        .map(|(_, status, title)| (*status, title.clone()))
        .unwrap_or_else(|| panic!("`{slug}` is not in the contract's problem table"))
}

fn assert_problem(res: &Res, kind: ProblemType) {
    let slug = kind.slug();
    let (status, title) = contract_row(slug);
    assert_eq!(res.status.as_u16(), status, "{slug}: {}", res.json);
    assert_eq!(res.json["type"], format!("{TYPE_BASE}{slug}"));
    assert_eq!(res.json["title"], title.as_str());
}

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
    fn line(&self, message: &str) -> Option<Value> {
        String::from_utf8_lossy(&self.0.lock().unwrap())
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).expect("one JSON object per line"))
            .find(|l| l["message"] == message)
    }
}

/// The api's JSON lines on this test's thread.
fn capture() -> (Captured, tracing::subscriber::DefaultGuard) {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::registry().with(JsonLayer::new(move || writer.clone()));
    (captured, tracing::subscriber::set_default(subscriber))
}

// ---------- 4.8 ----------

#[tokio::test]
async fn s4_8_opens_a_session_at_the_server_time() {
    let w = world();
    let logs = &w.logs;
    let res = send(
        &w.app,
        Method::POST,
        "/plan-sessions",
        LINH,
        Some(json!({ "mode": "agent" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["openedAt"], "2026-12-23T09:00:00.000Z");
    let id = res.json["id"].as_str().unwrap();
    let session = stored(&w, id);
    assert_eq!(session.user, LINH);
    assert_eq!(session.mode, Some(Mode::Agent));
    assert_eq!(session.saved_at, None);

    let line = logs.line("plan session opened").expect("a log line");
    assert_eq!(line["fields"]["session_id"], id);
}

#[tokio::test]
async fn s4_8_mode_is_agent_manual_or_null() {
    let w = world();
    for ok in [
        json!({}),
        json!({ "mode": null }),
        json!({ "mode": "manual" }),
    ] {
        let res = send(&w.app, Method::POST, "/plan-sessions", LINH, Some(ok)).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    }
    let res = send(
        &w.app,
        Method::POST,
        "/plan-sessions",
        LINH,
        Some(json!({ "mode": "both" })),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(res.json["errors"][0]["pointer"], "/mode");
}

#[tokio::test]
async fn s4_8_sign_in_comes_first_and_only_post_is_allowed() {
    let w = world();
    let res = send_keyed(
        &w.app,
        Method::POST,
        "/plan-sessions",
        None,
        Some(json!({ "mode": "nope" })),
        None,
    )
    .await;
    assert_problem(&res, ProblemType::Unauthenticated);

    let res = send(&w.app, Method::GET, "/plan-sessions", LINH, None).await;
    assert_problem(&res, ProblemType::MethodNotAllowed);
    assert_eq!(res.headers["allow"], "POST");
}

// ---------- 3.2 "Phiên lập lịch" ----------

#[tokio::test]
async fn s3_2_a_save_closes_the_session_with_its_time_and_edits() {
    let w = world();
    let logs = &w.logs;
    let id = open(&w, LINH, Value::Null).await;
    w.advance(TimeDelta::seconds(90));

    let res = send(
        &w.app,
        Method::POST,
        "/itineraries",
        LINH,
        Some(with_session(good(), &id, 3)),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    let itinerary = res.json["id"].as_str().unwrap().to_string();

    let session = stored(&w, &id);
    assert_eq!(session.saved_at, Some(t0() + TimeDelta::seconds(90)));
    assert_eq!(session.elapsed_ms, Some(90_000));
    assert_eq!(session.edits, Some(3));
    assert_eq!(session.mode, Some(Mode::Manual), "the itinerary's source");
    assert_eq!(
        session.itinerary_id.map(|u| u.to_string()),
        Some(itinerary.clone())
    );

    let line = logs.line("plan session saved").expect("a log line");
    assert_eq!(line["fields"]["session_id"], id);
    assert_eq!(line["fields"]["mode"], "manual");
    assert_eq!(line["fields"]["elapsed_ms"], 90_000);
    assert_eq!(line["fields"]["edits"], 3);
    assert_eq!(line["fields"]["itinerary_id"], itinerary);
    assert!(!line.to_string().contains("Cà phê"), "no typed text");
}

#[tokio::test]
async fn s3_2_a_session_is_closed_once() {
    let w = world();
    let id = open(&w, LINH, Value::Null).await;
    for _ in 0..2 {
        let res = send(
            &w.app,
            Method::POST,
            "/itineraries",
            LINH,
            Some(with_session(good(), &id, 1)),
        )
        .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
        w.advance(TimeDelta::seconds(10));
    }
    assert_eq!(
        stored(&w, &id).elapsed_ms,
        Some(0),
        "the first save closed it"
    );
}

#[tokio::test]
async fn s3_2_a_check_with_violations_counts_into_the_session() {
    let w = world();
    let logs = &w.logs;
    let id = open(&w, LINH, Value::Null).await;
    let mut check = broken();
    check["session"] = json!({ "id": id });
    let res = send(
        &w.app,
        Method::POST,
        "/itineraries/check",
        LINH,
        Some(check),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    let violations = res.json["violations"].as_array().unwrap().len();
    assert!(violations > 0, "{}", res.json);

    let mut clean = good();
    clean["session"] = json!({ "id": id });
    let res = send(
        &w.app,
        Method::POST,
        "/itineraries/check",
        LINH,
        Some(clean),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);

    let session = stored(&w, &id);
    assert_eq!(session.checks_with_violations, 1);
    assert_eq!(session.violations_seen, i64::try_from(violations).unwrap());
    let line = logs.line("plan session check").expect("a log line");
    assert_eq!(line["fields"]["violations"], violations);
}

#[tokio::test]
async fn s3_2_a_rejected_save_counts_into_the_session() {
    let w = world();
    let logs = &w.logs;
    let id = open(&w, LINH, Value::Null).await;
    let res = send(
        &w.app,
        Method::POST,
        "/itineraries",
        LINH,
        Some(with_session(broken(), &id, 1)),
    )
    .await;
    assert_problem(&res, ProblemType::PlanRejected);
    let blocked = res.json["violations"].as_array().unwrap().len();

    let session = stored(&w, &id);
    assert_eq!(session.rejected_saves, 1);
    assert_eq!(session.violations_blocked, i64::try_from(blocked).unwrap());
    assert_eq!(session.saved_at, None, "still open");
    assert!(logs.line("plan session rejected").is_some());
}

#[tokio::test]
async fn s3_2_another_callers_session_is_ignored_and_the_save_succeeds() {
    let w = world();
    let id = open(&w, MINH, Value::Null).await;
    let res = send(
        &w.app,
        Method::POST,
        "/itineraries",
        LINH,
        Some(with_session(good(), &id, 1)),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    let unknown = Uuid::new_v4().to_string();
    let res = send(
        &w.app,
        Method::POST,
        "/itineraries",
        LINH,
        Some(with_session(good(), &unknown, 1)),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(stored(&w, &id).saved_at, None, "MINH's stays open");
}

#[tokio::test]
async fn s3_2_session_rules() {
    let w = world();
    let cases = [
        (json!("nope"), "/session"),
        (json!({ "edits": 1 }), "/session/id"),
        (json!({ "id": "not-a-uuid", "edits": 1 }), "/session/id"),
        (
            json!({ "id": Uuid::new_v4(), "edits": -1 }),
            "/session/edits",
        ),
        (
            json!({ "id": Uuid::new_v4(), "edits": 10_001 }),
            "/session/edits",
        ),
    ];
    for (session, pointer) in cases {
        let mut b = good();
        b["session"] = session.clone();
        let res = send(&w.app, Method::POST, "/itineraries", LINH, Some(b)).await;
        assert_problem(&res, ProblemType::Validation);
        assert!(
            res.json["errors"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["pointer"] == pointer),
            "{session}: {}",
            res.json
        );
    }
}

// ---------- 4.2 ----------

#[tokio::test]
async fn s4_2_a_replay_ignores_the_session_and_closes_none() {
    let w = world();
    let first = open(&w, LINH, Value::Null).await;
    let second = open(&w, LINH, Value::Null).await;
    let key = Uuid::new_v4().to_string();
    let res = send_keyed(
        &w.app,
        Method::POST,
        "/itineraries",
        Some(LINH),
        Some(with_session(good(), &first, 1)),
        Some(&key),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    let saved = res.json["id"].clone();

    let res = send_keyed(
        &w.app,
        Method::POST,
        "/itineraries",
        Some(LINH),
        Some(with_session(good(), &second, 5)),
        Some(&key),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["id"], saved, "the stored response");
    assert_eq!(stored(&w, &second).saved_at, None);
}

#[tokio::test]
async fn s4_5_a_replace_closes_the_session() {
    let w = world();
    let res = send(&w.app, Method::POST, "/itineraries", LINH, Some(good())).await;
    let path = format!("/itineraries/{}", res.json["id"].as_str().unwrap());
    let id = open(&w, LINH, Value::Null).await;
    w.advance(TimeDelta::seconds(5));
    let res = send(
        &w.app,
        Method::PUT,
        &path,
        LINH,
        Some(with_session(good(), &id, 2)),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    let session = stored(&w, &id);
    assert_eq!(session.elapsed_ms, Some(5_000));
    assert_eq!(session.edits, Some(2));
}
