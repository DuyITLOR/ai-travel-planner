//! Contract tests for `GET /admin/logs`, following docs/contract/admin.md 5.18 and agent.md 4.10
//! "Dòng log được lưu". The api's own `StoredLogLayer` queues the lines of each test's thread, a
//! `LogWriter` drains them into an `InMemoryLogStore`; sessions, itineraries and place data live
//! in memory and tokens are checked against a fixed secret: no network, no database.

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

use atp_api::{
    AppState,
    admin::store::InMemoryAdminStore,
    agent::{
        model::{MenuItem, Place, TravelTime},
        store::InMemoryPlaceStore,
    },
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    companions::store::InMemoryCompanionStore,
    config::Config,
    db::Db,
    itineraries::store::InMemoryItineraryStore,
    logging::StoredLogLayer,
    logs::{
        model::{BY_ID_MAX, LATEST_MAX, StoredLine},
        store::{InMemoryLogStore, LogStore},
        writer::{LogWriter, QUEUE_LINES, channel},
    },
    posts::memory::InMemoryPostStore,
    problem::{ProblemType, TYPE_BASE},
    sessions::store::InMemorySessionStore,
    weather::system_clock,
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode},
};
use chrono::{TimeDelta, Utc};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use tracing_subscriber::layer::SubscriberExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "admin-logs-test-secret-not-a-real-one";
const ADMIN: Uuid = Uuid::from_u128(0xad00_0000_0000_4000_8000_0000_0000_0001);
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const NAME: &str = "Linh Trần Logs";
const EMAIL: &str = "linh.logs-search@example.com";
const TITLE: &str = "Sáng cà phê với mẹ";
const RUN: Uuid = Uuid::from_u128(0x0c7e_5a1d_8f2b_4e6a_b3c9_71d4_e2f8_a650);
const CONVERSATION: Uuid = Uuid::from_u128(0x5b1f_8f0e_2c6a_4d7e_9a43_0f6c_2d1e_8b77);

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

/// An itinerary that passes every rule, saved from session `id`.
fn itinerary(session: &str) -> Value {
    json!({
        "title": TITLE,
        "request": { "day": "2026-12-12", "start": "08:00", "end": "21:00", "people": 1,
                     "budgetPerPersonVnd": 500000, "interests": [] },
        "stops": [
            { "placeId": "p001", "start": "09:00", "end": "10:00",
              "items": [{ "itemId": "p001-a", "quantity": 1 }] },
        ],
        "session": { "id": session, "edits": 2 },
    })
}

struct World {
    app: Router,
    logs: Arc<InMemoryLogStore>,
    writer: LogWriter,
    /// The stored layer on this test's thread. Installed before the first request: `tracing`
    /// caches whether a line is wanted where it is first reached.
    _guard: tracing::subscriber::DefaultGuard,
}

fn world() -> World {
    let (sink, queue) = channel(QUEUE_LINES);
    let subscriber = tracing_subscriber::registry().with(StoredLogLayer::new(sink));
    let guard = tracing::subscriber::set_default(subscriber);
    let logs = Arc::new(InMemoryLogStore::default());
    let writer = LogWriter::new(queue, logs.clone(), system_clock());

    let posts = InMemoryPostStore::default();
    posts.insert_profile(ADMIN, "Quản trị", false);
    posts.set_admin(ADMIN, true);
    posts.insert_profile(LINH, NAME, false);
    let posts = Arc::new(posts);
    let companions = Arc::new(InMemoryCompanionStore::default());
    let itineraries = Arc::new(InMemoryItineraryStore::default());
    itineraries.insert_account(LINH);
    let state = AppState::new(Db::disabled())
        .with_posts(posts.clone())
        .with_companions(companions.clone())
        .with_admin(Arc::new(InMemoryAdminStore::new(posts, companions)))
        .with_itineraries(itineraries)
        .with_sessions(Arc::new(InMemorySessionStore::default()))
        .with_places(Arc::new(places()))
        .with_logs(logs.clone())
        .with_auth(JwtVerifier::new(Some(SECRET)));
    let config = Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    };
    World {
        app: build_app(&config, state),
        logs,
        writer,
        _guard: guard,
    }
}

/// The token carries an email the way Supabase's does; nothing of it may reach a stored line.
fn token(user: Uuid) -> String {
    let exp = Utc::now().timestamp() + 3600;
    encode(
        &Header::default(),
        &json!({ "sub": user, "aud": AUDIENCE, "exp": exp, "role": "authenticated", "email": EMAIL }),
        &EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
    )
    .unwrap()
}

struct Res {
    status: StatusCode,
    headers: HeaderMap,
    json: Value,
}

async fn send(
    app: &Router,
    method: Method,
    path: &str,
    user: Option<Uuid>,
    body: Option<Value>,
) -> Res {
    let mut b = Request::builder().method(method).uri(path);
    if let Some(user) = user {
        b = b.header("authorization", format!("Bearer {}", token(user)));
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

impl World {
    /// `GET /admin/logs{query}` as the admin, after every queued line was written.
    async fn search(&mut self, query: &str) -> Res {
        self.writer.drain().await;
        let path = format!("/admin/logs{query}");
        send(&self.app, Method::GET, &path, Some(ADMIN), None).await
    }

    /// LINH opens a planning session and saves an itinerary from it; the session and itinerary
    /// ids.
    async fn plan_and_save(&self) -> (String, String) {
        let res = send(
            &self.app,
            Method::POST,
            "/plan-sessions",
            Some(LINH),
            Some(json!({ "mode": "manual" })),
        )
        .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
        let session = res.json["id"].as_str().unwrap().to_string();
        let res = send(
            &self.app,
            Method::POST,
            "/itineraries",
            Some(LINH),
            Some(itinerary(&session)),
        )
        .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
        (session, res.json["id"].as_str().unwrap().to_string())
    }
}

fn messages(res: &Res) -> Vec<String> {
    res.json["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|l| l["message"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Status and title of `slug` from the contract's table of section 2, not from the code.
fn contract_row(slug: &str) -> (u16, String) {
    static TABLE: OnceLock<Vec<(String, u16, String)>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/contract/admin.md");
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

fn stored(minutes_ago: i64, level: &str, message: &str, ids: Vec<Uuid>) -> StoredLine {
    StoredLine {
        time: Utc::now() - TimeDelta::minutes(minutes_ago),
        level: level.into(),
        target: "atp_api::routes::sessions".into(),
        message: message.into(),
        ids,
        line: json!({ "message": message, "fields": {} }),
    }
}

// ---------- 5.18: access and query ----------

#[tokio::test]
async fn s5_18_sign_in_comes_first() {
    let w = world();
    let res = send(&w.app, Method::GET, "/admin/logs?id=x", None, None).await;
    assert_problem(&res, ProblemType::Unauthenticated);
}

#[tokio::test]
async fn s5_18_admin_comes_before_the_query() {
    let w = world();
    let res = send(&w.app, Method::GET, "/admin/logs?id=x", Some(LINH), None).await;
    assert_problem(&res, ProblemType::NotAdmin);
}

#[tokio::test]
async fn s5_18_only_get_and_head_are_allowed() {
    let w = world();
    let res = send(&w.app, Method::POST, "/admin/logs", Some(ADMIN), None).await;
    assert_problem(&res, ProblemType::MethodNotAllowed);
    assert_eq!(res.headers["allow"], "GET, HEAD");
}

#[tokio::test]
async fn s5_18_id_level_and_hours_are_checked_together() {
    let mut w = world();
    let id = RUN.to_string();
    for bad in [
        "x".to_string(),
        id.replace('-', ""),
        format!("%7B{id}%7D"),
        format!("urn:uuid:{id}"),
    ] {
        let res = w.search(&format!("?id={bad}")).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(res.json["errors"][0]["pointer"], "?id", "{bad}");
    }
    for bad in ["warn", "INFO", "x"] {
        let res = w.search(&format!("?level={bad}")).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(res.json["errors"][0]["pointer"], "?level", "{bad}");
    }
    for bad in ["0", "169", "x", "1.5"] {
        let res = w.search(&format!("?hours={bad}")).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(res.json["errors"][0]["pointer"], "?hours", "{bad}");
    }
    let res = w.search("?id=x&level=x&hours=0").await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(res.json["errors"].as_array().map(Vec::len), Some(3));

    let res = w.search("").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["hours"], 168, "168 when absent");
    assert_eq!(res.json["id"], Value::Null);
    assert_eq!(res.json["level"], Value::Null);
}

// ---------- 5.18: what is found ----------

#[tokio::test]
async fn s5_18_a_session_id_finds_the_raw_plan_session_lines_newest_first() {
    let mut w = world();
    let (session, itinerary) = w.plan_and_save().await;

    let res = w.search(&format!("?id={session}")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["id"], session.as_str());
    assert_eq!(
        messages(&res),
        ["plan session saved", "plan session opened"],
        "{}",
        res.json
    );
    let saved = &res.json["lines"][0];
    assert_eq!(saved["level"], "INFO");
    assert_eq!(saved["target"], "atp_api::routes::sessions");
    assert_eq!(saved["fields"]["session_id"], session.as_str());
    assert_eq!(saved["fields"]["itinerary_id"], itinerary.as_str());
    assert_eq!(saved["runId"], Value::Null);
    assert_eq!(saved["turn"], Value::Null);
    let ids: Vec<&str> = saved["ids"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(ids.contains(&session.as_str()) && ids.contains(&itinerary.as_str()));
    let times: Vec<&str> = res.json["lines"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l["time"].as_str())
        .collect();
    assert!(times.windows(2).all(|t| t[0] >= t[1]), "{times:?}");

    let res = w.search(&format!("?id={itinerary}")).await;
    assert!(messages(&res).contains(&"plan session saved".to_string()));
}

#[tokio::test]
async fn s5_18_a_run_id_finds_every_line_of_its_turn() {
    let mut w = world();
    tracing::info!("outside any turn");
    let span = tracing::info_span!(
        "agent_turn",
        run_id = %RUN,
        conversation_id = %CONVERSATION,
        turn = "schedule"
    );
    span.in_scope(|| {
        tracing::info!(outcome = "text", "model call");
        tracing::warn!(outcome = "complete", "agent run");
    });

    for id in [RUN, CONVERSATION] {
        let res = w.search(&format!("?id={id}")).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.json);
        assert_eq!(messages(&res), ["agent run", "model call"], "{}", res.json);
        for line in res.json["lines"].as_array().unwrap() {
            assert_eq!(line["runId"], RUN.to_string());
            assert_eq!(line["conversationId"], CONVERSATION.to_string());
            assert_eq!(line["turn"], "schedule");
        }
    }
    let res = w.search("?level=WARN").await;
    assert_eq!(messages(&res), ["agent run"]);
    let res = w.search("").await;
    assert!(messages(&res).contains(&"outside any turn".to_string()));
}

#[tokio::test]
async fn s5_18_newest_first_within_the_window_and_the_limits() {
    let mut w = world();
    let id = Uuid::from_u128(42);
    let mut lines: Vec<StoredLine> = (0..600)
        .map(|i| stored(i, "INFO", &format!("line {i}"), vec![id]))
        .collect();
    lines.push(stored(2 * 60, "INFO", "two hours ago", vec![id]));
    lines.push(stored(0, "ERROR", "an error", Vec::new()));
    lines.push(stored(0, "WARN", "a warning", Vec::new()));
    w.logs.insert(lines).await.unwrap();

    let res = w.search(&format!("?id={id}")).await;
    let found = messages(&res);
    assert_eq!(found.len(), BY_ID_MAX);
    assert_eq!(found[0], "line 0");
    assert_eq!(found[1], "line 1");

    let res = w.search(&format!("?id={id}&hours=1")).await;
    let found = messages(&res);
    assert!(!found.contains(&"two hours ago".to_string()));
    assert_eq!(found.len(), 60, "lines 0 to 59 minutes old: {found:?}");

    let res = w.search("").await;
    assert_eq!(messages(&res).len(), LATEST_MAX);

    let res = w.search("?level=ERROR").await;
    assert_eq!(messages(&res), ["an error"]);
    let res = w.search("?level=WARN").await;
    let mut found = messages(&res);
    found.sort();
    assert_eq!(found, ["a warning", "an error"]);
}

#[tokio::test]
async fn s5_18_no_stored_line_holds_a_name_an_email_or_typed_text() {
    let mut w = world();
    w.plan_and_save().await;
    let res = w.search("").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    let stored = w.logs.lines();
    assert!(!stored.is_empty());
    for line in stored {
        let text = serde_json::to_string(&line).unwrap();
        for secret in [EMAIL, NAME, TITLE] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
}
