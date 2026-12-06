//! Contract tests for `GET` and `PUT /me/travel-profile`, following
//! docs/contract/travel-profile.md. Section numbers in the test names point at that file.
//! Profiles live in `InMemoryTravelProfileStore` and tokens are checked against a fixed
//! secret: these tests reach no network. The Postgres permissions themselves are tested by
//! pgTAP (`supabase/tests/database/travel_profiles_rls.test.sql`).

use std::sync::{Arc, OnceLock};

use atp_api::{
    AppState,
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::Config,
    db::Db,
    problem::{ProblemType, TYPE_BASE},
    travel_profile::{
        model::{TravelProfile, TravelProfileInput},
        store::{InMemoryTravelProfileStore, StoreError, StoreFuture, TravelProfileStore},
    },
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode},
};
use chrono::DateTime;
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "travel-profile-contract-test-secret-not-a-real-one";
const PATH: &str = "/me/travel-profile";

const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const MINH: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666);
/// A valid token whose account has no `profiles` row.
const NO_PROFILE: Uuid = Uuid::from_u128(0x99);

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

fn app_with(store: Arc<dyn TravelProfileStore>) -> Router {
    let state = AppState::new(Db::disabled())
        .with_travel_profiles(store)
        .with_auth(JwtVerifier::new(Some(SECRET)));
    build_app(&config(), state)
}

fn app() -> Router {
    let store = InMemoryTravelProfileStore::default();
    store.insert_account(LINH);
    store.insert_account(MINH);
    app_with(Arc::new(store))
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

/// The example of section 3, as a `PUT` body.
fn example() -> Value {
    json!({
        "interests": ["culture", "street_food", "cafe"],
        "pace": "moderate",
        "dailyBudget": "300k_500k",
        "freeTimes": ["saturday", "sunday"],
    })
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

async fn get(app: &Router, user: Uuid) -> Res {
    let req = Request::get(PATH)
        .header("authorization", format!("Bearer {}", token(user)))
        .body(Body::empty())
        .unwrap();
    send_raw(app, req).await
}

async fn put(app: &Router, user: Uuid, body: Value) -> Res {
    let req = Request::put(PATH)
        .header("authorization", format!("Bearer {}", token(user)))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send_raw(app, req).await
}

/// The four members a client chooses: everything but `updatedAt`.
fn choices(profile: &Value) -> Value {
    let mut v = profile.clone();
    v.as_object_mut().unwrap().remove("updatedAt");
    v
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
            "/../../docs/contract/travel-profile.md"
        );
        let doc = std::fs::read_to_string(path).expect("docs/contract/travel-profile.md exists");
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
    let mut in_code: Vec<(String, u16, String)> = ProblemType::TRAVEL_PROFILE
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
async fn s2_missing_expired_or_forged_token_is_401_on_both_methods() {
    let app = app();
    let tokens = [
        None,
        Some(token_expiring(LINH, -10)),
        Some("not-a-jwt".to_string()),
    ];
    for method in [Method::GET, Method::PUT] {
        for token in &tokens {
            let mut b = Request::builder()
                .method(&method)
                .uri(PATH)
                .header("content-type", "application/json");
            if let Some(t) = token {
                b = b.header("authorization", format!("Bearer {t}"));
            }
            let res = send_raw(&app, b.body(Body::from(example().to_string())).unwrap()).await;
            assert_problem(&res, ProblemType::Unauthenticated);
            assert_eq!(res.headers["www-authenticate"], "Bearer");
        }
    }
    // Nothing was saved by the refused requests.
    assert_eq!(get(&app, LINH).await.json["updatedAt"], Value::Null);
}

#[tokio::test]
async fn s2_other_methods_are_405_with_allow() {
    let app = app();
    for method in [Method::POST, Method::DELETE, Method::PATCH] {
        let req = Request::builder()
            .method(method)
            .uri(PATH)
            .header("authorization", format!("Bearer {}", token(LINH)))
            .body(Body::empty())
            .unwrap();
        let res = send_raw(&app, req).await;
        assert_problem(&res, ProblemType::MethodNotAllowed);
        assert_eq!(res.headers["allow"], "GET, HEAD, PUT");
    }
}

#[tokio::test]
async fn s2_without_a_database_both_methods_answer_503() {
    // The default store is the Postgres one, and no database is configured.
    let state = AppState::new(Db::disabled()).with_auth(JwtVerifier::new(Some(SECRET)));
    let app = build_app(&config(), state);
    assert_problem(&get(&app, LINH).await, ProblemType::DatabaseUnavailable);
    assert_problem(
        &put(&app, LINH, example()).await,
        ProblemType::DatabaseUnavailable,
    );
}

/// A store whose every call fails the way a bug or an unforeseen database refusal would.
struct BrokenStore;

impl TravelProfileStore for BrokenStore {
    fn get(&self, _user: Uuid) -> StoreFuture<'_, TravelProfile> {
        Box::pin(async {
            Err(StoreError::Internal(
                "select from travel_profiles blew up".into(),
            ))
        })
    }

    fn put(&self, _user: Uuid, _input: TravelProfileInput) -> StoreFuture<'_, TravelProfile> {
        Box::pin(async { Err(StoreError::Rejected) })
    }
}

#[tokio::test]
async fn s2_a_storage_failure_is_500_and_leaks_nothing() {
    let res = get(&app_with(Arc::new(BrokenStore)), LINH).await;
    assert_problem(&res, ProblemType::Internal);
    let detail = res.json["detail"].as_str().unwrap();
    assert!(!detail.contains("travel_profiles") && !detail.contains("select"));
}

#[tokio::test]
async fn s2_values_the_database_refuses_are_400_not_500() {
    let res = put(&app_with(Arc::new(BrokenStore)), LINH, example()).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), [""]);
}

// ---------- 4.1 GET /me/travel-profile ----------

#[tokio::test]
async fn s4_1_before_the_first_save_the_profile_is_empty() {
    let app = app();
    let empty = json!({
        "interests": [], "pace": null, "dailyBudget": null, "freeTimes": [], "updatedAt": null,
    });
    let res = get(&app, LINH).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.headers["content-type"], "application/json");
    assert_eq!(res.json, empty);
    // Even for an account without a `profiles` row: 200, not 404.
    let res = get(&app, NO_PROFILE).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json, empty);
}

// ---------- 4.2 PUT /me/travel-profile ----------

#[tokio::test]
async fn s4_2_put_saves_and_get_reads_it_back() {
    let app = app();
    let saved = put(&app, LINH, example()).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.json);
    assert_eq!(saved.headers["content-type"], "application/json");
    assert_eq!(choices(&saved.json), example());

    let read = get(&app, LINH).await;
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.json, saved.json);
}

#[tokio::test]
async fn s4_2_updated_at_is_utc_with_milliseconds() {
    let app = app();
    let saved = put(&app, LINH, example()).await;
    let at = saved.json["updatedAt"].as_str().expect("updatedAt is set");
    // 2026-12-02T03:15:20.123Z
    assert_eq!(at.len(), 24, "{at}");
    assert!(at.ends_with('Z'), "{at}");
    assert_eq!(at.as_bytes()[19], b'.', "{at}");
    assert!(DateTime::parse_from_rfc3339(at).is_ok(), "{at}");
}

#[tokio::test]
async fn s4_2_duplicates_are_merged_and_lists_come_back_in_contract_order() {
    let app = app();
    let res = put(
        &app,
        LINH,
        json!({
            "interests": ["view", "cafe", "history", "cafe", "street_food", "view"],
            "pace": null,
            "dailyBudget": null,
            "freeTimes": ["sunday", "weekday_evening", "sunday"],
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(
        res.json["interests"],
        json!(["history", "street_food", "cafe", "view"])
    );
    assert_eq!(res.json["freeTimes"], json!(["weekday_evening", "sunday"]));
}

#[tokio::test]
async fn s4_2_every_code_of_section_3_is_accepted() {
    let app = app();
    let all = json!({
        "interests": [
            "history", "culture", "art", "architecture", "religion", "nature", "photography",
            "food", "street_food", "cafe", "nightlife", "shopping", "entertainment",
            "local_life", "family", "music", "view"
        ],
        "pace": "relaxed",
        "dailyBudget": "under_300k",
        "freeTimes": ["weekday_evening", "saturday", "sunday"],
    });
    let res = put(&app, LINH, all.clone()).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(choices(&res.json), all);

    for pace in ["relaxed", "moderate", "packed"] {
        let mut body = example();
        body["pace"] = json!(pace);
        assert_eq!(put(&app, LINH, body).await.json["pace"], pace);
    }
    for budget in ["under_300k", "300k_500k", "500k_1m", "over_1m"] {
        let mut body = example();
        body["dailyBudget"] = json!(budget);
        assert_eq!(put(&app, LINH, body).await.json["dailyBudget"], budget);
    }
}

#[tokio::test]
async fn s4_2_put_replaces_the_whole_profile() {
    let app = app();
    put(&app, LINH, example()).await;
    let cleared =
        json!({ "interests": ["nature"], "pace": null, "dailyBudget": null, "freeTimes": [] });
    let res = put(&app, LINH, cleared.clone()).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(choices(&res.json), cleared);
    assert_eq!(choices(&get(&app, LINH).await.json), cleared);
}

#[tokio::test]
async fn s4_2_the_same_body_again_gives_the_same_profile_with_a_newer_updated_at() {
    let app = app();
    let first = put(&app, LINH, example()).await.json;
    let second = put(&app, LINH, example()).await.json;
    assert_eq!(choices(&first), choices(&second));
    let at = |v: &Value| DateTime::parse_from_rfc3339(v["updatedAt"].as_str().unwrap()).unwrap();
    assert!(at(&second) > at(&first));
}

#[tokio::test]
async fn s4_2_each_caller_only_reads_and_writes_their_own_profile() {
    let app = app();
    put(&app, LINH, example()).await;
    // Minh has saved nothing and does not see Linh's.
    assert_eq!(get(&app, MINH).await.json["updatedAt"], Value::Null);

    let minh = json!({ "interests": ["music"], "pace": "packed", "dailyBudget": "over_1m", "freeTimes": [] });
    put(&app, MINH, minh.clone()).await;
    assert_eq!(choices(&get(&app, MINH).await.json), minh);
    assert_eq!(choices(&get(&app, LINH).await.json), example());
}

#[tokio::test]
async fn s4_2_members_the_contract_does_not_name_are_ignored() {
    let app = app();
    let mut body = example();
    body["updatedAt"] = json!("1999-01-01T00:00:00.000Z");
    body["userId"] = json!(MINH);
    body["displayName"] = json!("someone else");
    let res = put(&app, LINH, body).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_ne!(res.json["updatedAt"], "1999-01-01T00:00:00.000Z");
    assert!(res.json.get("userId").is_none());
    // The profile went to the caller, not to the `userId` in the body.
    assert_eq!(get(&app, MINH).await.json["updatedAt"], Value::Null);
    assert_eq!(choices(&get(&app, LINH).await.json), example());
}

#[tokio::test]
async fn s4_2_all_four_members_are_required() {
    let app = app();
    let res = put(&app, LINH, json!({})).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(
        pointers(&res),
        ["/interests", "/pace", "/dailyBudget", "/freeTimes"]
    );
    for e in res.json["errors"].as_array().unwrap() {
        assert_eq!(e["detail"], "is required");
    }

    // One member missing: the others are fine, so only that one is reported.
    for name in ["interests", "pace", "dailyBudget", "freeTimes"] {
        let mut body = example();
        body.as_object_mut().unwrap().remove(name);
        let res = put(&app, LINH, body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), [format!("/{name}")]);
    }
    // Nothing was saved along the way.
    assert_eq!(get(&app, LINH).await.json["updatedAt"], Value::Null);
}

#[tokio::test]
async fn s4_2_field_rules_report_every_problem_with_its_pointer() {
    let app = app();
    let res = put(
        &app,
        LINH,
        json!({
            "interests": ["cafe", "surfing", 7],
            "pace": "sprint",
            "dailyBudget": 300000,
            "freeTimes": ["monday"],
        }),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(
        pointers(&res),
        [
            "/interests/1",
            "/interests/2",
            "/pace",
            "/dailyBudget",
            "/freeTimes/0"
        ]
    );

    // A list member that is not an array, `null` included.
    for (name, value) in [
        ("interests", json!("cafe")),
        ("interests", Value::Null),
        ("freeTimes", json!({ "saturday": true })),
    ] {
        let mut body = example();
        body[name] = value;
        let res = put(&app, LINH, body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), [format!("/{name}")]);
    }

    // Codes are exact: no other case, no surrounding space.
    for (name, value) in [
        ("pace", json!("Relaxed")),
        ("dailyBudget", json!(" 300k_500k")),
    ] {
        let mut body = example();
        body[name] = value;
        let res = put(&app, LINH, body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), [format!("/{name}")]);
    }
}

#[tokio::test]
async fn s4_2_a_body_that_is_not_an_object_is_a_validation_error_on_the_whole_body() {
    let app = app();
    for body in [json!(["cafe"]), json!("cafe"), json!(3), Value::Null] {
        let res = put(&app, LINH, body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), [""]);
    }
}

#[tokio::test]
async fn s4_2_an_account_without_a_profile_row_is_404() {
    let app = app();
    assert_problem(
        &put(&app, NO_PROFILE, example()).await,
        ProblemType::ProfileNotFound,
    );
    // Still nothing to read.
    assert_eq!(get(&app, NO_PROFILE).await.json["updatedAt"], Value::Null);
}

#[tokio::test]
async fn s4_2_checks_run_in_the_contracts_order() {
    let app = app();
    let raw = |user: Option<Uuid>, ct: Option<&str>, body: String| {
        let mut b = Request::put(PATH);
        if let Some(user) = user {
            b = b.header("authorization", format!("Bearer {}", token(user)));
        }
        if let Some(ct) = ct {
            b = b.header("content-type", ct);
        }
        b.body(Body::from(body)).unwrap()
    };
    let json_ct = Some("application/json");
    let big = json!({ "interests": ["x".repeat(17 * 1024)] }).to_string();

    // 1. Sign-in comes before everything else that is wrong with the request.
    let res = send_raw(&app, raw(None, Some("text/plain"), "{".into())).await;
    assert_problem(&res, ProblemType::Unauthenticated);
    // 2. Content-Type before size: this body is too large as well.
    let res = send_raw(&app, raw(Some(LINH), Some("text/plain"), big.clone())).await;
    assert_problem(&res, ProblemType::UnsupportedMediaType);
    let res = send_raw(&app, raw(Some(LINH), None, example().to_string())).await;
    assert_problem(&res, ProblemType::UnsupportedMediaType);
    // 3. Size before JSON: this body is not valid JSON either.
    let res = send_raw(&app, raw(Some(LINH), json_ct, "{".repeat(17 * 1024))).await;
    assert_problem(&res, ProblemType::BodyTooLarge);
    let res = send_raw(&app, raw(Some(LINH), json_ct, big)).await;
    assert_problem(&res, ProblemType::BodyTooLarge);
    // 4. JSON before the members.
    for body in ["", "{", r#"{"interests": [}"#] {
        let res = send_raw(&app, raw(Some(LINH), json_ct, body.into())).await;
        assert_problem(&res, ProblemType::InvalidJson);
    }
    // 5. The members before the account: this caller has no `profiles` row.
    let res = send_raw(&app, raw(Some(NO_PROFILE), json_ct, "{}".into())).await;
    assert_problem(&res, ProblemType::Validation);
    // 6. The account.
    let res = send_raw(&app, raw(Some(NO_PROFILE), json_ct, example().to_string())).await;
    assert_problem(&res, ProblemType::ProfileNotFound);

    // Content-Type is case-insensitive and may carry parameters (section 1).
    let res = send_raw(
        &app,
        raw(
            Some(LINH),
            Some("Application/JSON; charset=utf-8"),
            example().to_string(),
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
}
