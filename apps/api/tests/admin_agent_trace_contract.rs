//! Contract tests for the admin's agent log, docs/contract/admin.md sections 2, 3, 5.11 and 5.12.
//! Section numbers in the test names point at that file. Profiles and the admin flag live in
//! `InMemoryPostStore` (read by `InMemoryAdminStore`), conversations and runs in
//! `InMemoryTraceStore`; tokens are checked against a fixed secret. No network, no database, no LLM.

use std::sync::{Arc, OnceLock};

use atp_api::{
    AppState,
    admin::store::InMemoryAdminStore,
    agent::{
        conversations::{MessageKind, NewMessage, Role},
        trace::{RunRecord, Step, Turn},
        trace_store::InMemoryTraceStore,
    },
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    companions::store::InMemoryCompanionStore,
    config::Config,
    db::Db,
    posts::memory::InMemoryPostStore,
    problem::{ProblemType, TYPE_BASE},
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode},
};
use chrono::{TimeZone, Utc};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "admin-agent-trace-test-secret-not-a-real-one";

const ADMIN: Uuid = Uuid::from_u128(0xad00_0000_0000_4000_8000_0000_0000_0001);
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const TUAN: Uuid = Uuid::from_u128(0x1a2b_3c4d_5e6f_4a1b_8c2d_3e4f_5a6b_7c8d);

/// LINH's conversation, created first, with two messages and two runs.
const OLDER: Uuid = Uuid::from_u128(0x5b1f_8f0e_2c6a_4d7e_9a43_0f6c_2d1e_8b77);
/// TUAN's conversation, created later, with no message and no run; TUAN has no display name.
const NEWER: Uuid = Uuid::from_u128(0x7c2a_0000_1111_4222_8333_9444_5555_6666);
const RUN_EARLY: Uuid = Uuid::from_u128(0x0c7e_5a1d_8f2b_4e6a_b3c9_71d4_e2f8_a650);
const RUN_LATE: Uuid = Uuid::from_u128(0x0c7e_5a1d_8f2b_4e6a_b3c9_71d4_e2f8_a651);

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

fn step(seq: u32, kind: &str, name: &str, ok: bool, detail: Value) -> Step {
    Step {
        seq,
        kind: kind.into(),
        name: name.into(),
        start_ms: u64::from(seq) * 10,
        duration_ms: 5,
        ok,
        detail,
    }
}

fn run(run_id: Uuid, minute: u32, turn: Turn, outcome: &str, message_id: Option<i64>) -> RunRecord {
    RunRecord {
        run_id,
        conversation_id: OLDER,
        user_id: LINH,
        turn,
        message_id,
        started_at: Utc
            .with_ymd_and_hms(2026, 12, 23, 3, minute, 0)
            .single()
            .unwrap(),
        elapsed_ms: 9120,
        outcome: outcome.into(),
        model: Some("gemini-3.5-flash-lite".into()),
        tool_calls: 1,
        model_calls: 1,
        repair_rounds: 1,
        prompt_tokens: 6020,
        completion_tokens: 410,
        // Stored out of order: the response sorts them by `seq`.
        steps: vec![
            step(
                1,
                "model",
                "model call",
                true,
                json!({ "outcome": "text", "promptTokens": 6020, "completionTokens": 410 }),
            ),
            step(0, "tool", "get_menu", true, json!({ "seeded": true })),
            step(
                2,
                "validator",
                "validate",
                false,
                json!({ "violations": ["outside-opening-hours"] }),
            ),
            step(
                3,
                "repair",
                "repair round 1",
                true,
                json!({ "rules": ["outside-opening-hours"] }),
            ),
        ],
    }
}

fn text(role: Role, kind: MessageKind, text: &str, payload: Option<Value>) -> NewMessage {
    NewMessage {
        role,
        kind,
        text: text.into(),
        payload,
        context_tokens: None,
    }
}

fn traces() -> InMemoryTraceStore {
    InMemoryTraceStore::default()
        .with_conversation(LINH, OLDER, "Mai đi bảo tàng", Some("Linh"))
        .with_message(
            OLDER,
            text(Role::User, MessageKind::Text, "Mai đi bảo tàng", None),
        )
        .with_message(
            OLDER,
            text(
                Role::Assistant,
                MessageKind::Question,
                "Mấy người đi?",
                Some(json!({ "questions": [] })),
            ),
        )
        .with_conversation(TUAN, NEWER, "Cà phê", None)
        // Recorded late first: 5.12 orders by `startedAt`, 5.11's `lastOutcome` is the latest.
        .with_run(run(RUN_LATE, 16, Turn::Schedule, "complete", Some(2)))
        .with_run(run(RUN_EARLY, 15, Turn::Suggest, "candidates", None))
}

fn app() -> Router {
    let posts = InMemoryPostStore::default();
    posts.insert_profile(ADMIN, "Quản trị", false);
    posts.set_admin(ADMIN, true);
    posts.insert_profile(LINH, "Linh", false);
    let posts = Arc::new(posts);
    let companions = Arc::new(InMemoryCompanionStore::default());
    let admin = Arc::new(InMemoryAdminStore::new(posts.clone(), companions.clone()));
    let state = AppState::new(Db::disabled())
        .with_posts(posts)
        .with_companions(companions)
        .with_admin(admin)
        .with_traces(Arc::new(traces()))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    build_app(&config(), state)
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

// ---------- request helper ----------

struct Res {
    status: StatusCode,
    headers: HeaderMap,
    json: Value,
}

async fn send(app: &Router, method: Method, path: &str, user: Option<Uuid>) -> Res {
    let mut b = Request::builder().method(method).uri(path);
    if let Some(user) = user {
        b = b.header("authorization", format!("Bearer {}", token(user)));
    }
    let res = app
        .clone()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Res {
        status: parts.status,
        headers: parts.headers,
        json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

async fn get(app: &Router, path: &str, user: Uuid) -> Res {
    send(app, Method::GET, path, Some(user)).await
}

async fn ok(app: &Router, path: &str) -> Value {
    let res = get(app, path, ADMIN).await;
    assert_eq!(res.status, StatusCode::OK, "{path}: {}", res.json);
    assert_eq!(res.headers["content-type"], "application/json");
    res.json
}

fn ids(v: &Value) -> Vec<String> {
    v["conversations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect()
}

// ---------- section 2: the problem table, read from the contract ----------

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
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/contract/admin.md");
        std::fs::read_to_string(path).expect("docs/contract/admin.md exists")
    })
}

fn contract_table() -> &'static Vec<Row> {
    static TABLE: OnceLock<Vec<Row>> = OnceLock::new();
    TABLE.get_or_init(|| {
        contract()
            .lines()
            .filter_map(|line| {
                let cells: Vec<&str> = line.split('|').map(str::trim).collect();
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

#[tokio::test]
async fn s2_401_without_a_token() {
    let app = app();
    for path in [
        "/admin/agent-conversations".to_string(),
        format!("/admin/agent-conversations/{OLDER}"),
    ] {
        let res = send(&app, Method::GET, &path, None).await;
        assert_problem(&res, ProblemType::Unauthenticated);
        assert_eq!(res.headers["www-authenticate"], "Bearer");
    }
}

#[tokio::test]
async fn s2_403_not_admin_before_a_bad_query() {
    let app = app();
    for path in [
        "/admin/agent-conversations?limit=abc".to_string(),
        "/admin/agent-conversations?id=nope".to_string(),
        "/admin/agent-conversations".to_string(),
        format!("/admin/agent-conversations/{OLDER}"),
        format!("/admin/agent-conversations/{}", Uuid::new_v4()),
        "/admin/agent-conversations/not-a-uuid".to_string(),
    ] {
        let res = get(&app, &path, LINH).await;
        assert_problem(&res, ProblemType::NotAdmin);
    }
}

// ---------- section 3: paths and methods ----------

#[tokio::test]
async fn s3_405_with_allow_header() {
    let app = app();
    for path in [
        "/admin/agent-conversations".to_string(),
        format!("/admin/agent-conversations/{OLDER}"),
    ] {
        for method in [Method::POST, Method::PUT, Method::DELETE, Method::PATCH] {
            let res = send(&app, method.clone(), &path, Some(ADMIN)).await;
            assert_problem(&res, ProblemType::MethodNotAllowed);
            assert_eq!(res.headers["allow"], "GET, HEAD", "{method} {path}");
        }
    }
    let table = contract();
    for path in [
        "/admin/agent-conversations`",
        "/admin/agent-conversations/{conversationId}`",
    ] {
        let line = table
            .lines()
            .find(|l| l.contains(&format!("`{path}")))
            .unwrap_or_else(|| panic!("section 3 lists {path}"));
        assert!(line.contains("`GET, HEAD`"), "{line}");
    }
}

// ---------- 5.11 ----------

#[tokio::test]
async fn s5_11_lists_every_users_conversations_newest_first() {
    let app = app();
    let body = ok(&app, "/admin/agent-conversations").await;
    assert_eq!(ids(&body), [NEWER.to_string(), OLDER.to_string()]);
    let list = body["conversations"].as_array().unwrap();
    let newer = &list[0];
    assert_eq!(newer["userId"], TUAN.to_string());
    assert_eq!(newer["ownerName"], Value::Null);
    assert_eq!(newer["messageCount"], 0);
    assert_eq!(newer["runCount"], 0);
    assert_eq!(newer["lastOutcome"], Value::Null);
    let older = &list[1];
    let mut keys: Vec<&str> = older
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "createdAt",
            "id",
            "lastOutcome",
            "messageCount",
            "ownerName",
            "runCount",
            "title",
            "updatedAt",
            "userId"
        ]
    );
    assert_eq!(older["title"], "Mai đi bảo tàng");
    assert_eq!(older["userId"], LINH.to_string());
    assert_eq!(older["ownerName"], "Linh");
    assert_eq!(older["messageCount"], 2);
    assert_eq!(older["runCount"], 2);
    assert_eq!(
        older["lastOutcome"], "complete",
        "the run with the latest startedAt, not the last recorded"
    );
    // Section 1: UTC with microseconds and `Z`.
    let at = older["updatedAt"].as_str().unwrap();
    assert!(
        at.ends_with('Z') && at.len() == "2026-12-22T09:00:00.123456Z".len(),
        "{at}"
    );

    let one = ok(&app, "/admin/agent-conversations?limit=1").await;
    assert_eq!(ids(&one), [NEWER.to_string()]);
}

#[tokio::test]
async fn s5_11_limit_bounds_are_validation_errors() {
    let app = app();
    for bad in ["0", "101", "abc", "-1", "1.5", ""] {
        let res = get(
            &app,
            &format!("/admin/agent-conversations?limit={bad}"),
            ADMIN,
        )
        .await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["?limit"], "limit={bad}");
    }
    for good in ["1", "100"] {
        ok(&app, &format!("/admin/agent-conversations?limit={good}")).await;
    }
}

#[tokio::test]
async fn s5_11_id_finds_a_conversation_by_run_id_and_by_its_own_id() {
    let app = app();
    let by_own = ok(&app, &format!("/admin/agent-conversations?id={OLDER}")).await;
    assert_eq!(ids(&by_own), [OLDER.to_string()]);
    let by_run = ok(&app, &format!("/admin/agent-conversations?id={RUN_EARLY}")).await;
    assert_eq!(ids(&by_run), [OLDER.to_string()]);
    let upper = RUN_LATE.to_string().to_uppercase();
    let by_upper = ok(&app, &format!("/admin/agent-conversations?id={upper}")).await;
    assert_eq!(ids(&by_upper), [OLDER.to_string()]);
    let none = ok(
        &app,
        &format!("/admin/agent-conversations?id={}", Uuid::new_v4()),
    )
    .await;
    assert!(ids(&none).is_empty());
}

#[tokio::test]
async fn s5_11_bad_id_is_validation() {
    let app = app();
    let simple = OLDER.simple().to_string();
    let braced = format!("%7B{OLDER}%7D");
    for bad in ["abc", simple.as_str(), braced.as_str(), ""] {
        let res = get(&app, &format!("/admin/agent-conversations?id={bad}"), ADMIN).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["?id"], "id={bad}");
    }
    // Every wrong value is reported at once (section 2 step 6).
    let res = get(&app, "/admin/agent-conversations?limit=0&id=abc", ADMIN).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["?limit", "?id"]);
}

// ---------- 5.12 ----------

#[tokio::test]
async fn s5_12_returns_messages_and_runs_with_steps_in_order() {
    let app = app();
    let body = ok(&app, &format!("/admin/agent-conversations/{OLDER}")).await;
    let mut keys: Vec<&str> = body
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "createdAt",
            "id",
            "messages",
            "ownerName",
            "runs",
            "title",
            "updatedAt",
            "userId"
        ]
    );
    assert_eq!(body["ownerName"], "Linh");

    let messages = body["messages"].as_array().unwrap();
    let kinds: Vec<&str> = messages
        .iter()
        .map(|m| m["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["text", "question"]);
    assert_eq!(messages[0]["payload"], Value::Null);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["contextTokens"], Value::Null);
    assert!(messages[0]["id"].as_i64().unwrap() < messages[1]["id"].as_i64().unwrap());

    let runs = body["runs"].as_array().unwrap();
    let run_ids: Vec<&str> = runs.iter().map(|r| r["runId"].as_str().unwrap()).collect();
    assert_eq!(
        run_ids,
        [RUN_EARLY.to_string(), RUN_LATE.to_string()],
        "oldest startedAt first"
    );
    let early = &runs[0];
    assert_eq!(early["turn"], "suggest");
    assert_eq!(early["messageId"], Value::Null);
    assert_eq!(early["startedAt"], "2026-12-23T03:15:00.000000Z");
    let late = &runs[1];
    assert_eq!(late["turn"], "schedule");
    assert_eq!(late["messageId"], 2);
    assert_eq!(late["outcome"], "complete");
    assert_eq!(late["model"], "gemini-3.5-flash-lite");
    for key in [
        "elapsedMs",
        "toolCalls",
        "modelCalls",
        "repairRounds",
        "promptTokens",
        "completionTokens",
    ] {
        assert!(late[key].as_u64().is_some(), "{key}: {late}");
    }
    let steps = late["steps"].as_array().unwrap();
    let seqs: Vec<u64> = steps.iter().map(|s| s["seq"].as_u64().unwrap()).collect();
    assert_eq!(seqs, [0, 1, 2, 3]);
    let kinds: Vec<&str> = steps.iter().map(|s| s["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["tool", "model", "validator", "repair"]);
    let mut keys: Vec<&str> = steps[0]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "detail",
            "durationMs",
            "kind",
            "name",
            "ok",
            "seq",
            "startMs"
        ]
    );
    assert_eq!(steps[2]["ok"], false);
    assert_eq!(
        steps[2]["detail"]["violations"],
        json!(["outside-opening-hours"])
    );
}

#[tokio::test]
async fn s5_12_a_conversation_without_runs_has_an_empty_list() {
    let app = app();
    let body = ok(&app, &format!("/admin/agent-conversations/{NEWER}")).await;
    assert_eq!(body["runs"], json!([]));
    assert_eq!(body["messages"], json!([]));
    assert_eq!(body["ownerName"], Value::Null);
}

#[tokio::test]
async fn s5_12_404_for_unknown_or_malformed_id() {
    let app = app();
    let simple = OLDER.simple().to_string();
    for id in [
        Uuid::new_v4().to_string(),
        RUN_EARLY.to_string(),
        "not-a-uuid".to_string(),
        simple,
        format!("%7B{OLDER}%7D"),
    ] {
        let res = get(&app, &format!("/admin/agent-conversations/{id}"), ADMIN).await;
        assert_problem(&res, ProblemType::ConversationNotFound);
    }
}
