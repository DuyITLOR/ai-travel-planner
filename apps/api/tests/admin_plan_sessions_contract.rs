//! Contract tests for `GET /admin/plan-sessions`, following docs/contract/admin.md 5.17.
//! Sessions are written straight into an `InMemorySessionStore`, the clock is fixed and tokens
//! are checked against a fixed secret: no network, no database.

use std::sync::{Arc, OnceLock};

use atp_api::{
    AppState,
    admin::store::InMemoryAdminStore,
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    companions::store::InMemoryCompanionStore,
    config::Config,
    db::Db,
    posts::memory::InMemoryPostStore,
    problem::{ProblemType, TYPE_BASE},
    sessions::{
        Closing, Mode,
        store::{InMemorySessionStore, SessionStore},
    },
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
use uuid::Uuid;

const SECRET: &str = "admin-plan-sessions-test-secret-not-a-real-one";
const ADMIN: Uuid = Uuid::from_u128(0xad00_0000_0000_4000_8000_0000_0000_0001);
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
/// Has no display name in the session store.
const KHOA: Uuid = Uuid::from_u128(0x2222_3333_4444_4555_8666_7777_8888_9999);

/// The clock of every request: 2026-12-23 09:00 UTC.
fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 23, 9, 0, 0)
        .single()
        .unwrap()
}

fn ago(minutes: i64) -> DateTime<Utc> {
    now() - TimeDelta::minutes(minutes)
}

struct World {
    app: Router,
    sessions: Arc<InMemorySessionStore>,
}

fn world() -> World {
    let posts = InMemoryPostStore::default();
    posts.insert_profile(ADMIN, "Quản trị", false);
    posts.set_admin(ADMIN, true);
    posts.insert_profile(LINH, "Linh", false);
    let posts = Arc::new(posts);
    let companions = Arc::new(InMemoryCompanionStore::default());
    let sessions = Arc::new(InMemorySessionStore::default());
    sessions.insert_name(LINH, "Linh");
    let state = AppState::new(Db::disabled())
        .with_posts(posts.clone())
        .with_companions(companions.clone())
        .with_admin(Arc::new(InMemoryAdminStore::new(posts, companions)))
        .with_sessions(sessions.clone())
        .with_clock(Arc::new(now))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    let config = Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    };
    World {
        app: build_app(&config, state),
        sessions,
    }
}

impl World {
    /// A session of `user` opened `opened` minutes ago and, with `saved`, saved after that many
    /// seconds in `mode`; its id.
    async fn session(
        &self,
        user: Uuid,
        opened: i64,
        saved: Option<(Mode, i64)>,
        conversation: Option<Uuid>,
    ) -> Uuid {
        let s = self.sessions.open(user, None, ago(opened)).await.unwrap();
        if let Some((mode, seconds)) = saved {
            let closing = Closing {
                mode,
                itinerary_id: Uuid::new_v4(),
                conversation_id: conversation,
                edits: 2,
                saved_at: ago(opened) + TimeDelta::seconds(seconds),
                agent_violations_blocked: 1,
            };
            self.sessions.close(user, s.id, closing).await.unwrap();
        }
        s.id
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

async fn send(app: &Router, method: Method, path: &str, user: Uuid) -> Res {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {}", token(user)))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Res {
        status: parts.status,
        headers: parts.headers,
        json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

async fn get(w: &World, query: &str) -> Res {
    send(
        &w.app,
        Method::GET,
        &format!("/admin/plan-sessions{query}"),
        ADMIN,
    )
    .await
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

#[tokio::test]
async fn s5_17_admin_comes_before_the_query() {
    let w = world();
    let res = send(&w.app, Method::GET, "/admin/plan-sessions?hours=0", LINH).await;
    assert_problem(&res, ProblemType::NotAdmin);
}

#[tokio::test]
async fn s5_17_hours_is_1_to_168() {
    let w = world();
    for bad in ["0", "169", "x", "1.5"] {
        let res = get(&w, &format!("?hours={bad}")).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(res.json["errors"][0]["pointer"], "?hours");
    }
    let res = get(&w, "?hours=168").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["hours"], 168);
}

#[tokio::test]
async fn s5_17_lists_the_window_newest_first_with_medians() {
    let w = world();
    let chat = Uuid::new_v4();
    let agent = w
        .session(LINH, 30, Some((Mode::Agent, 100)), Some(chat))
        .await;
    let manual_a = w.session(LINH, 60, Some((Mode::Manual, 300)), None).await;
    let manual_b = w.session(KHOA, 90, Some((Mode::Manual, 200)), None).await;
    let open = w.session(KHOA, 10, None, None).await;
    w.session(LINH, 25 * 60, Some((Mode::Agent, 5)), None).await;

    let res = get(&w, "").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["hours"], 24);
    assert_eq!(res.json["to"], "2026-12-23T09:00:00.000000Z");
    assert_eq!(res.json["from"], "2026-12-22T09:00:00.000000Z");

    let sessions = res.json["sessions"].as_array().unwrap();
    let ids: Vec<&str> = sessions.iter().map(|s| s["id"].as_str().unwrap()).collect();
    let expected: Vec<String> = [open, agent, manual_a, manual_b]
        .iter()
        .map(Uuid::to_string)
        .collect();
    assert_eq!(ids, expected, "newest openedAt first, the window only");

    let first = &sessions[1];
    assert_eq!(first["userId"], LINH.to_string());
    assert_eq!(first["userName"], "Linh");
    assert_eq!(first["mode"], "agent");
    assert_eq!(first["openedAt"], "2026-12-23T08:30:00.000000Z");
    assert_eq!(first["savedAt"], "2026-12-23T08:31:40.000000Z");
    assert_eq!(first["elapsedMs"], 100_000);
    assert_eq!(first["edits"], 2);
    assert_eq!(first["agentViolationsBlocked"], 1);
    assert_eq!(first["conversationId"], chat.to_string());

    let pending = &sessions[0];
    assert_eq!(pending["userName"], Value::Null);
    assert_eq!(pending["mode"], Value::Null);
    assert_eq!(pending["savedAt"], Value::Null);
    assert_eq!(pending["elapsedMs"], Value::Null);
    assert_eq!(pending["edits"], Value::Null);
    assert_eq!(pending["itineraryId"], Value::Null);

    assert_eq!(res.json["medianSeconds"]["agent"], 100.0);
    assert_eq!(res.json["medianSeconds"]["manual"], 250.0);
    assert_eq!(res.json["agentToManual"], 0.4);
}

#[tokio::test]
async fn s5_17_no_saved_session_of_a_mode_is_null() {
    let w = world();
    w.session(LINH, 30, Some((Mode::Manual, 60)), None).await;
    let res = get(&w, "").await;
    assert_eq!(res.json["medianSeconds"]["agent"], Value::Null);
    assert_eq!(res.json["medianSeconds"]["manual"], 60.0);
    assert_eq!(res.json["agentToManual"], Value::Null);
}

#[tokio::test]
async fn s3_get_and_head_only() {
    let w = world();
    let res = send(&w.app, Method::POST, "/admin/plan-sessions", ADMIN).await;
    assert_problem(&res, ProblemType::MethodNotAllowed);
    assert_eq!(res.headers["allow"], "GET, HEAD");
    let res = send(&w.app, Method::HEAD, "/admin/plan-sessions", ADMIN).await;
    assert_eq!(res.status, StatusCode::OK);
}
