//! Contract tests for the place notebook, following docs/contract/notebook.md. Section numbers
//! in the test names point at that file. The notebook lives in `InMemoryNotebookStore`, place
//! data in `InMemoryPlaceStore` and tokens are checked against a fixed secret: these tests
//! reach no network.

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

use atp_api::{
    AppState,
    agent::{model::Place, store::InMemoryPlaceStore},
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::Config,
    db::Db,
    notebook::store::InMemoryNotebookStore,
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

const SECRET: &str = "notebook-contract-test-secret-not-a-real-one";

const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const MINH: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666);
/// A valid token whose account has no `profiles` row.
const NO_PROFILE: Uuid = Uuid::from_u128(0x99);

fn place(id: &str, name: &str) -> Place {
    Place {
        id: id.into(),
        name: name.into(),
        category: "museum".into(),
        district: "Quận 1".into(),
        indoor_outdoor: "indoor".into(),
        ticket_price_vnd: Some(40_000),
        price_level: 1,
        typical_duration_min: 60,
        opening_hours: HashMap::new(),
        interests: vec![],
    }
}

fn places() -> InMemoryPlaceStore {
    InMemoryPlaceStore {
        places: vec![
            place("p001", "Bảo tàng Một"),
            place("p002", "Dinh Hai"),
            place("p003", "Chợ Ba"),
        ],
        ..InMemoryPlaceStore::default()
    }
}

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

fn store() -> Arc<InMemoryNotebookStore> {
    let store = InMemoryNotebookStore::default();
    store.insert_account(LINH, "Linh");
    store.insert_account(MINH, "Minh");
    Arc::new(store)
}

fn app_with(store: Arc<InMemoryNotebookStore>) -> Router {
    let state = AppState::new(Db::disabled())
        .with_notebook(store)
        .with_places(Arc::new(places()))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    build_app(&config(), state)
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

async fn notebook(app: &Router, user: Uuid) -> Value {
    let res = send(app, Method::GET, "/me/notebook", user, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    res.json
}

async fn save(app: &Router, user: Uuid, place: &str) -> Res {
    let path = format!("/me/saved-places/{place}");
    send(app, Method::PUT, &path, user, None).await
}

async fn check_in(app: &Router, user: Uuid, place: &str, body: Value) -> Res {
    let path = format!("/me/visits/{place}");
    send(app, Method::PUT, &path, user, Some(body)).await
}

async fn review(app: &Router, user: Uuid, place: &str, body: Value) -> Res {
    let path = format!("/me/visits/{place}/review");
    send(app, Method::PUT, &path, user, Some(body)).await
}

async fn guest_reviews(app: &Router, place: &str) -> Res {
    let req = Request::get(format!("/places/{place}/reviews"))
        .body(Body::empty())
        .unwrap();
    send_raw(app, req).await
}

fn place_ids(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|e| e["placeId"].as_str().unwrap().to_string())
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
            "/../../docs/contract/notebook.md"
        );
        let doc = std::fs::read_to_string(path).expect("docs/contract/notebook.md exists");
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
    let mut in_code: Vec<(String, u16, String)> = ProblemType::NOTEBOOK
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
async fn s2_every_signed_in_endpoint_needs_a_valid_token() {
    let store = store();
    let app = app_with(store.clone());
    let calls = [
        (Method::GET, "/me/notebook"),
        (Method::PUT, "/me/saved-places/p001"),
        (Method::DELETE, "/me/saved-places/p001"),
        (Method::PUT, "/me/visits/p001"),
        (Method::PUT, "/me/visits/p001/review"),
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
            let body = Body::from(json!({ "rating": 5 }).to_string());
            let res = send_raw(&app, b.body(body).unwrap()).await;
            assert_problem(&res, ProblemType::Unauthenticated);
            assert_eq!(res.headers["www-authenticate"], "Bearer");
        }
    }
    // Nothing was written by the refused requests.
    let book = notebook(&app, LINH).await;
    assert_eq!(book, json!({ "saved": [], "visits": [] }));
}

#[tokio::test]
async fn s2_401_comes_before_the_place_id() {
    let app = app();
    let req = Request::put("/me/visits/nope")
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let res = send_raw(&app, req).await;
    assert_problem(&res, ProblemType::Unauthenticated);
}

#[tokio::test]
async fn s2_405_names_the_allowed_methods() {
    let app = app();
    for (method, path, allow) in [
        (Method::POST, "/me/notebook", "GET, HEAD"),
        (Method::GET, "/me/saved-places/p001", "PUT, DELETE"),
        (Method::GET, "/me/visits/p001", "PUT"),
        (Method::DELETE, "/me/visits/p001/review", "PUT"),
        (Method::POST, "/places/p001/reviews", "GET, HEAD"),
    ] {
        let res = send(&app, method, path, LINH, None).await;
        assert_problem(&res, ProblemType::MethodNotAllowed);
        assert_eq!(res.headers["allow"], allow);
    }
}

#[tokio::test]
async fn s2_a_malformed_or_unknown_place_id_is_place_not_found_everywhere() {
    let app = app();
    for id in ["p999", "p01", "p0001", "P001", "abc", "p00x"] {
        for (method, path, body) in [
            (Method::PUT, format!("/me/saved-places/{id}"), None),
            (Method::DELETE, format!("/me/saved-places/{id}"), None),
            (Method::PUT, format!("/me/visits/{id}"), Some(json!({}))),
            (
                Method::PUT,
                format!("/me/visits/{id}/review"),
                Some(json!({ "rating": 5 })),
            ),
            (Method::GET, format!("/places/{id}/reviews"), None),
        ] {
            let res = send(&app, method, &path, LINH, body).await;
            assert_problem(&res, ProblemType::PlaceNotFound);
        }
    }
}

#[tokio::test]
async fn s2_the_place_id_comes_before_the_body_checks() {
    let app = app();
    let req = Request::put("/me/visits/p999")
        .header("authorization", format!("Bearer {}", token(LINH)))
        .body(Body::from("not json"))
        .unwrap();
    let res = send_raw(&app, req).await;
    assert_problem(&res, ProblemType::PlaceNotFound);
}

#[tokio::test]
async fn s2_body_checks_run_in_order_content_type_size_json_fields() {
    let app = app();
    for path in ["/me/visits/p001", "/me/visits/p001/review"] {
        let put = |content_type: Option<&str>, body: String| {
            let mut b =
                Request::put(path).header("authorization", format!("Bearer {}", token(LINH)));
            if let Some(ct) = content_type {
                b = b.header("content-type", ct);
            }
            b.body(Body::from(body)).unwrap()
        };
        // 3. Content-Type comes before the size and the JSON.
        let res = send_raw(&app, put(None, "x".repeat(20_000))).await;
        assert_problem(&res, ProblemType::UnsupportedMediaType);
        let res = send_raw(&app, put(None, "{}".into())).await;
        assert_problem(&res, ProblemType::UnsupportedMediaType);
        let res = send_raw(&app, put(Some("text/plain"), "{}".into())).await;
        assert_problem(&res, ProblemType::UnsupportedMediaType);
        // 4. Size comes before the JSON.
        let res = send_raw(&app, put(Some("application/json"), "x".repeat(20_000))).await;
        assert_problem(&res, ProblemType::BodyTooLarge);
        // 5. JSON: an empty body is not JSON either.
        let res = send_raw(&app, put(Some("application/json"), "".into())).await;
        assert_problem(&res, ProblemType::InvalidJson);
        let res = send_raw(&app, put(Some("application/json"), "{".into())).await;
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
    // The default stores are the Postgres ones, and `Db::disabled()` has no pool.
    let state = AppState::new(Db::disabled()).with_auth(JwtVerifier::new(Some(SECRET)));
    let app = build_app(&config(), state);
    let res = send(&app, Method::GET, "/me/notebook", LINH, None).await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
    let res = send(&app, Method::PUT, "/me/saved-places/p001", LINH, None).await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
}

// ---------- section 4.1: the notebook ----------

#[tokio::test]
async fn s4_1_an_empty_notebook_has_two_empty_lists() {
    let app = app();
    assert_eq!(
        notebook(&app, LINH).await,
        json!({ "saved": [], "visits": [] })
    );
}

#[tokio::test]
async fn s4_1_newest_first_and_only_the_callers_own() {
    let app = app();
    for p in ["p001", "p003", "p002"] {
        assert_eq!(save(&app, LINH, p).await.status, StatusCode::NO_CONTENT);
    }
    for p in ["p002", "p001"] {
        let res = check_in(&app, LINH, p, json!({})).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    }
    save(&app, MINH, "p001").await;
    check_in(&app, MINH, "p003", json!({})).await;

    let book = notebook(&app, LINH).await;
    assert_eq!(place_ids(&book["saved"]), ["p002", "p003", "p001"]);
    assert_eq!(place_ids(&book["visits"]), ["p001", "p002"]);
    let book = notebook(&app, MINH).await;
    assert_eq!(place_ids(&book["saved"]), ["p001"]);
    assert_eq!(place_ids(&book["visits"]), ["p003"]);
}

#[tokio::test]
async fn s4_1_a_check_in_keeps_the_place_saved() {
    let app = app();
    save(&app, LINH, "p001").await;
    check_in(&app, LINH, "p001", json!({})).await;
    let book = notebook(&app, LINH).await;
    assert_eq!(place_ids(&book["saved"]), ["p001"]);
    assert_eq!(place_ids(&book["visits"]), ["p001"]);
    let saved_at = book["saved"][0]["savedAt"].as_str().unwrap();
    assert!(
        saved_at.ends_with('Z') && saved_at.len() == 24,
        "{saved_at}"
    );
}

// ---------- section 4.2: save and unsave ----------

#[tokio::test]
async fn s4_2_saving_twice_keeps_one_row_and_the_first_time() {
    let app = app();
    let res = save(&app, LINH, "p001").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert_eq!(res.json, Value::Null);
    let first = notebook(&app, LINH).await["saved"].clone();
    assert_eq!(
        save(&app, LINH, "p001").await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(notebook(&app, LINH).await["saved"], first);
}

#[tokio::test]
async fn s4_2_unsave_is_204_even_when_not_saved() {
    let app = app();
    let res = send(&app, Method::DELETE, "/me/saved-places/p002", LINH, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    save(&app, LINH, "p002").await;
    let res = send(&app, Method::DELETE, "/me/saved-places/p002", LINH, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert_eq!(notebook(&app, LINH).await["saved"], json!([]));
}

#[tokio::test]
async fn s4_2_an_account_without_a_profile_is_profile_not_found() {
    let app = app();
    let res = save(&app, NO_PROFILE, "p001").await;
    assert_problem(&res, ProblemType::ProfileNotFound);
    let res = check_in(&app, NO_PROFILE, "p001", json!({})).await;
    assert_problem(&res, ProblemType::ProfileNotFound);
}

// ---------- section 4.3: check-in ----------

#[tokio::test]
async fn s4_3_an_empty_object_checks_in() {
    let app = app();
    let res = check_in(&app, LINH, "p001", json!({})).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["placeId"], "p001");
    assert_eq!(res.json["note"], Value::Null);
    assert_eq!(res.json["review"], Value::Null);
    assert!(res.json["visitedAt"].as_str().unwrap().ends_with('Z'));
}

#[tokio::test]
async fn s4_3_a_second_check_in_keeps_visited_at_and_replaces_the_note() {
    let app = app();
    let first = check_in(&app, LINH, "p001", json!({ "note": "  Đi với lớp  " })).await;
    assert_eq!(first.json["note"], "Đi với lớp");
    review(&app, LINH, "p001", json!({ "rating": 4 })).await;
    let second = check_in(&app, LINH, "p001", json!({ "note": "Lần hai" })).await;
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(second.json["visitedAt"], first.json["visitedAt"]);
    assert_eq!(second.json["note"], "Lần hai");
    assert_eq!(second.json["review"]["rating"], 4);
    let third = check_in(&app, LINH, "p001", json!({ "note": "   " })).await;
    assert_eq!(third.json["note"], Value::Null);
    assert_eq!(place_ids(&notebook(&app, LINH).await["visits"]), ["p001"]);
}

#[tokio::test]
async fn s4_3_a_note_over_200_characters_is_validation() {
    let app = app();
    let ok = check_in(&app, LINH, "p001", json!({ "note": "ạ".repeat(200) })).await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.json);
    for bad in [json!("x".repeat(201)), json!(5), json!(["a"])] {
        let res = check_in(&app, LINH, "p002", json!({ "note": bad })).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["/note"]);
    }
    assert_eq!(place_ids(&notebook(&app, LINH).await["visits"]), ["p001"]);
}

#[tokio::test]
async fn s4_3_a_note_with_a_nul_character_is_validation() {
    let app = app();
    let res = check_in(&app, LINH, "p001", json!({ "note": "a\u{0}b" })).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/note"]);
    let ok = check_in(&app, LINH, "p001", json!({ "note": "a\n\tb" })).await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.json);
    assert_eq!(ok.json["note"], "a\n\tb");
}

// ---------- section 4.4: review ----------

#[tokio::test]
async fn s4_4_a_review_needs_a_check_in() {
    let app = app();
    save(&app, LINH, "p001").await;
    let res = review(&app, LINH, "p001", json!({ "rating": 5 })).await;
    assert_problem(&res, ProblemType::CheckinRequired);
    // Someone else's check-in does not count.
    check_in(&app, MINH, "p001", json!({})).await;
    let res = review(&app, LINH, "p001", json!({ "rating": 5 })).await;
    assert_problem(&res, ProblemType::CheckinRequired);
    assert_eq!(guest_reviews(&app, "p001").await.json["count"], 0);
}

#[tokio::test]
async fn s4_4_the_fields_are_checked_before_the_check_in() {
    let app = app();
    let res = review(&app, LINH, "p001", json!({ "rating": 0 })).await;
    assert_problem(&res, ProblemType::Validation);
}

#[tokio::test]
async fn s4_4_rating_must_be_a_json_integer_from_1_to_5() {
    let app = app();
    check_in(&app, LINH, "p001", json!({})).await;
    for bad in [
        json!({ "rating": 0 }),
        json!({ "rating": 6 }),
        json!({ "rating": 4.5 }),
        json!({ "rating": "5" }),
        json!({ "rating": null }),
        json!({}),
    ] {
        let res = review(&app, LINH, "p001", bad.clone()).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["/rating"], "{bad}");
    }
    let res = review(
        &app,
        LINH,
        "p001",
        json!({ "rating": 9, "body": "x".repeat(501) }),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/rating", "/body"]);
    let res = review(
        &app,
        LINH,
        "p001",
        json!({ "rating": 3, "body": "x".repeat(501) }),
    )
    .await;
    assert_eq!(pointers(&res), ["/body"]);
    assert_eq!(
        notebook(&app, LINH).await["visits"][0]["review"],
        Value::Null
    );
}

#[tokio::test]
async fn s4_4_a_body_with_a_nul_character_is_validation() {
    let app = app();
    check_in(&app, LINH, "p001", json!({})).await;
    let res = review(
        &app,
        LINH,
        "p001",
        json!({ "rating": 4, "body": "a\u{0}b" }),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/body"]);
    assert_eq!(
        notebook(&app, LINH).await["visits"][0]["review"],
        Value::Null
    );
}

#[tokio::test]
async fn s4_4_rewriting_a_review_updates_it() {
    let app = app();
    check_in(&app, LINH, "p001", json!({})).await;
    let first = review(&app, LINH, "p001", json!({ "rating": 2, "body": " Tạm " })).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.json);
    assert_eq!(first.json["rating"], 2);
    assert_eq!(first.json["body"], "Tạm");
    let second = review(&app, LINH, "p001", json!({ "rating": 5 })).await;
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(second.json["rating"], 5);
    assert_eq!(second.json["body"], Value::Null);
    assert!(second.json["updatedAt"].as_str().unwrap() > first.json["updatedAt"].as_str().unwrap());
    let reviews = guest_reviews(&app, "p001").await;
    assert_eq!(reviews.json["count"], 1);
    assert_eq!(
        notebook(&app, LINH).await["visits"][0]["review"],
        second.json
    );
}

// ---------- section 4.5: reviews of a place ----------

#[tokio::test]
async fn s4_5_a_guest_reads_reviews_and_null_average_without_any() {
    let app = app();
    let res = guest_reviews(&app, "p002").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(
        res.json,
        json!({ "average": null, "count": 0, "reviews": [] })
    );
}

#[tokio::test]
async fn s4_5_a_bad_token_is_still_401() {
    let app = app();
    let req = Request::get("/places/p001/reviews")
        .header("authorization", "Bearer not-a-jwt")
        .body(Body::empty())
        .unwrap();
    assert_problem(&send_raw(&app, req).await, ProblemType::Unauthenticated);
}

#[tokio::test]
async fn s4_5_the_average_is_rounded_and_authors_are_shown() {
    let app = app();
    for (user, rating) in [(LINH, 4), (MINH, 5)] {
        check_in(&app, user, "p001", json!({})).await;
        let res = review(
            &app,
            user,
            "p001",
            json!({ "rating": rating, "body": "Hay" }),
        )
        .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    }
    let res = guest_reviews(&app, "p001").await;
    assert_eq!(res.json["average"], 4.5);
    assert_eq!(res.json["count"], 2);
    let reviews = res.json["reviews"].as_array().unwrap();
    assert_eq!(reviews[0]["author"]["displayName"], "Minh");
    assert_eq!(reviews[0]["rating"], 5);
    assert_eq!(reviews[1]["author"]["displayName"], "Linh");
    assert_eq!(
        reviews[1]["author"],
        json!({ "id": LINH, "displayName": "Linh", "avatarPath": null, "isVerifiedBusiness": false })
    );

    // 4, 5, 5 → 4.666… → 4.7.
    let third = Uuid::from_u128(0x33);
    let store_app = {
        let store = store();
        store.insert_account(third, "Ba");
        app_with(store)
    };
    for (user, rating) in [(LINH, 4), (MINH, 5), (third, 5)] {
        check_in(&store_app, user, "p003", json!({})).await;
        review(&store_app, user, "p003", json!({ "rating": rating })).await;
    }
    assert_eq!(guest_reviews(&store_app, "p003").await.json["average"], 4.7);
}

#[tokio::test]
async fn s4_5_at_most_the_20_newest_reviews_but_all_are_counted() {
    let store = store();
    let users: Vec<Uuid> = (1..=25).map(|i| Uuid::from_u128(0x1000 + i)).collect();
    for (i, u) in users.iter().enumerate() {
        store.insert_account(*u, &format!("Người {i}"));
    }
    let app = app_with(store);
    for (i, u) in users.iter().enumerate() {
        check_in(&app, *u, "p002", json!({})).await;
        let rating = if i < 5 { 1 } else { 5 };
        review(&app, *u, "p002", json!({ "rating": rating })).await;
    }
    let res = guest_reviews(&app, "p002").await;
    assert_eq!(res.json["count"], 25);
    // (5 × 1 + 20 × 5) / 25 = 4.2
    assert_eq!(res.json["average"], 4.2);
    let reviews = res.json["reviews"].as_array().unwrap();
    assert_eq!(reviews.len(), 20);
    assert_eq!(reviews[0]["author"]["displayName"], "Người 24");
    assert!(reviews.iter().all(|r| r["rating"] == 5));
}
