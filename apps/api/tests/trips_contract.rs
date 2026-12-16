//! Contract tests for `/trips`, following docs/contract/trips.md. Section numbers in the test
//! names point at that file. Trips live in `InMemoryTripStore` with a clock the tests move, and
//! tokens are checked against a fixed secret: these tests reach no network. The Postgres
//! permissions themselves are tested by pgTAP (`supabase/tests/database/trips_rls.test.sql`).

use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicI64, Ordering},
};

use atp_api::{
    AppState,
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::Config,
    db::Db,
    problem::{ProblemType, TYPE_BASE},
    trips::store::InMemoryTripStore,
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode},
};
use chrono::{Duration, TimeZone, Utc};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "trips-contract-test-secret-not-a-real-one";

const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const AN: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666);
const BINH: Uuid = Uuid::from_u128(0x1c8f_2e3d_2222_4333_9444_a555_6666_7777);
/// LINH's `profiles.avatar_path`; the other accounts have no picture.
const LINH_AVATAR: &str =
    "6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22/7c9e6679-7425-40de-944b-e07fc1f90ae7.jpg";
/// A valid token whose account has no `profiles` row.
const NO_PROFILE: Uuid = Uuid::from_u128(0x99);
/// Seven more accounts, to fill a trip to its 8 members.
fn extra(n: u128) -> Uuid {
    Uuid::from_u128(0xe000 + n)
}

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

/// Seconds added to the fixed start time; tests move it to pass the 7 days of an invite.
struct TestClock(Arc<AtomicI64>);

impl TestClock {
    fn advance(&self, d: Duration) {
        self.0.fetch_add(d.num_seconds(), Ordering::SeqCst);
    }
}

fn app_and_clock() -> (Router, TestClock) {
    let offset = Arc::new(AtomicI64::new(0));
    let seen = offset.clone();
    let start = Utc.with_ymd_and_hms(2026, 12, 9, 3, 0, 0).unwrap();
    let store = InMemoryTripStore::with_clock(Arc::new(move || {
        start + Duration::seconds(seen.load(Ordering::SeqCst))
    }));
    store.insert_account(LINH, "Linh");
    store.insert_account(AN, "An");
    store.insert_account(BINH, "Bình");
    store.set_avatar(LINH, Some(LINH_AVATAR));
    for n in 1..=7 {
        store.insert_account(extra(n), &format!("Bạn {n}"));
    }
    let state = AppState::new(Db::disabled())
        .with_trips(Arc::new(store))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    (build_app(&config(), state), TestClock(offset))
}

fn app() -> Router {
    app_and_clock().0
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

// ---------- request helpers ----------

struct Res {
    status: StatusCode,
    headers: HeaderMap,
    bytes: Vec<u8>,
    json: Value,
}

async fn send_raw(app: &Router, req: Request<Body>) -> Res {
    let res = app.clone().oneshot(req).await.unwrap();
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes().to_vec();
    Res {
        status: parts.status,
        headers: parts.headers,
        json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        bytes,
    }
}

async fn call(app: &Router, method: Method, path: &str, user: Uuid, body: Option<Value>) -> Res {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {}", token(user)));
    if body.is_some() {
        req = req.header("content-type", "application/json");
    }
    let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
    send_raw(app, req.body(body).unwrap()).await
}

async fn create(app: &Router, user: Uuid, name: &str, budget: i64) -> Value {
    let res = call(
        app,
        Method::POST,
        "/trips",
        user,
        Some(json!({ "name": name, "budgetVnd": budget })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    res.json
}

fn trip_path(trip: &Value) -> String {
    format!("/trips/{}", trip["id"].as_str().unwrap())
}

fn cap_path(trip: &Value, user: Uuid) -> String {
    format!("{}/members/{user}/cap", trip_path(trip))
}

fn member_path(trip: &Value, user: Uuid) -> String {
    format!("{}/members/{user}", trip_path(trip))
}

fn owner_path(trip: &Value) -> String {
    format!("{}/owner", trip_path(trip))
}

fn invite_token(trip: &Value) -> String {
    trip["invite"]["token"].as_str().unwrap().to_string()
}

async fn join(app: &Router, user: Uuid, token: &str) -> Res {
    call(
        app,
        Method::POST,
        "/trips/join",
        user,
        Some(json!({ "token": token })),
    )
    .await
}

/// A trip of LINH's that AN has joined.
async fn trip_with_an(app: &Router) -> Value {
    let trip = create(app, LINH, "Cuối tuần Sài Gòn", 4_000_000).await;
    let res = join(app, AN, &invite_token(&trip)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    res.json
}

fn member(trip: &Value, user: Uuid) -> Option<&Value> {
    trip["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["userId"] == user.to_string())
}

// ---------- section 2: problems ----------

#[derive(Debug, Clone)]
struct Row {
    slug: String,
    status: u16,
    title: String,
}

fn contract_table() -> &'static Vec<Row> {
    static TABLE: OnceLock<Vec<Row>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/contract/trips.md");
        let doc = std::fs::read_to_string(path).expect("docs/contract/trips.md exists");
        doc.lines()
            .filter_map(|line| {
                let cells: Vec<&str> = line.split('|').map(str::trim).collect();
                // | `slug` | 400 | Title | When | Extra |
                let slug = cells.get(1)?.strip_prefix('`')?.strip_suffix('`')?;
                let status: u16 = cells.get(2)?.parse().ok()?;
                Some(Row {
                    slug: slug.to_string(),
                    status,
                    title: cells.get(3)?.to_string(),
                })
            })
            .collect()
    })
}

/// Status and title come from the **contract**, not from `ProblemType`.
fn assert_problem(res: &Res, slug: &str) {
    let row = contract_table()
        .iter()
        .find(|r| r.slug == slug)
        .unwrap_or_else(|| panic!("`{slug}` is not in section 2 of the contract"));
    assert_eq!(res.status.as_u16(), row.status, "{slug}: {}", res.json);
    assert_eq!(
        res.headers.get("content-type").unwrap(),
        "application/problem+json"
    );
    assert_eq!(
        res.json["type"],
        format!("{TYPE_BASE}{slug}"),
        "{}",
        res.json
    );
    assert_eq!(res.json["title"], row.title.as_str());
    assert_eq!(res.json["status"], row.status);
    assert!(res.json["detail"].as_str().is_some_and(|d| !d.is_empty()));
}

fn pointers(res: &Res) -> Vec<String> {
    res.json["errors"]
        .as_array()
        .expect("errors")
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
    let mut in_code: Vec<(String, u16, String)> = ProblemType::TRIPS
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
async fn s2_401_without_a_token_before_any_body_check() {
    let req = Request::post("/trips")
        .header("content-type", "text/plain")
        .body(Body::from("not json"))
        .unwrap();
    let res = send_raw(&app(), req).await;
    assert_problem(&res, "unauthenticated");
    assert_eq!(res.headers.get("www-authenticate").unwrap(), "Bearer");
}

#[tokio::test]
async fn s2_405_with_allow_on_every_path() {
    let app = app();
    let trip = create(&app, LINH, "Đi chơi", 1).await;
    for (method, path, allow) in [
        (Method::DELETE, "/trips".to_string(), "GET, HEAD, POST"),
        (Method::PUT, trip_path(&trip), "GET, HEAD, PATCH, DELETE"),
        (Method::GET, cap_path(&trip, LINH), "PUT"),
        (Method::GET, format!("{}/invite", trip_path(&trip)), "POST"),
        (Method::GET, "/trips/join".to_string(), "POST"),
        (Method::GET, member_path(&trip, LINH), "DELETE"),
        (Method::GET, owner_path(&trip), "PUT"),
    ] {
        let res = call(&app, method, &path, LINH, None).await;
        assert_problem(&res, "method-not-allowed");
        assert_eq!(res.headers.get("allow").unwrap(), allow, "{path}");
    }
}

// ---------- 4.1 POST /trips ----------

#[tokio::test]
async fn s4_1_the_creator_is_the_only_member_with_no_cap_and_a_7_day_invite() {
    let trip = create(&app(), LINH, "  Cuối tuần Sài Gòn  ", 4_000_000).await;
    assert_eq!(trip["name"], "Cuối tuần Sài Gòn");
    assert_eq!(trip["ownerId"], LINH.to_string());
    assert_eq!(trip["budgetVnd"], 4_000_000);
    assert_eq!(trip["lowestCapVnd"], Value::Null);
    let members = trip["members"].as_array().unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(
        members[0],
        json!({ "userId": LINH.to_string(), "displayName": "Linh", "avatarPath": LINH_AVATAR,
                "capVnd": null, "isOwner": true, "isMe": true })
    );
    let token = invite_token(&trip);
    assert_eq!(token.len(), 43, "{token}");
    assert!(
        token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    );
    assert_eq!(trip["invite"]["expiresAt"], "2026-12-16T03:00:00.000Z");
    assert_eq!(trip["createdAt"], "2026-12-09T03:00:00.000Z");
    assert!(Uuid::parse_str(trip["id"].as_str().unwrap()).is_ok());
}

#[tokio::test]
async fn s4_1_every_bad_field_is_reported_in_table_order() {
    let res = call(
        &app(),
        Method::POST,
        "/trips",
        LINH,
        Some(json!({ "name": "   ", "budgetVnd": -1 })),
    )
    .await;
    assert_problem(&res, "validation");
    assert_eq!(pointers(&res), ["/name", "/budgetVnd"]);

    for body in [
        json!({ "name": "x".repeat(81), "budgetVnd": 1 }),
        json!({ "budgetVnd": 1 }),
        json!({ "name": 5, "budgetVnd": 1 }),
    ] {
        let res = call(&app(), Method::POST, "/trips", LINH, Some(body.clone())).await;
        assert_problem(&res, "validation");
        assert_eq!(pointers(&res), ["/name"], "{body}");
    }
    for budget in [
        json!(1.5),
        json!("100000"),
        json!(9_007_199_254_740_992_u64),
        Value::Null,
    ] {
        let body = json!({ "name": "Đi", "budgetVnd": budget });
        let res = call(&app(), Method::POST, "/trips", LINH, Some(body.clone())).await;
        assert_problem(&res, "validation");
        assert_eq!(pointers(&res), ["/budgetVnd"], "{body}");
    }
}

#[tokio::test]
async fn s4_1_limits_are_inclusive() {
    let app = app();
    create(&app, LINH, &"x".repeat(80), 0).await;
    create(&app, LINH, "Đi", 9_007_199_254_740_991).await;
}

#[tokio::test]
async fn s4_1_content_type_size_and_json_are_checked_in_order() {
    let app = app();
    let req = |ct: &str, body: String| {
        Request::post("/trips")
            .header("authorization", format!("Bearer {}", token(LINH)))
            .header("content-type", ct)
            .body(Body::from(body))
            .unwrap()
    };
    let res = send_raw(&app, req("text/plain", "{".into())).await;
    assert_problem(&res, "unsupported-media-type");
    let res = send_raw(&app, req("application/json", "x".repeat(16_385))).await;
    assert_problem(&res, "body-too-large");
    let res = send_raw(&app, req("application/json; charset=utf-8", "{".into())).await;
    assert_problem(&res, "invalid-json");
    let res = send_raw(&app, req("application/json", "[]".into())).await;
    assert_problem(&res, "validation");
    assert_eq!(pointers(&res), [""]);
}

#[tokio::test]
async fn s4_1_an_account_without_a_profile_cannot_create_a_trip() {
    let res = call(
        &app(),
        Method::POST,
        "/trips",
        NO_PROFILE,
        Some(json!({ "name": "Đi", "budgetVnd": 1 })),
    )
    .await;
    assert_problem(&res, "profile-not-found");
}

// ---------- 4.2 GET /trips ----------

#[tokio::test]
async fn s4_2_lists_only_the_callers_trips_newest_first() {
    let (app, clock) = app_and_clock();
    let first = create(&app, LINH, "Một", 1).await;
    clock.advance(Duration::minutes(1));
    let second = create(&app, LINH, "Hai", 1).await;
    create(&app, AN, "Của An", 1).await;
    let res = call(&app, Method::GET, "/trips", LINH, None).await;
    assert_eq!(res.status, StatusCode::OK);
    let ids: Vec<&Value> = res.json["trips"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| &t["id"])
        .collect();
    assert_eq!(ids, [&second["id"], &first["id"]]);
}

// ---------- 4.3 GET /trips/{tripId} ----------

#[tokio::test]
async fn s4_3_a_member_reads_the_trip() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let res = call(&app, Method::GET, &trip_path(&trip), AN, None).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(member(&res.json, AN).unwrap()["isMe"], true);
    assert_eq!(member(&res.json, LINH).unwrap()["isMe"], false);
    assert_eq!(
        res.json["invite"], trip["invite"],
        "every member can share the link"
    );
}

#[tokio::test]
async fn s4_3_a_stranger_gets_the_same_404_as_for_no_trip() {
    let app = app();
    let trip = create(&app, LINH, "Riêng", 1).await;
    let stranger = call(&app, Method::GET, &trip_path(&trip), BINH, None).await;
    assert_problem(&stranger, "trip-not-found");
    let missing = call(
        &app,
        Method::GET,
        &format!("/trips/{}", Uuid::nil()),
        BINH,
        None,
    )
    .await;
    assert_problem(&missing, "trip-not-found");
    assert_eq!(stranger.json["detail"], missing.json["detail"]);
}

#[tokio::test]
async fn s4_3_a_trip_id_must_be_a_hyphenated_uuid() {
    let app = app();
    for id in [
        "abc",
        "6F1C2F9E-4F7B-4C8E-9A51-0F8A2A3B1C22X",
        "6f1c2f9e4f7b4c8e9a510f8a2a3b1c22",
    ] {
        let res = call(&app, Method::GET, &format!("/trips/{id}"), LINH, None).await;
        assert_problem(&res, "validation");
        assert_eq!(pointers(&res), [""], "{id}");
    }
}

#[tokio::test]
async fn s4_3_head_has_no_body() {
    let app = app();
    let trip = create(&app, LINH, "Đi", 1).await;
    let ok = call(&app, Method::HEAD, &trip_path(&trip), LINH, None).await;
    assert_eq!(ok.status, StatusCode::OK);
    assert!(ok.bytes.is_empty());
    let missing = call(&app, Method::HEAD, &trip_path(&trip), BINH, None).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert!(missing.bytes.is_empty());
}

// ---------- 4.4 PATCH /trips/{tripId} ----------

#[tokio::test]
async fn s4_4_the_owner_changes_name_and_total() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let res = call(
        &app,
        Method::PATCH,
        &trip_path(&trip),
        LINH,
        Some(json!({ "budgetVnd": 5_000_000 })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["budgetVnd"], 5_000_000);
    assert_eq!(res.json["name"], "Cuối tuần Sài Gòn");
    let res = call(
        &app,
        Method::PATCH,
        &trip_path(&trip),
        LINH,
        Some(json!({ "name": "Đổi tên" })),
    )
    .await;
    assert_eq!(res.json["name"], "Đổi tên");
    assert_eq!(res.json["budgetVnd"], 5_000_000);
}

#[tokio::test]
async fn s4_4_a_member_who_is_not_the_owner_gets_403() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let res = call(
        &app,
        Method::PATCH,
        &trip_path(&trip),
        AN,
        Some(json!({ "budgetVnd": 1 })),
    )
    .await;
    assert_problem(&res, "not-trip-owner");
    let after = call(&app, Method::GET, &trip_path(&trip), AN, None).await;
    assert_eq!(after.json["budgetVnd"], 4_000_000, "nothing changed");
}

#[tokio::test]
async fn s4_4_membership_is_checked_before_ownership_and_fields_before_both() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let res = call(
        &app,
        Method::PATCH,
        &trip_path(&trip),
        BINH,
        Some(json!({ "budgetVnd": 1 })),
    )
    .await;
    assert_problem(&res, "trip-not-found");
    let res = call(
        &app,
        Method::PATCH,
        &trip_path(&trip),
        BINH,
        Some(json!({})),
    )
    .await;
    assert_problem(&res, "validation");
    assert_eq!(pointers(&res), [""]);
}

// ---------- 4.5 PUT /trips/{tripId}/members/{userId}/cap ----------

#[tokio::test]
async fn s4_5_a_member_sets_and_clears_their_own_cap() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let res = call(
        &app,
        Method::PUT,
        &cap_path(&trip, AN),
        AN,
        Some(json!({ "capVnd": 800_000 })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(member(&res.json, AN).unwrap()["capVnd"], 800_000);
    assert_eq!(res.json["lowestCapVnd"], 800_000);

    let again = call(
        &app,
        Method::PUT,
        &cap_path(&trip, AN),
        AN,
        Some(json!({ "capVnd": 800_000 })),
    )
    .await;
    assert_eq!(again.json, res.json, "the same body gives the same trip");

    call(
        &app,
        Method::PUT,
        &cap_path(&trip, LINH),
        LINH,
        Some(json!({ "capVnd": 1_200_000 })),
    )
    .await;
    let res = call(
        &app,
        Method::PUT,
        &cap_path(&trip, AN),
        AN,
        Some(json!({ "capVnd": null })),
    )
    .await;
    assert_eq!(member(&res.json, AN).unwrap()["capVnd"], Value::Null);
    assert_eq!(res.json["lowestCapVnd"], 1_200_000);
}

#[tokio::test]
async fn s4_5_nobody_sets_another_members_cap_not_even_the_owner() {
    let app = app();
    let trip = trip_with_an(&app).await;
    for (caller, target) in [(AN, LINH), (LINH, AN), (AN, BINH), (LINH, Uuid::nil())] {
        let res = call(
            &app,
            Method::PUT,
            &cap_path(&trip, target),
            caller,
            Some(json!({ "capVnd": 1 })),
        )
        .await;
        assert_problem(&res, "not-own-cap");
    }
    let after = call(&app, Method::GET, &trip_path(&trip), LINH, None).await;
    assert_eq!(
        after.json["lowestCapVnd"],
        Value::Null,
        "no cap was written"
    );
}

#[tokio::test]
async fn s4_5_a_stranger_gets_404_even_for_their_own_id() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let res = call(
        &app,
        Method::PUT,
        &cap_path(&trip, BINH),
        BINH,
        Some(json!({ "capVnd": 1 })),
    )
    .await;
    assert_problem(&res, "trip-not-found");
}

#[tokio::test]
async fn s4_5_the_cap_must_be_null_or_an_amount() {
    let app = app();
    let trip = trip_with_an(&app).await;
    for body in [
        json!({}),
        json!({ "capVnd": -1 }),
        json!({ "capVnd": 1.5 }),
        json!({ "capVnd": "1" }),
        json!({ "capVnd": 9_007_199_254_740_992_u64 }),
    ] {
        let res = call(
            &app,
            Method::PUT,
            &cap_path(&trip, AN),
            AN,
            Some(body.clone()),
        )
        .await;
        assert_problem(&res, "validation");
        assert_eq!(pointers(&res), ["/capVnd"], "{body}");
    }
    let res = call(
        &app,
        Method::PUT,
        &format!("{}/members/not-a-uuid/cap", trip_path(&trip)),
        AN,
        Some(json!({ "capVnd": 1 })),
    )
    .await;
    assert_problem(&res, "validation");
}

// ---------- 4.6 POST /trips/{tripId}/invite ----------

#[tokio::test]
async fn s4_6_a_new_link_replaces_the_old_one() {
    let (app, clock) = app_and_clock();
    let trip = trip_with_an(&app).await;
    clock.advance(Duration::days(2));
    let res = call(
        &app,
        Method::POST,
        &format!("{}/invite", trip_path(&trip)),
        LINH,
        None,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    let fresh = invite_token(&res.json);
    assert_ne!(fresh, invite_token(&trip));
    assert_eq!(res.json["invite"]["expiresAt"], "2026-12-18T03:00:00.000Z");

    assert_problem(
        &join(&app, BINH, &invite_token(&trip)).await,
        "invite-not-found",
    );
    assert_eq!(join(&app, BINH, &fresh).await.status, StatusCode::OK);
}

#[tokio::test]
async fn s4_6_only_the_owner_makes_a_new_link() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let path = format!("{}/invite", trip_path(&trip));
    assert_problem(
        &call(&app, Method::POST, &path, AN, None).await,
        "not-trip-owner",
    );
    assert_problem(
        &call(&app, Method::POST, &path, BINH, None).await,
        "trip-not-found",
    );
}

// ---------- 4.7 POST /trips/join ----------

#[tokio::test]
async fn s4_7_joining_adds_the_caller_last_with_no_cap_and_again_changes_nothing() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let res = join(&app, BINH, &invite_token(&trip)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    let members = res.json["members"].as_array().unwrap();
    let ids: Vec<&Value> = members.iter().map(|m| &m["userId"]).collect();
    assert_eq!(
        ids,
        [
            &json!(LINH.to_string()),
            &json!(AN.to_string()),
            &json!(BINH.to_string())
        ]
    );
    assert_eq!(members[2]["capVnd"], Value::Null);
    assert_eq!(members[2]["isOwner"], false);

    let again = join(&app, BINH, &invite_token(&trip)).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json["members"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn s4_7_an_unknown_token_is_404() {
    assert_problem(
        &join(&app(), AN, "khong-co-token-nay").await,
        "invite-not-found",
    );
}

#[tokio::test]
async fn s4_7_a_link_expires_7_days_after_it_was_made() {
    let (app, clock) = app_and_clock();
    let trip = create(&app, LINH, "Đi", 1).await;
    clock.advance(Duration::days(7) - Duration::seconds(1));
    assert_eq!(
        join(&app, AN, &invite_token(&trip)).await.status,
        StatusCode::OK
    );
    clock.advance(Duration::seconds(1));
    assert_problem(
        &join(&app, BINH, &invite_token(&trip)).await,
        "invite-expired",
    );
    let read = call(&app, Method::GET, &trip_path(&trip), LINH, None).await;
    assert_eq!(
        read.json["invite"],
        Value::Null,
        "an expired link is not shown"
    );
}

#[tokio::test]
async fn s4_7_a_trip_holds_at_most_8_members() {
    let app = app();
    let trip = create(&app, LINH, "Đông", 1).await;
    let token = invite_token(&trip);
    for n in 1..=7 {
        assert_eq!(join(&app, extra(n), &token).await.status, StatusCode::OK);
    }
    assert_problem(&join(&app, AN, &token).await, "trip-full");
    // A member joining again is step 9, before the limit of step 10.
    assert_eq!(join(&app, extra(3), &token).await.status, StatusCode::OK);
}

#[tokio::test]
async fn s4_7_profile_then_token_then_expiry() {
    let (app, clock) = app_and_clock();
    let trip = create(&app, LINH, "Đi", 1).await;
    assert_problem(&join(&app, NO_PROFILE, "sai").await, "profile-not-found");
    clock.advance(Duration::days(8));
    assert_problem(&join(&app, AN, "sai").await, "invite-not-found");
    assert_problem(
        &join(&app, AN, &invite_token(&trip)).await,
        "invite-expired",
    );
}

#[tokio::test]
async fn s4_7_the_token_is_a_short_string() {
    let app = app();
    for body in [
        json!({}),
        json!({ "token": "" }),
        json!({ "token": 5 }),
        json!({ "token": "x".repeat(101) }),
    ] {
        let res = call(&app, Method::POST, "/trips/join", AN, Some(body.clone())).await;
        assert_problem(&res, "validation");
        assert_eq!(pointers(&res), ["/token"], "{body}");
    }
}

#[tokio::test]
async fn s4_1_a_name_with_a_control_character_is_refused() {
    let app = app();
    for name in ["a\u{0}b", "a\nb", "a\tb", "a\u{7f}b", "a\u{9f}b"] {
        let body = json!({ "name": name, "budgetVnd": 1 });
        let res = call(&app, Method::POST, "/trips", LINH, Some(body.clone())).await;
        assert_problem(&res, "validation");
        assert_eq!(pointers(&res), ["/name"], "{body}");
    }
    // Vietnamese letters and an emoji are text, not control characters.
    create(&app, LINH, "Đi Sài Gòn 🌇", 1).await;
}

#[tokio::test]
async fn s4_4_a_new_name_with_a_control_character_is_refused() {
    let app = app();
    let trip = create(&app, LINH, "Đi", 1).await;
    let path = format!("/trips/{}", trip["id"].as_str().unwrap_or_default());
    let res = call(
        &app,
        Method::PATCH,
        &path,
        LINH,
        Some(json!({ "name": "x\u{0}" })),
    )
    .await;
    assert_problem(&res, "validation");
    assert_eq!(pointers(&res), ["/name"]);
}

#[tokio::test]
async fn s4_7_a_token_is_made_of_base64url_letters_only() {
    let app = app();
    for token in ["\u{0}", "a b", "a+b", "a/b", "a=", "é", "a.b"] {
        let body = json!({ "token": token });
        let res = call(&app, Method::POST, "/trips/join", AN, Some(body.clone())).await;
        assert_problem(&res, "validation");
        assert_eq!(pointers(&res), ["/token"], "{body}");
    }
    // Every base64url letter passes the field check and reaches the token lookup.
    let body = json!({ "token": "AZaz09-_" });
    let res = call(&app, Method::POST, "/trips/join", AN, Some(body)).await;
    assert_problem(&res, "invite-not-found");
}

// ---------- 4.8 DELETE /trips/{tripId}/members/{userId} ----------

fn member_ids(trip: &Value) -> Vec<String> {
    trip["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["userId"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn s4_8_a_member_leaves_with_204_and_can_no_longer_read_the_trip() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let res = call(&app, Method::DELETE, &member_path(&trip, AN), AN, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.json);
    assert!(res.bytes.is_empty());

    assert_problem(
        &call(&app, Method::GET, &trip_path(&trip), AN, None).await,
        "trip-not-found",
    );
    let left = call(&app, Method::GET, &trip_path(&trip), LINH, None).await;
    assert_eq!(member_ids(&left.json), vec![LINH.to_string()]);
    // Again: no longer a member, so step 3.
    assert_problem(
        &call(&app, Method::DELETE, &member_path(&trip, AN), AN, None).await,
        "trip-not-found",
    );
}

#[tokio::test]
async fn s4_8_the_owner_cannot_leave() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let res = call(&app, Method::DELETE, &member_path(&trip, LINH), LINH, None).await;
    assert_problem(&res, "owner-cannot-leave");
    let after = call(&app, Method::GET, &trip_path(&trip), LINH, None).await;
    assert_eq!(after.json["members"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn s4_8_the_owner_removes_a_member_and_gets_the_trip() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let res = call(&app, Method::DELETE, &member_path(&trip, AN), LINH, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(member_ids(&res.json), vec![LINH.to_string()]);
    assert_problem(
        &call(&app, Method::GET, &trip_path(&trip), AN, None).await,
        "trip-not-found",
    );
    // Again, and someone who was never in: step 5.
    for who in [AN, BINH] {
        assert_problem(
            &call(&app, Method::DELETE, &member_path(&trip, who), LINH, None).await,
            "member-not-found",
        );
    }
}

#[tokio::test]
async fn s4_8_only_the_owner_removes_someone_else() {
    let app = app();
    let trip = trip_with_an(&app).await;
    join(&app, BINH, &invite_token(&trip)).await;
    for target in [BINH, LINH, extra(1)] {
        // 403 before 404 member-not-found: step 4 comes first.
        assert_problem(
            &call(&app, Method::DELETE, &member_path(&trip, target), AN, None).await,
            "not-trip-owner",
        );
    }
    let after = call(&app, Method::GET, &trip_path(&trip), LINH, None).await;
    assert_eq!(after.json["members"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn s4_8_membership_before_everything_and_ids_before_membership() {
    let app = app();
    let trip = trip_with_an(&app).await;
    for target in [AN, BINH] {
        assert_problem(
            &call(
                &app,
                Method::DELETE,
                &member_path(&trip, target),
                BINH,
                None,
            )
            .await,
            "trip-not-found",
        );
    }
    let bad = format!("{}/members/not-a-uuid", trip_path(&trip));
    let res = call(&app, Method::DELETE, &bad, LINH, None).await;
    assert_problem(&res, "validation");
    assert_eq!(pointers(&res), vec![String::new()]);
}

#[tokio::test]
async fn s4_8_someone_removed_can_join_again_as_a_new_member() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let set = call(
        &app,
        Method::PUT,
        &cap_path(&trip, AN),
        AN,
        Some(json!({ "capVnd": 800_000 })),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK);
    call(&app, Method::DELETE, &member_path(&trip, AN), LINH, None).await;
    let back = join(&app, AN, &invite_token(&trip)).await;
    assert_eq!(back.status, StatusCode::OK, "{}", back.json);
    assert_eq!(member(&back.json, AN).unwrap()["capVnd"], Value::Null);
}

// ---------- 4.9 PUT /trips/{tripId}/owner ----------

#[tokio::test]
async fn s4_9_the_owner_hands_over_keeps_their_cap_and_can_then_leave() {
    let app = app();
    let trip = trip_with_an(&app).await;
    call(
        &app,
        Method::PUT,
        &cap_path(&trip, LINH),
        LINH,
        Some(json!({ "capVnd": 500_000 })),
    )
    .await;
    let res = call(
        &app,
        Method::PUT,
        &owner_path(&trip),
        LINH,
        Some(json!({ "userId": AN })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["ownerId"], AN.to_string());
    let linh = member(&res.json, LINH).unwrap();
    assert_eq!(linh["isOwner"], false);
    assert_eq!(linh["capVnd"], 500_000);
    assert_eq!(member(&res.json, AN).unwrap()["isOwner"], true);
    assert_eq!(res.json["invite"], trip["invite"]);

    // The new owner changes the trip; the old one can leave.
    let patch = call(
        &app,
        Method::PATCH,
        &trip_path(&trip),
        AN,
        Some(json!({ "budgetVnd": 1 })),
    )
    .await;
    assert_eq!(patch.status, StatusCode::OK, "{}", patch.json);
    let left = call(&app, Method::DELETE, &member_path(&trip, LINH), LINH, None).await;
    assert_eq!(left.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn s4_9_handing_over_to_yourself_changes_nothing() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let res = call(
        &app,
        Method::PUT,
        &owner_path(&trip),
        LINH,
        Some(json!({ "userId": LINH })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json, trip_as(&app, &trip, LINH).await);
}

async fn trip_as(app: &Router, trip: &Value, user: Uuid) -> Value {
    call(app, Method::GET, &trip_path(trip), user, None)
        .await
        .json
}

#[tokio::test]
async fn s4_9_fields_then_membership_then_owner_then_target() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let path = owner_path(&trip);
    for body in [
        json!({}),
        json!({ "userId": null }),
        json!({ "userId": 5 }),
        json!({ "userId": "not-a-uuid" }),
        json!({ "userId": AN.simple().to_string() }),
    ] {
        let res = call(&app, Method::PUT, &path, LINH, Some(body.clone())).await;
        assert_problem(&res, "validation");
        assert_eq!(pointers(&res), vec!["/userId".to_string()], "{body}");
    }
    // Fields before membership: a stranger with a bad body gets 400.
    let res = call(&app, Method::PUT, &path, BINH, Some(json!({}))).await;
    assert_problem(&res, "validation");
    assert_problem(
        &call(
            &app,
            Method::PUT,
            &path,
            BINH,
            Some(json!({ "userId": BINH })),
        )
        .await,
        "trip-not-found",
    );
    assert_problem(
        &call(&app, Method::PUT, &path, AN, Some(json!({ "userId": AN }))).await,
        "not-trip-owner",
    );
    assert_problem(
        &call(
            &app,
            Method::PUT,
            &path,
            LINH,
            Some(json!({ "userId": BINH })),
        )
        .await,
        "member-not-found",
    );
    assert_eq!(
        trip_as(&app, &trip, LINH).await["ownerId"],
        LINH.to_string()
    );
}

#[tokio::test]
async fn s4_9_content_type_and_json_are_checked() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let req = Request::put(owner_path(&trip))
        .header("authorization", format!("Bearer {}", token(LINH)))
        .header("content-type", "text/plain")
        .body(Body::from("{}"))
        .unwrap();
    assert_problem(&send_raw(&app, req).await, "unsupported-media-type");
    let req = Request::put(owner_path(&trip))
        .header("authorization", format!("Bearer {}", token(LINH)))
        .header("content-type", "application/json")
        .body(Body::from("{"))
        .unwrap();
    assert_problem(&send_raw(&app, req).await, "invalid-json");
}

// ---------- 4.10 DELETE /trips/{tripId} ----------

#[tokio::test]
async fn s4_10_the_owner_deletes_the_trip_for_everyone() {
    let app = app();
    let trip = trip_with_an(&app).await;
    let res = call(&app, Method::DELETE, &trip_path(&trip), LINH, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.json);
    assert!(res.bytes.is_empty());
    for who in [LINH, AN] {
        assert_problem(
            &call(&app, Method::GET, &trip_path(&trip), who, None).await,
            "trip-not-found",
        );
        let list = call(&app, Method::GET, "/trips", who, None).await;
        assert_eq!(list.json["trips"], json!([]));
    }
    // The link went with it.
    assert_problem(
        &join(&app, BINH, &invite_token(&trip)).await,
        "invite-not-found",
    );
    // Again.
    assert_problem(
        &call(&app, Method::DELETE, &trip_path(&trip), LINH, None).await,
        "trip-not-found",
    );
}

#[tokio::test]
async fn s4_10_only_the_owner_deletes_and_a_stranger_gets_404() {
    let app = app();
    let trip = trip_with_an(&app).await;
    assert_problem(
        &call(&app, Method::DELETE, &trip_path(&trip), AN, None).await,
        "not-trip-owner",
    );
    assert_problem(
        &call(&app, Method::DELETE, &trip_path(&trip), BINH, None).await,
        "trip-not-found",
    );
    let bad = call(&app, Method::DELETE, "/trips/not-a-uuid", LINH, None).await;
    assert_problem(&bad, "validation");
    assert_eq!(trip_as(&app, &trip, AN).await["id"], trip["id"]);
}

// ---------- section 3: members[].avatarPath ----------

#[tokio::test]
async fn s3_members_carry_their_avatar_path_or_null() {
    let app = app();
    let trip = trip_with_an(&app).await;
    for who in [LINH, AN] {
        let seen = trip_as(&app, &trip, who).await;
        assert_eq!(member(&seen, LINH).unwrap()["avatarPath"], LINH_AVATAR);
        let an = member(&seen, AN).unwrap();
        assert!(an.get("avatarPath").is_some_and(Value::is_null), "{an}");
    }
}
