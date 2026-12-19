//! Contract tests for direct messages, following docs/contract/messages.md. Section numbers in
//! the test names point at that file. Data lives in `InMemoryMessageStore` and tokens are checked
//! against a fixed secret: these tests reach no network, no database and no model.

use std::sync::{Arc, OnceLock};

use atp_api::{
    AppState,
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::Config,
    db::Db,
    messages::{
        model::{Conversation, Message, Thread},
        store::{InMemoryMessageStore, MessageStore, StoreError, StoreFuture},
    },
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

const SECRET: &str = "messages-contract-test-secret-not-a-real-one";

const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const TUAN: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666);
const AN: Uuid = Uuid::from_u128(0x1a2b_3c4d_5e6f_4a1b_8c2d_3e4f_5a6b_7c8d);
/// An account that is not public.
const KHOA: Uuid = Uuid::from_u128(0x2222_3333_4444_4555_8666_7777_8888_9999);
/// A valid token whose account has no `profiles` row.
const NOBODY: Uuid = Uuid::from_u128(0x99);

/// Linh's trip with Linh and An, link still valid.
const TRIP: Uuid = Uuid::from_u128(0x7a3e_9c10_55b2_4d7e_9f00_3c2b_1a0d_9e8f);
/// Tuấn's trip; Linh is not a member.
const OTHER_TRIP: Uuid = Uuid::from_u128(0x7a3e_9c10_55b2_4d7e_9f00_3c2b_1a0d_0001);
/// Linh's trip whose link has expired.
const EXPIRED_TRIP: Uuid = Uuid::from_u128(0x7a3e_9c10_55b2_4d7e_9f00_3c2b_1a0d_0002);
/// Linh's trip with 8 members.
const FULL_TRIP: Uuid = Uuid::from_u128(0x7a3e_9c10_55b2_4d7e_9f00_3c2b_1a0d_0003);

const TOKEN: &str = "q8Zf3k1Lw0bXv9TnR2mYc7HsD4aJ6uPe5GiKoN1tQxE";

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

/// Linh, Tuấn and An are public; Khoa is not.
fn store() -> Arc<InMemoryMessageStore> {
    let store = InMemoryMessageStore::default();
    store.insert_account(LINH, "Linh");
    store.insert_account(TUAN, "Tuấn");
    store.insert_account(AN, "An");
    store.insert_account(KHOA, "Khoa");
    for user in [LINH, TUAN, AN] {
        store.set_public(user, true);
    }
    store.insert_trip(TRIP, "Cuối tuần Sài Gòn", TOKEN, false, &[LINH, AN]);
    store.insert_trip(OTHER_TRIP, "Nhóm của Tuấn", TOKEN, false, &[TUAN]);
    store.insert_trip(EXPIRED_TRIP, "Đà Lạt", TOKEN, true, &[LINH]);
    let mut eight = vec![LINH];
    eight.extend((1..8).map(|n| Uuid::from_u128(0x1000 + n)));
    store.insert_trip(FULL_TRIP, "Đông vui", TOKEN, false, &eight);
    Arc::new(store)
}

fn state_with(store: Arc<dyn MessageStore>) -> AppState {
    AppState::new(Db::disabled())
        .with_messages(store)
        .with_auth(JwtVerifier::new(Some(SECRET)))
}

fn app_with(store: Arc<dyn MessageStore>) -> Router {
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

/// A store whose every call fails the way an unforeseen database error does.
struct Broken;

impl MessageStore for Broken {
    fn conversations(&self, _: Uuid) -> StoreFuture<'_, Vec<Conversation>> {
        Box::pin(async { Err(StoreError::Internal("boom: select * from secret".into())) })
    }
    fn thread(&self, _: Uuid, _: Uuid, _: Option<i64>) -> StoreFuture<'_, Thread> {
        Box::pin(async { Err(StoreError::Internal("boom".into())) })
    }
    fn send_text(&self, _: Uuid, _: Uuid, _: String) -> StoreFuture<'_, Message> {
        Box::pin(async { Err(StoreError::Internal("boom".into())) })
    }
    fn send_invite(&self, _: Uuid, _: Uuid, _: Uuid) -> StoreFuture<'_, Message> {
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

async fn say(app: &Router, from: Uuid, to: Uuid, text: &str) -> Value {
    let res = send(
        app,
        Method::POST,
        &format!("/messages/{to}"),
        from,
        Some(json!({ "body": text })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    res.json
}

async fn read_thread(app: &Router, user: Uuid, other: Uuid) -> Value {
    let res = send(app, Method::GET, &format!("/messages/{other}"), user, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    res.json
}

async fn conversations(app: &Router, user: Uuid) -> Value {
    let res = send(app, Method::GET, "/messages", user, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    res.json
}

fn bodies(thread: &Value) -> Vec<String> {
    thread["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["body"].as_str().unwrap_or("").to_string())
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
            "/../../docs/contract/messages.md"
        );
        let doc = std::fs::read_to_string(path).expect("docs/contract/messages.md exists");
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
    let mut in_code: Vec<(String, u16, String)> = ProblemType::MESSAGES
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
    let thread = format!("/messages/{TUAN}");
    let invite = format!("/messages/{TUAN}/trip-invite");
    let calls = [
        (Method::GET, "/messages"),
        (Method::GET, thread.as_str()),
        (Method::POST, thread.as_str()),
        (Method::POST, invite.as_str()),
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
            let body = Body::from(json!({ "body": "chào", "tripId": TRIP }).to_string());
            let res = send_raw(&app, b.body(body).unwrap()).await;
            assert_problem(&res, ProblemType::Unauthenticated);
            assert_eq!(res.headers["www-authenticate"], "Bearer");
        }
    }
    assert!(store.stored().is_empty(), "a refused request wrote nothing");
}

#[tokio::test]
async fn s4_step1_401_comes_before_the_path_id_the_query_and_the_body() {
    let app = app();
    for req in [
        Request::get("/messages/not-a-uuid?before=x")
            .body(Body::empty())
            .unwrap(),
        Request::post("/messages/not-a-uuid")
            .body(Body::from("not json"))
            .unwrap(),
        Request::post("/messages/not-a-uuid/trip-invite")
            .body(Body::from("not json"))
            .unwrap(),
    ] {
        assert_problem(&send_raw(&app, req).await, ProblemType::Unauthenticated);
    }
}

#[tokio::test]
async fn s4_405_names_the_allowed_methods() {
    let app = app();
    let thread = format!("/messages/{TUAN}");
    let invite = format!("/messages/{TUAN}/trip-invite");
    for (method, path, allow) in [
        (Method::POST, "/messages", "GET, HEAD"),
        (Method::DELETE, "/messages", "GET, HEAD"),
        (Method::PUT, thread.as_str(), "GET, HEAD, POST"),
        (Method::DELETE, thread.as_str(), "GET, HEAD, POST"),
        (Method::GET, invite.as_str(), "POST"),
    ] {
        let res = send(&app, method, path, LINH, None).await;
        assert_problem(&res, ProblemType::MethodNotAllowed);
        assert_eq!(res.headers["allow"], allow);
    }
}

#[tokio::test]
async fn s4_step2_a_malformed_user_id_is_validation_everywhere() {
    let app = app();
    let simple = TUAN.simple().to_string();
    let braced = TUAN.braced().to_string();
    let urn = TUAN.urn().to_string();
    for id in ["nope", simple.as_str(), braced.as_str(), urn.as_str()] {
        for (method, path, body) in [
            (Method::GET, format!("/messages/{id}"), None),
            (
                Method::POST,
                format!("/messages/{id}"),
                Some(json!({ "body": "chào" })),
            ),
            (
                Method::POST,
                format!("/messages/{id}/trip-invite"),
                Some(json!({ "tripId": TRIP })),
            ),
        ] {
            let res = send(&app, method, &path, LINH, body).await;
            assert_problem(&res, ProblemType::Validation);
            assert_eq!(pointers(&res), [""]);
        }
    }
}

#[tokio::test]
async fn s4_step3_the_caller_cannot_message_themselves() {
    let app = app();
    for (method, path, body) in [
        (Method::GET, format!("/messages/{LINH}"), None),
        (
            Method::POST,
            format!("/messages/{LINH}"),
            Some(json!({ "body": "chào" })),
        ),
        (
            Method::POST,
            format!("/messages/{LINH}/trip-invite"),
            Some(json!({ "tripId": TRIP })),
        ),
    ] {
        let res = send(&app, method, &path, LINH, body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), [""]);
    }
}

#[tokio::test]
async fn s4_step2_the_path_id_is_checked_before_the_body() {
    let app = app();
    let req = Request::post("/messages/nope")
        .header("authorization", format!("Bearer {}", token(LINH)))
        .header("content-type", "text/plain")
        .body(Body::from("not json"))
        .unwrap();
    let res = send_raw(&app, req).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), [""]);
}

#[tokio::test]
async fn s4_step4_before_must_be_a_positive_integer() {
    let app = app();
    for bad in ["0", "-1", "abc", "1.5", "9007199254740992", "%2B1", ""] {
        let res = send(
            &app,
            Method::GET,
            &format!("/messages/{TUAN}?before={bad}"),
            LINH,
            None,
        )
        .await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["/before"], "before={bad}");
    }
    // Unknown parameters are ignored.
    let res = send(
        &app,
        Method::GET,
        &format!("/messages/{TUAN}?page=2"),
        LINH,
        None,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK);
}

#[tokio::test]
async fn s4_step4_before_is_checked_before_the_recipient() {
    let app = app();
    let res = send(
        &app,
        Method::GET,
        &format!("/messages/{KHOA}?before=x"),
        LINH,
        None,
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
}

#[tokio::test]
async fn s4_steps5_to_7_content_type_size_and_json_in_order() {
    let app = app();
    for path in [
        format!("/messages/{TUAN}"),
        format!("/messages/{TUAN}/trip-invite"),
    ] {
        let auth = format!("Bearer {}", token(LINH));
        // 5. Content-Type comes before the size.
        let big = "x".repeat(20_000);
        let req = Request::post(&path)
            .header("authorization", &auth)
            .header("content-type", "text/plain")
            .body(Body::from(big.clone()))
            .unwrap();
        assert_problem(
            &send_raw(&app, req).await,
            ProblemType::UnsupportedMediaType,
        );
        let req = Request::post(&path)
            .header("authorization", &auth)
            .body(Body::from("{}"))
            .unwrap();
        assert_problem(
            &send_raw(&app, req).await,
            ProblemType::UnsupportedMediaType,
        );
        // 6. Size comes before JSON.
        let req = Request::post(&path)
            .header("authorization", &auth)
            .header("content-type", "Application/JSON; charset=utf-8")
            .body(Body::from(big))
            .unwrap();
        assert_problem(&send_raw(&app, req).await, ProblemType::BodyTooLarge);
        // 7. JSON, then an object.
        for raw in ["", "{", "not json"] {
            let req = Request::post(&path)
                .header("authorization", &auth)
                .header("content-type", "application/json")
                .body(Body::from(raw))
                .unwrap();
            assert_problem(&send_raw(&app, req).await, ProblemType::InvalidJson);
        }
        for raw in ["[]", "\"chào\"", "null"] {
            let req = Request::post(&path)
                .header("authorization", &auth)
                .header("content-type", "application/json")
                .body(Body::from(raw))
                .unwrap();
            let res = send_raw(&app, req).await;
            assert_problem(&res, ProblemType::Validation);
            assert_eq!(pointers(&res), [""]);
        }
    }
}

#[tokio::test]
async fn s4_step8_body_rules_point_at_body() {
    let app = app();
    let over = "ạ".repeat(1001);
    for bad in [
        json!({}),
        json!({ "body": null }),
        json!({ "body": 5 }),
        json!({ "body": "   \n  " }),
        json!({ "body": over }),
        json!({ "body": "a\u{0}b" }),
        json!({ "body": "a\tb" }),
    ] {
        let res = send(
            &app,
            Method::POST,
            &format!("/messages/{TUAN}"),
            LINH,
            Some(bad.clone()),
        )
        .await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["/body"], "{bad}");
    }
}

#[tokio::test]
async fn s4_step8_trip_id_rules_point_at_trip_id() {
    let app = app();
    for bad in [
        json!({}),
        json!({ "tripId": null }),
        json!({ "tripId": 7 }),
        json!({ "tripId": TRIP.simple().to_string() }),
        json!({ "tripId": "nope" }),
    ] {
        let res = send(
            &app,
            Method::POST,
            &format!("/messages/{TUAN}/trip-invite"),
            LINH,
            Some(bad.clone()),
        )
        .await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["/tripId"], "{bad}");
    }
}

#[tokio::test]
async fn s4_step8_fields_are_checked_before_the_recipient() {
    let app = app();
    let res = send(
        &app,
        Method::POST,
        &format!("/messages/{KHOA}"),
        LINH,
        Some(json!({ "body": "" })),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
}

#[tokio::test]
async fn s4_step9_a_caller_without_a_profile_row_cannot_send() {
    let store = store();
    let app = app_with(store.clone());
    for (path, body) in [
        (format!("/messages/{TUAN}"), json!({ "body": "chào" })),
        (
            format!("/messages/{TUAN}/trip-invite"),
            json!({ "tripId": TRIP }),
        ),
    ] {
        let res = send(&app, Method::POST, &path, NOBODY, Some(body)).await;
        assert_problem(&res, ProblemType::ProfileNotFound);
    }
    assert!(store.stored().is_empty());
}

// ---------- section 1: who may message whom ----------

#[tokio::test]
async fn s1_recipient_not_found_is_the_same_for_every_reason() {
    let store = store();
    // Tuấn blocked Linh; Linh blocked An.
    store.block(TUAN, LINH);
    store.block(LINH, AN);
    let app = app_with(store.clone());
    let unknown = Uuid::from_u128(0xabc);
    let mut details = Vec::new();
    for other in [unknown, TUAN, AN, KHOA] {
        for (method, path, body) in [
            (Method::GET, format!("/messages/{other}"), None),
            (
                Method::POST,
                format!("/messages/{other}"),
                Some(json!({ "body": "chào" })),
            ),
            (
                Method::POST,
                format!("/messages/{other}/trip-invite"),
                Some(json!({ "tripId": TRIP })),
            ),
        ] {
            let res = send(&app, method, &path, LINH, body).await;
            assert_problem(&res, ProblemType::RecipientNotFound);
            details.push(res.json["detail"].clone());
        }
    }
    details.dedup();
    assert_eq!(
        details.len(),
        1,
        "one answer for no account, block and private"
    );
    assert!(store.stored().is_empty());
}

#[tokio::test]
async fn s1_two_public_users_may_start_a_conversation() {
    let app = app();
    let thread = read_thread(&app, LINH, TUAN).await;
    assert_eq!(thread["messages"], json!([]));
    assert_eq!(thread["hasMore"], false);
    assert_eq!(
        thread["user"],
        json!({ "userId": TUAN, "displayName": "Tuấn", "avatarPath": null })
    );
}

#[tokio::test]
async fn s1_an_existing_conversation_survives_going_private() {
    let store = store();
    let app = app_with(store.clone());
    say(&app, LINH, TUAN, "chào Tuấn").await;
    store.set_public(TUAN, false);
    store.set_public(LINH, false);
    say(&app, TUAN, LINH, "chào Linh").await;
    assert_eq!(
        bodies(&read_thread(&app, LINH, TUAN).await),
        ["chào Tuấn", "chào Linh"]
    );
}

#[tokio::test]
async fn s1_a_block_hides_the_conversation_for_both_and_unblocking_shows_it_again() {
    let store = store();
    let app = app_with(store.clone());
    say(&app, LINH, TUAN, "chào").await;
    store.block(TUAN, LINH);
    for (me, other) in [(LINH, TUAN), (TUAN, LINH)] {
        assert_eq!(conversations(&app, me).await["conversations"], json!([]));
        let res = send(&app, Method::GET, &format!("/messages/{other}"), me, None).await;
        assert_problem(&res, ProblemType::RecipientNotFound);
        let res = send(
            &app,
            Method::POST,
            &format!("/messages/{other}"),
            me,
            Some(json!({ "body": "còn đó không?" })),
        )
        .await;
        assert_problem(&res, ProblemType::RecipientNotFound);
    }
    assert_eq!(store.stored().len(), 1, "old messages are kept");
    store.unblock(TUAN, LINH);
    assert_eq!(bodies(&read_thread(&app, TUAN, LINH).await), ["chào"]);
}

// ---------- section 4.3: send ----------

#[tokio::test]
async fn s4_3_201_is_the_trimmed_message_marked_mine() {
    let app = app();
    let sent = say(&app, LINH, TUAN, "  Cuối tuần đi cà phê không?\n  ").await;
    let id = sent["id"].as_i64().unwrap();
    assert!(id >= 1);
    assert_eq!(
        sent,
        json!({
            "id": id,
            "senderId": LINH,
            "isMine": true,
            "kind": "text",
            "body": "Cuối tuần đi cà phê không?",
            "tripInvite": null,
            "createdAt": sent["createdAt"],
        })
    );
    let at = sent["createdAt"].as_str().unwrap();
    assert!(at.ends_with('Z') && at.len() == 24, "{at}");
}

#[tokio::test]
async fn s4_3_a_thousand_code_points_fit_and_newlines_are_kept() {
    let app = app();
    let max = "ạ".repeat(1000);
    assert_eq!(say(&app, LINH, TUAN, &max).await["body"], max.as_str());
    assert_eq!(say(&app, LINH, TUAN, "a\nb").await["body"], "a\nb");
}

#[tokio::test]
async fn s3_2_is_mine_depends_on_who_reads() {
    let app = app();
    say(&app, LINH, TUAN, "một").await;
    say(&app, TUAN, LINH, "hai").await;
    let mine: Vec<bool> = read_thread(&app, LINH, TUAN).await["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["isMine"].as_bool().unwrap())
        .collect();
    assert_eq!(mine, [true, false]);
    let theirs: Vec<bool> = read_thread(&app, TUAN, LINH).await["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["isMine"].as_bool().unwrap())
        .collect();
    assert_eq!(theirs, [false, true]);
}

// ---------- section 4.2: read ----------

#[tokio::test]
async fn s4_2_messages_are_oldest_first_and_page_with_before() {
    let app = app();
    for n in 1..=55 {
        say(&app, LINH, TUAN, &format!("tin {n}")).await;
    }
    // Another conversation in between does not leak in.
    say(&app, LINH, AN, "chào An").await;

    let first = read_thread(&app, TUAN, LINH).await;
    let page: Vec<String> = bodies(&first);
    assert_eq!(page.len(), 50);
    assert_eq!(page.first().unwrap(), "tin 6");
    assert_eq!(page.last().unwrap(), "tin 55");
    assert_eq!(first["hasMore"], true);

    let oldest = first["messages"][0]["id"].as_i64().unwrap();
    let res = send(
        &app,
        Method::GET,
        &format!("/messages/{LINH}?before={oldest}"),
        TUAN,
        None,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(
        bodies(&res.json),
        ["tin 1", "tin 2", "tin 3", "tin 4", "tin 5"]
    );
    assert_eq!(res.json["hasMore"], false);
}

#[tokio::test]
async fn s4_2_head_answers_without_a_body() {
    let app = app();
    let res = send(&app, Method::HEAD, &format!("/messages/{TUAN}"), LINH, None).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.json, Value::Null);
}

// ---------- section 4.1: conversations ----------

#[tokio::test]
async fn s4_1_one_entry_per_person_newest_first() {
    let app = app();
    assert_eq!(
        conversations(&app, LINH).await,
        json!({ "conversations": [] })
    );
    say(&app, LINH, TUAN, "chào Tuấn").await;
    say(&app, AN, LINH, "chào Linh").await;
    let last = say(&app, TUAN, LINH, "chào lại").await;

    let list = conversations(&app, LINH).await;
    let list = list["conversations"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(
        list[0]["user"],
        json!({ "userId": TUAN, "displayName": "Tuấn", "avatarPath": null })
    );
    assert_eq!(list[0]["lastMessage"]["id"], last["id"]);
    assert_eq!(list[0]["lastMessage"]["isMine"], false);
    assert_eq!(list[1]["user"]["userId"], json!(AN));

    // Tuấn sees only Linh.
    let tuan = conversations(&app, TUAN).await;
    assert_eq!(tuan["conversations"].as_array().unwrap().len(), 1);
    assert_eq!(tuan["conversations"][0]["lastMessage"]["isMine"], true);
}

// ---------- section 4.4: trip invite ----------

#[tokio::test]
async fn s4_4_201_copies_the_trip_name_and_token() {
    let app = app();
    let res = send(
        &app,
        Method::POST,
        &format!("/messages/{TUAN}/trip-invite"),
        LINH,
        Some(json!({ "tripId": TRIP, "tripName": "Giả", "token": "giả" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["kind"], "trip_invite");
    assert_eq!(res.json["body"], Value::Null);
    assert_eq!(res.json["isMine"], true);
    assert_eq!(
        res.json["tripInvite"],
        json!({ "tripId": TRIP, "tripName": "Cuối tuần Sài Gòn", "token": TOKEN })
    );
    // Tuấn sees it as an invite from Linh.
    let thread = read_thread(&app, TUAN, LINH).await;
    assert_eq!(thread["messages"][0]["isMine"], false);
    assert_eq!(thread["messages"][0]["tripInvite"]["token"], TOKEN);
}

#[tokio::test]
async fn s4_4_a_deleted_trip_keeps_the_snapshot_without_its_id() {
    let store = store();
    let app = app_with(store.clone());
    let res = send(
        &app,
        Method::POST,
        &format!("/messages/{TUAN}/trip-invite"),
        LINH,
        Some(json!({ "tripId": TRIP })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED);
    store.delete_trip(TRIP);
    let thread = read_thread(&app, TUAN, LINH).await;
    assert_eq!(
        thread["messages"][0]["tripInvite"],
        json!({ "tripId": null, "tripName": "Cuối tuần Sài Gòn", "token": TOKEN })
    );
}

#[tokio::test]
async fn s4_step11_trip_checks_in_order() {
    let store = store();
    let app = app_with(store.clone());
    let path = format!("/messages/{TUAN}/trip-invite");
    for (trip, kind) in [
        (Uuid::from_u128(0xdead), ProblemType::TripNotFound),
        (OTHER_TRIP, ProblemType::TripNotFound),
        (EXPIRED_TRIP, ProblemType::InviteExpired),
        (FULL_TRIP, ProblemType::TripFull),
    ] {
        let res = send(
            &app,
            Method::POST,
            &path,
            LINH,
            Some(json!({ "tripId": trip })),
        )
        .await;
        assert_problem(&res, kind);
    }
    assert!(store.stored().is_empty());
}

#[tokio::test]
async fn s4_step11_a_full_trip_still_invites_one_of_its_members() {
    let store = store();
    let mut eight = vec![LINH, TUAN];
    eight.extend((1..7).map(|n| Uuid::from_u128(0x2000 + n)));
    let full_with_tuan = Uuid::from_u128(0x7a3e_9c10_55b2_4d7e_9f00_3c2b_1a0d_0004);
    store.insert_trip(full_with_tuan, "Đủ người", TOKEN, false, &eight);
    let app = app_with(store.clone());
    let res = send(
        &app,
        Method::POST,
        &format!("/messages/{TUAN}/trip-invite"),
        LINH,
        Some(json!({ "tripId": full_with_tuan })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["tripInvite"]["tripName"], "Đủ người");
}

#[tokio::test]
async fn s4_step10_the_recipient_is_checked_before_the_trip() {
    let app = app();
    let res = send(
        &app,
        Method::POST,
        &format!("/messages/{KHOA}/trip-invite"),
        LINH,
        Some(json!({ "tripId": OTHER_TRIP })),
    )
    .await;
    assert_problem(&res, ProblemType::RecipientNotFound);
}

// ---------- server faults ----------

#[tokio::test]
async fn s2_a_store_fault_is_500_without_its_text() {
    let app = app_with(Arc::new(Broken));
    for (method, path, body) in [
        (Method::GET, "/messages".to_string(), None),
        (Method::GET, format!("/messages/{TUAN}"), None),
        (
            Method::POST,
            format!("/messages/{TUAN}"),
            Some(json!({ "body": "chào" })),
        ),
        (
            Method::POST,
            format!("/messages/{TUAN}/trip-invite"),
            Some(json!({ "tripId": TRIP })),
        ),
    ] {
        let res = send(&app, method, &path, LINH, body).await;
        assert_problem(&res, ProblemType::Internal);
        assert!(!res.json.to_string().contains("secret"));
        assert!(!res.json.to_string().contains("boom"));
    }
}

#[tokio::test]
async fn s2_no_database_is_503() {
    let app = build_app(
        &config(),
        AppState::new(Db::disabled()).with_auth(JwtVerifier::new(Some(SECRET))),
    );
    let res = send(&app, Method::GET, "/messages", LINH, None).await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
}
