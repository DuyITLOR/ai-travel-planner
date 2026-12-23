//! Contract tests for travel companions, following docs/contract/companions.md. Section numbers
//! in the test names point at that file. Data lives in `InMemoryCompanionStore`, the model is a
//! scripted fake and tokens are checked against a fixed secret: these tests reach no network and
//! call no real LLM.

use std::{
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use atp_api::{
    AppState,
    agent::llm::{ChatModel, Message, ModelError, ModelFuture, Reply, ToolChoice},
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    companions::{
        model::{Block, Lookup, Report, ReportInput, ReportReason},
        store::{CompanionStore, InMemoryCompanionStore, StoreError, StoreFuture},
    },
    config::Config,
    db::Db,
    problem::{ProblemType, TYPE_BASE},
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "companions-contract-test-secret-not-a-real-one";

const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const TUAN: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666);
const AN: Uuid = Uuid::from_u128(0x1a2b_3c4d_5e6f_4a1b_8c2d_3e4f_5a6b_7c8d);
/// An account with a `profiles` row but no travel profile.
const KHOA: Uuid = Uuid::from_u128(0x2222_3333_4444_4555_8666_7777_8888_9999);
/// A valid token whose account has no `profiles` row.
const NOBODY: Uuid = Uuid::from_u128(0x99);

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

/// Linh, Tuấn and An have travel profiles; Khoa has none. Nobody is public yet.
fn store() -> Arc<InMemoryCompanionStore> {
    let store = InMemoryCompanionStore::default();
    store.insert_account(LINH, "Linh", Some("Thích bảo tàng"));
    store.insert_account(TUAN, "Tuấn", Some("Mê cà phê phố cũ"));
    store.insert_account(AN, "An", None);
    store.insert_account(KHOA, "Khoa", None);
    store.insert_travel_profile(
        LINH,
        &["culture", "cafe", "history"],
        Some("moderate"),
        Some("300k_500k"),
        &["saturday", "sunday"],
    );
    store.insert_travel_profile(
        TUAN,
        &["culture", "cafe"],
        Some("moderate"),
        Some("300k_500k"),
        &["sunday"],
    );
    store.insert_travel_profile(
        AN,
        &["nightlife"],
        Some("packed"),
        Some("over_1m"),
        &["weekday_evening"],
    );
    Arc::new(store)
}

fn state_with(store: Arc<dyn CompanionStore>) -> AppState {
    AppState::new(Db::disabled())
        .with_companions(store)
        .with_auth(JwtVerifier::new(Some(SECRET)))
}

fn app_with(store: Arc<dyn CompanionStore>) -> Router {
    build_app(&config(), state_with(store))
}

fn app() -> Router {
    app_with(store())
}

fn token_expiring(user: Uuid, exp_offset: i64) -> String {
    let exp = chrono::Utc::now().timestamp() + exp_offset;
    encode(
        &Header::default(),
        &json!({ "sub": user, "aud": AUDIENCE, "exp": exp, "role": "authenticated" }),
        &EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
    )
    .unwrap()
}

fn token(user: Uuid) -> String {
    token_expiring(user, 3600)
}

// ---------- fake models ----------

/// Answers each request with the next scripted text and keeps every request it got.
struct Recording {
    replies: Mutex<Vec<String>>,
    seen: Mutex<Vec<Vec<Message>>>,
}

impl Recording {
    fn new(answers: Vec<Value>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(answers.into_iter().rev().map(|v| v.to_string()).collect()),
            seen: Mutex::new(Vec::new()),
        })
    }

    fn seen_text(&self) -> String {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .flatten()
            .map(|m| match m {
                Message::System(s) | Message::User(s) => s.clone(),
                other => format!("{other:?}"),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn calls(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

impl ChatModel for Recording {
    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        _tools: &'a [Value],
        _choice: ToolChoice,
        _timeout: Duration,
    ) -> ModelFuture<'a> {
        self.seen.lock().unwrap().push(messages.to_vec());
        let reply = self.replies.lock().unwrap().pop();
        Box::pin(async move {
            Ok(Reply {
                content: Some(reply.expect("the script ran out")),
                tool_calls: vec![],
                usage: None,
            })
        })
    }
}

/// A gateway that is down.
struct Failing;

impl ChatModel for Failing {
    fn complete<'a>(
        &'a self,
        _messages: &'a [Message],
        _tools: &'a [Value],
        _choice: ToolChoice,
        _timeout: Duration,
    ) -> ModelFuture<'a> {
        Box::pin(async { Err(ModelError::Unavailable("gateway answered 503".into())) })
    }
}

/// A gateway that never answers, and counts the requests it got.
#[derive(Default)]
struct Silent {
    calls: Mutex<usize>,
}

impl ChatModel for Silent {
    fn complete<'a>(
        &'a self,
        _messages: &'a [Message],
        _tools: &'a [Value],
        _choice: ToolChoice,
        _timeout: Duration,
    ) -> ModelFuture<'a> {
        *self.calls.lock().unwrap() += 1;
        Box::pin(std::future::pending())
    }
}

/// A store whose every call fails the way an unforeseen database error does.
struct Broken;

impl CompanionStore for Broken {
    fn set_public(&self, _: Uuid, _: bool) -> StoreFuture<'_, bool> {
        Box::pin(async { Err(StoreError::Internal("boom: select * from secret".into())) })
    }
    fn lookup(&self, _: Uuid) -> StoreFuture<'_, Lookup> {
        Box::pin(async { Err(StoreError::Internal("boom".into())) })
    }
    fn search(&self, _: Uuid, _: String) -> StoreFuture<'_, Lookup> {
        Box::pin(async { Err(StoreError::Internal("boom".into())) })
    }
    fn blocks(&self, _: Uuid) -> StoreFuture<'_, Vec<Block>> {
        Box::pin(async { Err(StoreError::Internal("boom".into())) })
    }
    fn block(&self, _: Uuid, _: Uuid) -> StoreFuture<'_, Block> {
        Box::pin(async { Err(StoreError::Internal("boom".into())) })
    }
    fn unblock(&self, _: Uuid, _: Uuid) -> StoreFuture<'_, ()> {
        Box::pin(async { Err(StoreError::Internal("boom".into())) })
    }
    fn report(&self, _: Uuid, _: Uuid, _: ReportInput) -> StoreFuture<'_, Report> {
        Box::pin(async { Err(StoreError::Internal("boom".into())) })
    }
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

async fn send(app: &Router, method: Method, path: &str, user: Uuid, body: Option<Value>) -> Res {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {}", token(user)));
    let body = match body {
        Some(v) => {
            b = b.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    send_raw(app, b.body(body).unwrap()).await
}

async fn go_public(app: &Router, user: Uuid, is_public: bool) {
    let res = send(
        app,
        Method::PUT,
        "/me/companion",
        user,
        Some(json!({ "isPublic": is_public })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
}

async fn suggestions(app: &Router, user: Uuid) -> Value {
    let res = send(app, Method::GET, "/companions/suggestions", user, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    res.json
}

fn suggested_ids(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["userId"].as_str().unwrap().to_string())
        .collect()
}

// ---------- section 2: problems ----------

#[derive(Debug, Clone)]
struct Row {
    slug: String,
    status: u16,
    title: String,
    extra: Option<String>,
}

/// The problem table of section 2, read from the contract file itself.
fn contract_table() -> &'static Vec<Row> {
    static TABLE: OnceLock<Vec<Row>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/contract/companions.md"
        );
        let doc = std::fs::read_to_string(path).expect("docs/contract/companions.md exists");
        doc.lines()
            .filter_map(|line| {
                let cells: Vec<&str> = line.split('|').map(str::trim).collect();
                // | `slug` | 400 | Title | When | Extra |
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

#[test]
fn s2_problem_table_matches_the_code() {
    let mut in_doc: Vec<(String, u16, String)> = contract_table()
        .iter()
        .map(|r| (r.slug.clone(), r.status, r.title.clone()))
        .collect();
    let mut in_code: Vec<(String, u16, String)> = ProblemType::COMPANIONS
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
async fn s2_every_endpoint_needs_a_valid_token() {
    let store = store();
    let app = app_with(store.clone());
    let minh = format!("/me/blocks/{TUAN}");
    let report = format!("/me/reports/{TUAN}");
    let calls = [
        (Method::PUT, "/me/companion"),
        (Method::GET, "/companions/suggestions"),
        (Method::GET, "/companions/search?q=an"),
        (Method::GET, "/me/blocks"),
        (Method::PUT, minh.as_str()),
        (Method::DELETE, minh.as_str()),
        (Method::PUT, report.as_str()),
    ];
    let tokens = [
        None,
        Some(token_expiring(LINH, -10)),
        Some("not-a-jwt".to_string()),
    ];
    for (method, path) in calls {
        for token in &tokens {
            let mut b = Request::builder()
                .method(&method)
                .uri(path)
                .header("content-type", "application/json");
            if let Some(t) = token {
                b = b.header("authorization", format!("Bearer {t}"));
            }
            let body = Body::from(json!({ "isPublic": true, "reason": "spam" }).to_string());
            let res = send_raw(&app, b.body(body).unwrap()).await;
            assert_problem(&res, ProblemType::Unauthenticated);
            assert_eq!(res.headers["www-authenticate"], "Bearer");
        }
    }
    // Nothing was written by the refused requests.
    assert_eq!(suggestions(&app, LINH).await["state"], "not-public");
    assert!(store.report_of(LINH, TUAN).is_none());
}

#[tokio::test]
async fn s2_401_comes_before_the_path_id_and_the_body() {
    let app = app();
    let req = Request::put("/me/reports/not-a-uuid")
        .body(Body::from("not json"))
        .unwrap();
    assert_problem(&send_raw(&app, req).await, ProblemType::Unauthenticated);
}

#[tokio::test]
async fn s2_405_names_the_allowed_methods() {
    let app = app();
    let minh = format!("/me/blocks/{TUAN}");
    let report = format!("/me/reports/{TUAN}");
    for (method, path, allow) in [
        (Method::GET, "/me/companion", "PUT"),
        (Method::POST, "/companions/suggestions", "GET, HEAD"),
        (Method::POST, "/companions/search?q=an", "GET, HEAD"),
        (Method::POST, "/me/blocks", "GET, HEAD"),
        (Method::GET, minh.as_str(), "PUT, DELETE"),
        (Method::DELETE, report.as_str(), "PUT"),
    ] {
        let res = send(&app, method, path, LINH, None).await;
        assert_problem(&res, ProblemType::MethodNotAllowed);
        assert_eq!(res.headers["allow"], allow);
    }
}

#[tokio::test]
async fn s2_a_malformed_user_id_is_validation_everywhere() {
    let app = app();
    let simple = TUAN.simple().to_string();
    let braced = TUAN.braced().to_string();
    let urn = TUAN.urn().to_string();
    for id in ["nope", simple.as_str(), braced.as_str(), urn.as_str()] {
        for (method, path, body) in [
            (Method::PUT, format!("/me/blocks/{id}"), None),
            (Method::DELETE, format!("/me/blocks/{id}"), None),
            (
                Method::PUT,
                format!("/me/reports/{id}"),
                Some(json!({ "reason": "spam" })),
            ),
        ] {
            let res = send(&app, method, &path, LINH, body).await;
            assert_problem(&res, ProblemType::Validation);
            assert_eq!(pointers(&res), [""]);
        }
    }
}

#[tokio::test]
async fn s2_the_caller_cannot_block_or_report_themselves() {
    let app = app();
    let block = format!("/me/blocks/{LINH}");
    for method in [Method::PUT, Method::DELETE] {
        let res = send(&app, method, &block, LINH, None).await;
        assert_problem(&res, ProblemType::Validation);
    }
    // 3. comes before 4.: no Content-Type, still `validation`.
    let req = Request::put(format!("/me/reports/{LINH}"))
        .header("authorization", format!("Bearer {}", token(LINH)))
        .body(Body::from("not json"))
        .unwrap();
    let res = send_raw(&app, req).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), [""]);
}

#[tokio::test]
async fn s2_body_checks_run_in_order_content_type_size_json_fields() {
    let app = app();
    let report = format!("/me/reports/{TUAN}");
    for path in ["/me/companion", report.as_str()] {
        let put = |content_type: Option<&str>, body: String| {
            let mut b =
                Request::put(path).header("authorization", format!("Bearer {}", token(LINH)));
            if let Some(ct) = content_type {
                b = b.header("content-type", ct);
            }
            b.body(Body::from(body)).unwrap()
        };
        // 4. Content-Type comes before the size and the JSON.
        let res = send_raw(&app, put(None, "x".repeat(20_000))).await;
        assert_problem(&res, ProblemType::UnsupportedMediaType);
        let res = send_raw(&app, put(Some("text/plain"), "{}".into())).await;
        assert_problem(&res, ProblemType::UnsupportedMediaType);
        // 5. Size comes before the JSON.
        let res = send_raw(&app, put(Some("application/json"), "x".repeat(20_000))).await;
        assert_problem(&res, ProblemType::BodyTooLarge);
        // 6. JSON: an empty body is not JSON either.
        let res = send_raw(&app, put(Some("application/json"), "".into())).await;
        assert_problem(&res, ProblemType::InvalidJson);
        let res = send_raw(
            &app,
            put(Some("Application/JSON; charset=utf-8"), "[]".into()),
        )
        .await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), [""]);
    }
}

#[tokio::test]
async fn s2_503_when_no_database_is_configured() {
    // The default store is the Postgres one, and `Db::disabled()` has no pool.
    let state = AppState::new(Db::disabled()).with_auth(JwtVerifier::new(Some(SECRET)));
    let app = build_app(&config(), state);
    let res = send(&app, Method::GET, "/companions/suggestions", LINH, None).await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
    let res = send(&app, Method::GET, "/companions/search?q=an", LINH, None).await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
    let res = send(&app, Method::GET, "/me/blocks", LINH, None).await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
    let res = send(
        &app,
        Method::PUT,
        "/me/companion",
        LINH,
        Some(json!({ "isPublic": true })),
    )
    .await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
}

#[tokio::test]
async fn s2_500_never_shows_the_internal_error() {
    let app = app_with(Arc::new(Broken));
    let block = format!("/me/blocks/{TUAN}");
    let report = format!("/me/reports/{TUAN}");
    for (method, path, body) in [
        (
            Method::PUT,
            "/me/companion",
            Some(json!({ "isPublic": true })),
        ),
        (Method::GET, "/companions/suggestions", None),
        (Method::GET, "/me/blocks", None),
        (Method::PUT, block.as_str(), None),
        (Method::DELETE, block.as_str(), None),
        (
            Method::PUT,
            report.as_str(),
            Some(json!({ "reason": "spam" })),
        ),
    ] {
        let res = send(&app, method, path, LINH, body).await;
        assert_problem(&res, ProblemType::Internal);
        assert!(!res.json.to_string().contains("boom"));
    }
}

// ---------- section 4.1: going public ----------

#[tokio::test]
async fn s4_1_going_public_needs_a_travel_profile() {
    let app = app();
    let res = send(
        &app,
        Method::PUT,
        "/me/companion",
        KHOA,
        Some(json!({ "isPublic": true })),
    )
    .await;
    assert_problem(&res, ProblemType::ProfileNotFound);
    assert_eq!(
        suggestions(&app, KHOA).await["state"],
        "needs-travel-profile"
    );
}

#[tokio::test]
async fn s4_1_is_public_is_set_and_answered() {
    let app = app();
    for value in [true, true, false] {
        let res = send(
            &app,
            Method::PUT,
            "/me/companion",
            LINH,
            Some(json!({ "isPublic": value, "userId": TUAN })),
        )
        .await;
        assert_eq!(res.status, StatusCode::OK);
        assert_eq!(res.json, json!({ "isPublic": value }));
    }
}

#[tokio::test]
async fn s4_1_is_public_must_be_a_boolean() {
    let app = app();
    for body in [
        json!({}),
        json!({ "isPublic": "true" }),
        json!({ "isPublic": 1 }),
    ] {
        let res = send(&app, Method::PUT, "/me/companion", LINH, Some(body)).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["/isPublic"]);
    }
    assert_eq!(suggestions(&app, LINH).await["state"], "not-public");
}

// ---------- section 4.2: suggestions ----------

#[tokio::test]
async fn s4_2_states_before_going_public() {
    let app = app();
    assert_eq!(
        suggestions(&app, KHOA).await,
        json!({ "state": "needs-travel-profile", "isPublic": false, "items": [], "scoredBy": null })
    );
    // Others are public, but the caller is not: nothing is shown.
    go_public(&app, TUAN, true).await;
    assert_eq!(
        suggestions(&app, LINH).await,
        json!({ "state": "not-public", "isPublic": false, "items": [], "scoredBy": null })
    );
}

#[tokio::test]
async fn s4_2_only_public_users_are_suggested_and_scored_by_the_rules_without_a_model() {
    let app = app();
    go_public(&app, LINH, true).await;
    let body = suggestions(&app, LINH).await;
    assert_eq!(body["state"], "ok");
    assert_eq!(body["isPublic"], true);
    assert_eq!(body["items"], json!([]));
    assert_eq!(body["scoredBy"], Value::Null);

    go_public(&app, TUAN, true).await;
    go_public(&app, AN, true).await;
    let body = suggestions(&app, LINH).await;
    assert_eq!(body["scoredBy"], "rules");
    assert_eq!(suggested_ids(&body), [TUAN.to_string(), AN.to_string()]);
    // Tuấn: 2 of 3 interests (40), same pace (15), same budget (15), Sunday (10).
    assert_eq!(
        body["items"][0],
        json!({
            "userId": TUAN,
            "displayName": "Tuấn",
            "bio": "Mê cà phê phố cũ",
            "avatarPath": null,
            "score": 80,
            "sharedInterests": ["culture", "cafe"],
            "pace": "moderate",
            "dailyBudget": "300k_500k",
            "reasons": ["interests", "pace", "budget", "free_times"]
        })
    );
    // An: no shared interest, neighbouring pace (7) without a reason.
    assert_eq!(body["items"][1]["score"], 7);
    assert_eq!(body["items"][1]["reasons"], json!([]));
}

#[tokio::test]
async fn s4_2_going_private_hides_the_user_at_once() {
    let app = app();
    for user in [LINH, TUAN] {
        go_public(&app, user, true).await;
    }
    assert_eq!(
        suggested_ids(&suggestions(&app, LINH).await),
        [TUAN.to_string()]
    );
    go_public(&app, TUAN, false).await;
    assert!(suggested_ids(&suggestions(&app, LINH).await).is_empty());
    assert_eq!(suggestions(&app, TUAN).await["state"], "not-public");
}

#[tokio::test]
async fn s4_2_a_block_hides_both_ways_and_unblocking_shows_again() {
    let app = app();
    for user in [LINH, TUAN, AN] {
        go_public(&app, user, true).await;
    }
    let res = send(&app, Method::PUT, &format!("/me/blocks/{TUAN}"), LINH, None).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(
        suggested_ids(&suggestions(&app, LINH).await),
        [AN.to_string()]
    );
    assert_eq!(
        suggested_ids(&suggestions(&app, TUAN).await),
        [AN.to_string()]
    );
    // Tuấn cannot see that Linh blocked him.
    let res = send(&app, Method::GET, "/me/blocks", TUAN, None).await;
    assert_eq!(res.json, json!({ "items": [] }));

    let res = send(
        &app,
        Method::DELETE,
        &format!("/me/blocks/{TUAN}"),
        LINH,
        None,
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert!(suggested_ids(&suggestions(&app, TUAN).await).contains(&LINH.to_string()));
}

#[tokio::test]
async fn s5_the_model_scores_from_codes_only() {
    let model = Recording::new(vec![json!({
        "scores": [{ "id": "c1", "score": 35 }, { "id": "c2", "score": 250 }, { "id": "c7", "score": 1 }]
    })]);
    let store = store();
    let app = build_app(&config(), state_with(store).with_model(model.clone()));
    for user in [LINH, TUAN, AN] {
        go_public(&app, user, true).await;
    }
    let body = suggestions(&app, LINH).await;
    assert_eq!(model.calls(), 1);
    assert_eq!(body["scoredBy"], "model");
    // c1 is Tuấn (best rule score), c2 is An; the model's 250 is clamped to 100 and ranks first.
    assert_eq!(suggested_ids(&body), [AN.to_string(), TUAN.to_string()]);
    assert_eq!(body["items"][0]["score"], 100);
    assert_eq!(body["items"][1]["score"], 35);
    // Reasons stay the code's, whatever the model said.
    assert_eq!(
        body["items"][1]["reasons"],
        json!(["interests", "pace", "budget", "free_times"])
    );

    let sent = model.seen_text();
    assert!(
        sent.contains("c1 | culture,cafe | moderate | 300k_500k | sunday"),
        "{sent}"
    );
    for secret in [
        "Linh",
        "Tuấn",
        "An |",
        "Mê cà phê",
        "Thích bảo tàng",
        &LINH.to_string(),
        &TUAN.to_string(),
        &AN.to_string(),
    ] {
        assert!(!sent.contains(secret), "`{secret}` reached the model");
    }
}

#[tokio::test]
async fn s5_a_failing_or_incomplete_model_falls_back_to_the_rules() {
    let incomplete = Recording::new(vec![json!({ "scores": [{ "id": "c1", "score": 90 }] })]);
    let models: [Arc<dyn ChatModel>; 3] = [
        Arc::new(Failing),
        incomplete,
        Recording::new(vec![json!("I cannot help with that")]),
    ];
    for model in models {
        let app = build_app(&config(), state_with(store()).with_model(model));
        for user in [LINH, TUAN, AN] {
            go_public(&app, user, true).await;
        }
        let body = suggestions(&app, LINH).await;
        assert_eq!(body["scoredBy"], "rules");
        assert_eq!(body["items"][0]["score"], 80);
        assert_eq!(body["items"][1]["score"], 7);
    }
}

#[tokio::test(start_paused = true)]
async fn s5_a_model_that_never_answers_falls_back_to_the_rules_after_15_seconds() {
    let model = Arc::new(Silent::default());
    let app = build_app(&config(), state_with(store()).with_model(model.clone()));
    for user in [LINH, TUAN, AN] {
        go_public(&app, user, true).await;
    }
    let started = tokio::time::Instant::now();
    let body = suggestions(&app, LINH).await;
    assert_eq!(started.elapsed(), Duration::from_secs(15));
    assert_eq!(*model.calls.lock().unwrap(), 1);
    assert_eq!(body["scoredBy"], "rules");
    assert_eq!(body["items"][0]["score"], 80);
    assert_eq!(body["items"][1]["score"], 7);
}

#[tokio::test]
async fn s5_no_candidate_means_no_model_call() {
    let model = Recording::new(vec![]);
    let app = build_app(&config(), state_with(store()).with_model(model.clone()));
    go_public(&app, LINH, true).await;
    let body = suggestions(&app, LINH).await;
    assert_eq!(body["scoredBy"], Value::Null);
    assert_eq!(model.calls(), 0);
}

#[tokio::test]
async fn s5_5_the_same_candidates_reuse_the_model_scores() {
    let model = Recording::new(vec![
        json!({ "scores": [{ "id": "c1", "score": 35 }, { "id": "c2", "score": 90 }] }),
        json!({ "scores": [{ "id": "c1", "score": 55 }] }),
    ]);
    let app = build_app(&config(), state_with(store()).with_model(model.clone()));
    for user in [LINH, TUAN, AN] {
        go_public(&app, user, true).await;
    }
    let first = suggestions(&app, LINH).await;
    let second = suggestions(&app, LINH).await;
    assert_eq!(model.calls(), 1);
    assert_eq!(second, first);
    assert_eq!(second["scoredBy"], "model");

    // A block changes the candidates: the model is asked again.
    let res = send(&app, Method::PUT, &format!("/me/blocks/{AN}"), LINH, None).await;
    assert_eq!(res.status, StatusCode::OK);
    let body = suggestions(&app, LINH).await;
    assert_eq!(model.calls(), 2);
    assert_eq!(body["scoredBy"], "model");
    assert_eq!(suggested_ids(&body), [TUAN.to_string()]);
    assert_eq!(body["items"][0]["score"], 55);
}

#[tokio::test(start_paused = true)]
async fn s5_5_reused_scores_expire_after_ten_minutes() {
    let answer = json!({ "scores": [{ "id": "c1", "score": 35 }, { "id": "c2", "score": 90 }] });
    let model = Recording::new(vec![answer.clone(), answer]);
    let app = build_app(&config(), state_with(store()).with_model(model.clone()));
    for user in [LINH, TUAN, AN] {
        go_public(&app, user, true).await;
    }
    suggestions(&app, LINH).await;
    tokio::time::advance(Duration::from_secs(9 * 60)).await;
    suggestions(&app, LINH).await;
    assert_eq!(model.calls(), 1);
    tokio::time::advance(Duration::from_secs(60)).await;
    suggestions(&app, LINH).await;
    assert_eq!(model.calls(), 2);
}

#[tokio::test]
async fn s5_5_scores_are_reused_per_caller_and_a_fallback_is_not_reused() {
    let model = Recording::new(vec![
        json!("I cannot help with that"),
        json!({ "scores": [{ "id": "c1", "score": 35 }, { "id": "c2", "score": 90 }] }),
        json!({ "scores": [{ "id": "c1", "score": 20 }, { "id": "c2", "score": 10 }] }),
    ]);
    let app = build_app(&config(), state_with(store()).with_model(model.clone()));
    for user in [LINH, TUAN, AN] {
        go_public(&app, user, true).await;
    }
    assert_eq!(suggestions(&app, LINH).await["scoredBy"], "rules");
    assert_eq!(suggestions(&app, LINH).await["scoredBy"], "model");
    assert_eq!(suggestions(&app, TUAN).await["scoredBy"], "model");
    assert_eq!(model.calls(), 3);
}

#[tokio::test]
async fn s4_2_head_does_not_call_the_model() {
    let model = Recording::new(vec![]);
    let app = build_app(&config(), state_with(store()).with_model(model.clone()));
    for user in [LINH, TUAN, AN] {
        go_public(&app, user, true).await;
    }
    let res = send(&app, Method::HEAD, "/companions/suggestions", LINH, None).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(model.calls(), 0);
}

// ---------- sections 4.3, 4.4: blocks ----------

#[tokio::test]
async fn s4_4_blocking_is_idempotent_and_listed_newest_first() {
    let app = app();
    let first = send(&app, Method::PUT, &format!("/me/blocks/{TUAN}"), LINH, None).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.json["userId"], TUAN.to_string());
    assert_eq!(first.json["displayName"], "Tuấn");
    let again = send(&app, Method::PUT, &format!("/me/blocks/{TUAN}"), LINH, None).await;
    assert_eq!(again.json, first.json, "blocking again keeps blockedAt");
    send(&app, Method::PUT, &format!("/me/blocks/{KHOA}"), LINH, None).await;

    let list = send(&app, Method::GET, "/me/blocks", LINH, None).await;
    assert_eq!(list.status, StatusCode::OK);
    let ids: Vec<&str> = list.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["userId"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [KHOA.to_string(), TUAN.to_string()]);
    assert!(
        list.json["items"][0]["blockedAt"]
            .as_str()
            .unwrap()
            .ends_with('Z')
    );
}

#[tokio::test]
async fn s4_4_blocking_an_unknown_account_is_profile_not_found() {
    let app = app();
    let res = send(
        &app,
        Method::PUT,
        &format!("/me/blocks/{NOBODY}"),
        LINH,
        None,
    )
    .await;
    assert_problem(&res, ProblemType::ProfileNotFound);
    let res = send(
        &app,
        Method::PUT,
        &format!("/me/blocks/{TUAN}"),
        NOBODY,
        None,
    )
    .await;
    assert_problem(&res, ProblemType::ProfileNotFound);
}

#[tokio::test]
async fn s4_4_unblocking_is_always_204() {
    let app = app();
    for target in [TUAN, NOBODY] {
        let res = send(
            &app,
            Method::DELETE,
            &format!("/me/blocks/{target}"),
            LINH,
            None,
        )
        .await;
        assert_eq!(res.status, StatusCode::NO_CONTENT);
        assert_eq!(res.json, Value::Null);
    }
}

// ---------- section 4.5: reports ----------

#[tokio::test]
async fn s4_5_a_report_is_stored_once_and_replaced_on_a_second_report() {
    let store = store();
    let app = app_with(store.clone());
    let path = format!("/me/reports/{TUAN}");
    let first = send(
        &app,
        Method::PUT,
        &path,
        LINH,
        Some(json!({ "reason": "spam", "detail": "  Gửi link lạ  " })),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.json);
    assert_eq!(first.json["userId"], TUAN.to_string());
    assert_eq!(first.json["reason"], "spam");
    assert_eq!(first.json["detail"], "Gửi link lạ");

    let second = send(
        &app,
        Method::PUT,
        &path,
        LINH,
        Some(json!({ "reason": "fake_profile" })),
    )
    .await;
    assert_eq!(second.json["reason"], "fake_profile");
    assert_eq!(second.json["detail"], Value::Null);
    assert!(second.json["updatedAt"].as_str() > first.json["updatedAt"].as_str());

    let stored = store.report_of(LINH, TUAN).unwrap();
    assert_eq!(stored.reason, ReportReason::FakeProfile);
    // A report does not block.
    let blocks = send(&app, Method::GET, "/me/blocks", LINH, None).await;
    assert_eq!(blocks.json, json!({ "items": [] }));
}

#[tokio::test]
async fn s4_5_every_broken_field_is_reported_at_once() {
    let app = app();
    let res = send(
        &app,
        Method::PUT,
        &format!("/me/reports/{TUAN}"),
        LINH,
        Some(json!({ "reason": "rude", "detail": "x".repeat(501) })),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/reason", "/detail"]);
    let res = send(
        &app,
        Method::PUT,
        &format!("/me/reports/{TUAN}"),
        LINH,
        Some(json!({ "reason": "spam", "detail": "a\u{0}b" })),
    )
    .await;
    assert_eq!(pointers(&res), ["/detail"]);
}

#[tokio::test]
async fn s4_5_fields_come_before_the_account_lookup() {
    let app = app();
    let path = format!("/me/reports/{NOBODY}");
    let res = send(&app, Method::PUT, &path, LINH, Some(json!({}))).await;
    assert_problem(&res, ProblemType::Validation);
    let res = send(
        &app,
        Method::PUT,
        &path,
        LINH,
        Some(json!({ "reason": "other" })),
    )
    .await;
    assert_problem(&res, ProblemType::ProfileNotFound);
}

// ---------- section 4.6: search ----------

async fn search(app: &Router, user: Uuid, query: &str) -> Res {
    let path = format!("/companions/search{query}");
    send(app, Method::GET, &path, user, None).await
}

/// The names found for `q` (already percent-encoded), in the answer's order.
async fn found(app: &Router, user: Uuid, q: &str) -> Vec<String> {
    let res = search(app, user, &format!("?q={q}")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["state"], "ok");
    res.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["displayName"].as_str().unwrap().to_string())
        .collect()
}

/// `store()` plus these public people, with Linh public too.
async fn app_with_names(names: &[&str]) -> (Router, Arc<InMemoryCompanionStore>) {
    let store = store();
    let app = app_with(store.clone());
    go_public(&app, LINH, true).await;
    for (i, name) in names.iter().enumerate() {
        let id = person(i);
        store.insert_account(id, name, None);
        store.insert_travel_profile(id, &["cafe"], None, None, &[]);
        go_public(&app, id, true).await;
    }
    (app, store)
}

fn person(i: usize) -> Uuid {
    Uuid::from_u128(0x7000 + i as u128)
}

#[tokio::test]
async fn s4_6_401_comes_before_a_bad_query() {
    let req = Request::get("/companions/search")
        .body(Body::empty())
        .unwrap();
    assert_problem(&send_raw(&app(), req).await, ProblemType::Unauthenticated);
}

#[tokio::test]
async fn s4_6_a_bad_q_is_validation_before_anything_is_read() {
    // The store fails every call, so a 400 proves `q` was refused first.
    let app = app_with(Arc::new(Broken));
    let long = format!("?q={}", "a".repeat(41));
    for query in [
        "",
        "?q=",
        "?q=a",
        "?q=%20%20a%20",
        "?name=tuan",
        long.as_str(),
        "?q=a%00b",
        "?q=a%0Ab",
        // The last value counts.
        "?q=tuan&q=a",
    ] {
        let res = search(&app, LINH, query).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["?q"], "{query}");
    }
    let res = search(&app, LINH, "?q=a&q=tuan").await;
    assert_problem(&res, ProblemType::Internal);
    assert!(!res.json.to_string().contains("boom"));
}

#[tokio::test]
async fn s4_6_q_is_counted_in_code_points() {
    let (app, _) = app_with_names(&["Ấn"]).await;
    assert_eq!(found(&app, LINH, "%E1%BA%A5n").await, ["Ấn"]);
    // 40 letters of three bytes each are still 40 characters.
    let q = "%E1%BA%A5".repeat(40);
    assert!(found(&app, LINH, &q).await.is_empty());
}

#[tokio::test]
async fn s4_6_states_before_going_public() {
    let app = app();
    go_public(&app, TUAN, true).await;
    for (user, state) in [(KHOA, "needs-travel-profile"), (LINH, "not-public")] {
        let res = search(&app, user, "?q=tuan").await;
        assert_eq!(res.status, StatusCode::OK);
        assert_eq!(
            res.json,
            json!({ "state": state, "isPublic": false, "items": [], "hasMore": false })
        );
    }
}

#[tokio::test]
async fn s4_6_a_match_has_what_is_shared_but_no_score_and_no_model_call() {
    let model = Recording::new(vec![]);
    let app = build_app(&config(), state_with(store()).with_model(model.clone()));
    for user in [LINH, TUAN] {
        go_public(&app, user, true).await;
    }
    let res = search(&app, LINH, "?q=tuan").await;
    assert_eq!(
        res.json,
        json!({
            "state": "ok",
            "isPublic": true,
            "items": [{
                "userId": TUAN,
                "displayName": "Tuấn",
                "bio": "Mê cà phê phố cũ",
                "avatarPath": null,
                "sharedInterests": ["culture", "cafe"],
                "pace": "moderate",
                "dailyBudget": "300k_500k",
                "reasons": ["interests", "pace", "budget", "free_times"]
            }],
            "hasMore": false
        })
    );
    assert_eq!(model.calls(), 0);
}

#[tokio::test]
async fn s4_6_names_match_without_marks_or_case_and_need_every_word() {
    let (app, _) = app_with_names(&["Đặng Tuấn Kiệt", "Tuấn Anh", "100% Vui"]).await;
    // "tuấn kiệt", "KIET tuan", "dang", "đặng"
    for q in [
        "tu%E1%BA%A5n+ki%E1%BB%87t",
        "KIET++tuan",
        "dang",
        "%C4%91%E1%BA%B7ng",
    ] {
        assert_eq!(found(&app, LINH, q).await, ["Đặng Tuấn Kiệt"], "{q}");
    }
    assert!(found(&app, LINH, "tuan+minh").await.is_empty());
    // `%` and `_` stand for themselves.
    assert_eq!(found(&app, LINH, "0%25").await, ["100% Vui"]);
    assert!(found(&app, LINH, "%25%25").await.is_empty());
    assert!(found(&app, LINH, "tu_n").await.is_empty());
    // Only combining marks: valid, and matches no one.
    assert!(found(&app, LINH, "%CC%80%CC%81").await.is_empty());
}

#[tokio::test]
async fn s4_6_whitespace_is_collapsed_in_q_and_in_names() {
    let (app, _) = app_with_names(&["An Minh Tú", " Minh \u{a0} Tú"]).await;
    // One space, two spaces, a no-break space, an ideographic space.
    for q in [
        "minh+tu",
        "minh++tu",
        "minh%C2%A0tu",
        "%C2%A0minh%E3%80%80tu",
    ] {
        assert_eq!(
            found(&app, LINH, q).await,
            [" Minh \u{a0} Tú", "An Minh Tú"],
            "{q}"
        );
    }
}

#[tokio::test]
async fn s4_6_a_name_starting_with_q_comes_first() {
    let (app, _) = app_with_names(&["Bảo Minh", "Minh Tú", "Minh Anh", "Minh Anh"]).await;
    let res = search(&app, LINH, "?q=minh").await;
    assert_eq!(
        suggested_ids(&res.json),
        [person(2), person(3), person(1), person(0)].map(|id| id.to_string())
    );
}

#[tokio::test]
async fn s4_6_private_hidden_blocked_and_own_accounts_are_not_found() {
    let (app, store) = app_with_names(&["Minh Một", "Minh Hai", "Minh Ba", "Minh Bốn"]).await;
    store.insert_account(LINH, "Minh Linh", None);
    assert_eq!(found(&app, LINH, "minh").await.len(), 4);

    go_public(&app, person(0), false).await;
    store.set_hidden_from_companions(person(1), true);
    for (blocker, blocked) in [(LINH, person(2)), (person(3), LINH)] {
        let path = format!("/me/blocks/{blocked}");
        let res = send(&app, Method::PUT, &path, blocker, None).await;
        assert_eq!(res.status, StatusCode::OK);
    }
    assert!(found(&app, LINH, "minh").await.is_empty());
    // Neither side of a block finds the other; a hidden user still searches.
    for user in [person(2), person(3)] {
        let names = found(&app, user, "minh+linh").await;
        assert!(names.is_empty(), "{user} found {names:?}");
    }
    assert_eq!(found(&app, person(1), "minh+linh").await, ["Minh Linh"]);
}

#[tokio::test]
async fn s4_6_finds_someone_outside_the_suggestions() {
    let names: Vec<String> = (0..25).map(|i| format!("Bạn {i:02}")).collect();
    let mut names: Vec<&str> = names.iter().map(String::as_str).collect();
    names.push("Zung");
    let (app, store) = app_with_names(&names).await;
    let zung = person(25);
    // Nothing in common with Linh, unlike the other 25.
    store.insert_travel_profile(zung, &["nightlife"], None, None, &[]);
    go_public(&app, zung, true).await;

    assert!(!suggested_ids(&suggestions(&app, LINH).await).contains(&zung.to_string()));
    assert_eq!(found(&app, LINH, "zung").await, ["Zung"]);
}

#[tokio::test]
async fn s4_6_at_most_20_people_and_has_more_tells_the_rest() {
    let names: Vec<String> = (0..21).map(|i| format!("Bạn {i:02}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (app, _) = app_with_names(&names).await;
    let res = search(&app, LINH, "?q=ban").await;
    assert_eq!(suggested_ids(&res.json).len(), 20);
    assert_eq!(res.json["hasMore"], true);

    go_public(&app, person(0), false).await;
    let res = search(&app, LINH, "?q=ban").await;
    assert_eq!(suggested_ids(&res.json).len(), 20);
    assert_eq!(res.json["hasMore"], false);
}
